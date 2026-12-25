//! Most między dwoma urządzeniami dźwiękowymi.
//!
//! Każde urządzenie ma własny zegar, więc „48 kHz” jednego różni się od
//! „48 kHz” drugiego o dziesiątki ppm. Odbiornik mierzy, ile dźwięku czeka
//! między urządzeniami, i delikatnie zmienia tempo odczytu, żeby stało w
//! miejscu. Próbki między próbkami liczy filtrem sinc, równym do około 21 kHz.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::dsp::Frame;

const TAPS: usize = 48;
const PHASES: usize = 512;
/// Największa korekta tempa: 0,3%, czyli 5 centów.
const MAX_SKEW: f64 = 0.003;
/// Zapas nigdy nie rośnie ponad tyle, nawet po wielu przerwach.
const MAX_TARGET: f64 = 1920.0;
/// Paczka z Windows: 10 ms.
const PACKET: f64 = 480.0;
const CAPACITY: usize = 48_000 / 2;

/// Mikrosekundy od startu programu.
fn now() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_micros() as u64
}

/// `margin` to zapas w ramkach na spóźnienia wątku, który dostarcza dźwięk.
pub fn bridge(margin: usize) -> (Sender, Receiver) {
    let (producer, consumer) = RingBuffer::new(CAPACITY);
    let stamp = Arc::new(AtomicU64::new(0));
    let sender = Sender {
        ring: producer,
        stamp: stamp.clone(),
    };
    (sender, Receiver::new(consumer, stamp, margin as f64))
}

pub struct Sender {
    ring: Producer<Frame>,
    /// Kiedy przyszła ostatnia paczka.
    stamp: Arc<AtomicU64>,
}

impl Sender {
    /// Dokłada blok; przy pełnym buforze gubi najnowsze ramki.
    pub fn push(&mut self, frames: impl IntoIterator<Item = Frame>) {
        self.push_at(frames, now());
    }

    fn push_at(&mut self, frames: impl IntoIterator<Item = Frame>, time: u64) {
        for frame in frames {
            if self.ring.push(frame).is_err() {
                break;
            }
        }
        self.stamp.store(time, Relaxed);
    }
}

static KERNEL: LazyLock<Vec<[f32; TAPS]>> = LazyLock::new(|| {
    let bessel = |x: f64| {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..40 {
            term *= (x / (2.0 * k as f64)).powi(2);
            sum += term;
        }
        sum
    };
    const BETA: f64 = 8.6;
    let half = TAPS as f64 / 2.0;
    (0..=PHASES)
        .map(|phase| {
            let shift = phase as f64 / PHASES as f64;
            let mut taps: [f64; TAPS] = std::array::from_fn(|i| {
                let t = i as f64 - (half - 1.0) - shift;
                let sinc = if t.abs() < 1e-9 {
                    1.0
                } else {
                    (PI * t).sin() / (PI * t)
                };
                let edge = 1.0 - (t / half).powi(2);
                sinc * bessel(BETA * edge.max(0.0).sqrt()) / bessel(BETA)
            });
            let sum: f64 = taps.iter().sum();
            taps.iter_mut().for_each(|t| *t /= sum);
            taps.map(|t| t as f32)
        })
        .collect()
});

pub struct Receiver {
    ring: Consumer<Frame>,
    stamp: Arc<AtomicU64>,
    margin: f64,
    /// Podwójny bufor, żeby okno filtra zawsze leżało w jednym kawałku.
    history: [Frame; TAPS * 2],
    at: usize,
    phase: f64,
    target: f64,
    average: f64,
    running: bool,
    /// Narasta po starcie, żeby nie było trzasku.
    fade: f32,
    last: Frame,
    starved_for: usize,
    pub dropouts: u32,
}

impl Receiver {
    fn new(ring: Consumer<Frame>, stamp: Arc<AtomicU64>, margin: f64) -> Self {
        LazyLock::force(&KERNEL);
        Self {
            ring,
            stamp,
            margin,
            history: [[0.0; 2]; TAPS * 2],
            at: 0,
            phase: 0.0,
            target: 0.0,
            average: 0.0,
            running: false,
            fade: 0.0,
            last: [0.0; 2],
            starved_for: usize::MAX,
            dropouts: 0,
        }
    }

    pub fn buffered(&self) -> usize {
        self.ring.slots()
    }

    /// Ile dźwięku dzieli źródło od odbiornika. Paczki przychodzą co 10 ms,
    /// więc doliczamy też to, co źródło zebrało, a jeszcze nie oddało.
    fn lead(&self, time: u64) -> f64 {
        let age = time.saturating_sub(self.stamp.load(Relaxed)) as f64 * 0.048;
        self.ring.slots() as f64 + age.min(PACKET)
    }

    pub fn fill(&mut self, out: &mut [Frame]) {
        self.fill_at(out, now());
    }

    fn fill_at(&mut self, out: &mut [Frame], time: u64) {
        let block = out.len() as f64;
        // W najgorszej chwili ostatnia paczka przyszła prawie 10 ms temu, a
        // blok i tak musi być cały.
        self.target = self.target.max(block + PACKET + self.margin);
        let waiting = self.lead(time);

        if !self.running {
            if waiting < self.target {
                self.starved_for = self.starved_for.saturating_add(out.len());
                self.rest(out);
                return;
            }
            // Wróciło po chwili, więc to była dziura, a nie cisza.
            if self.starved_for < 9600 {
                self.dropouts += 1;
                self.target = (self.target * 1.25).min(MAX_TARGET);
            }
            self.running = true;
            self.fade = 0.0;
            self.average = waiting;
        }
        // Zaległości po przestoju zostałyby jako stałe opóźnienie.
        if waiting > self.target + 2400.0 {
            for _ in 0..(waiting - self.target) as usize {
                let _ = self.ring.pop();
            }
            self.average = self.target;
            self.fade = 0.0;
        }

        self.average += (self.lead(time) - self.average) * (block / 24_000.0).min(1.0);
        let skew = ((self.average - self.target) * 4.0e-6).clamp(-MAX_SKEW, MAX_SKEW);
        let step = 1.0 + skew;

        for n in 0..out.len() {
            self.phase += step;
            while self.phase >= 1.0 {
                let Ok(frame) = self.ring.pop() else {
                    self.running = false;
                    self.starved_for = 0;
                    self.phase = 0.0;
                    self.rest(&mut out[n..]);
                    return;
                };
                self.history[self.at] = frame;
                self.history[self.at + TAPS] = frame;
                self.at = (self.at + 1) % TAPS;
                self.phase -= 1.0;
            }
            self.fade = (self.fade + 1.0 / 240.0).min(1.0);
            self.last = self.interpolate().map(|x| x * self.fade);
            out[n] = self.last;
        }
    }

    #[inline]
    fn interpolate(&self) -> Frame {
        let position = self.phase * PHASES as f64;
        let index = position as usize;
        let t = (position - index as f64) as f32;
        let (a, b) = (&KERNEL[index], &KERNEL[index + 1]);
        let window = &self.history[self.at..self.at + TAPS];
        let mut sum = [0.0f32; 2];
        for ((frame, a), b) in window.iter().zip(a).zip(b) {
            let tap = a + (b - a) * t;
            sum[0] += frame[0] * tap;
            sum[1] += frame[1] * tap;
        }
        sum
    }

    /// Wycisza ostatnią próbkę zamiast ucinać ją do zera.
    fn rest(&mut self, out: &mut [Frame]) {
        for frame in out {
            self.last = self.last.map(|x| x * 0.98);
            *frame = self.last;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f64, n: usize) -> Frame {
        let x = (2.0 * PI * freq * n as f64 / 48_000.0).sin() as f32 * 0.5;
        [x, -x]
    }

    /// Źródło tyka `ppm` szybciej niż odbiornik. Zwraca wyjście po ustaleniu.
    fn simulate(ppm: f64, freq: f64, seconds: usize) -> (Vec<f32>, Receiver) {
        let (mut tx, mut rx) = bridge(96);
        let mut produced = 0usize;
        let mut out = Vec::new();
        let mut block = [[0.0; 2]; 480];
        for tick in 0..seconds * 100 {
            let time = tick as u64 * 10_000 + 1_000_000;
            // Źródło oddaje całe paczki po 480, każdą w swojej chwili.
            loop {
                let ready = (produced + 480) as f64 / (0.048 * (1.0 + ppm * 1e-6));
                let ready = ready as u64 + 1_000_000;
                if ready > time {
                    break;
                }
                tx.push_at((produced..produced + 480).map(|n| tone(freq, n)), ready);
                produced += 480;
            }
            rx.fill_at(&mut block, time);
            out.extend(block.iter().map(|f| f[0]));
        }
        (out, rx)
    }

    #[test]
    fn drifting_clocks_never_run_dry() {
        for ppm in [-300.0, 0.0, 300.0] {
            let (_, rx) = simulate(ppm, 440.0, 120);
            assert_eq!(rx.dropouts, 0, "{ppm} ppm");
            assert!(
                rx.running && rx.buffered() <= 1200,
                "{ppm}: {}",
                rx.buffered()
            );
        }
    }

    /// Zniekształcenia: co zostaje po odjęciu najlepiej dopasowanego sinusa.
    fn residue_db(signal: &[f32]) -> f32 {
        // Częstotliwość po korekcie zegara nie jest dokładnie znana, więc
        // sprawdzamy krótkie okna równaniem y[n+1] + y[n-1] = 2cos(w) y[n].
        let (mut num, mut den) = (0f64, 0f64);
        for w in signal.windows(3) {
            num += (w[0] as f64 + w[2] as f64) * w[1] as f64;
            den += w[1] as f64 * w[1] as f64;
        }
        let k = num / den;
        let error: f64 = signal
            .windows(3)
            .map(|w| (w[0] as f64 + w[2] as f64 - k * w[1] as f64).powi(2))
            .sum();
        // Szum biały daje w tym równaniu wzmocnienie 2 + k².
        (10.0 * (error / (2.0 + k * k) / den).log10()) as f32
    }

    #[test]
    fn resampling_stays_clean() {
        for freq in [997.0, 6000.0, 15_000.0] {
            let (out, _) = simulate(50.0, freq, 30);
            let tail = &out[out.len() - 4800..];
            let residue = residue_db(tail);
            assert!(residue < -90.0, "{freq} Hz: {residue} dB");
            let peak = tail.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((peak - 0.5).abs() < 0.01, "{freq} Hz: {peak}");
        }
    }

    #[test]
    fn a_gap_is_counted_and_silence_is_not() {
        let (mut tx, mut rx) = bridge(96);
        let mut block = [[0.0; 2]; 480];
        let feed = |tx: &mut Sender| tx.push((0..480).map(|n| tone(440.0, n)));
        for _ in 0..4 {
            feed(&mut tx);
        }
        let mut idle = |rx: &mut Receiver, blocks: usize| {
            for _ in 0..blocks {
                rx.fill(&mut block);
            }
        };
        idle(&mut rx, 10);
        for _ in 0..5 {
            feed(&mut tx);
        }
        idle(&mut rx, 1);
        assert_eq!(rx.dropouts, 1);
        idle(&mut rx, 200);
        for _ in 0..5 {
            feed(&mut tx);
        }
        idle(&mut rx, 1);
        assert_eq!(rx.dropouts, 1);
    }

    #[test]
    fn backlog_is_dropped_instead_of_becoming_delay() {
        let (mut tx, mut rx) = bridge(96);
        tx.push((0..20_000).map(|n| tone(440.0, n)));
        rx.fill(&mut [[0.0; 2]; 480]);
        assert!(rx.buffered() < 1200);
    }
}
