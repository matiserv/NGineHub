//! Przetwarzanie próbek. Wszystko działa na 48 kHz i nie przydziela pamięci
//! po utworzeniu, bo pracuje w wątkach czasu rzeczywistego.

use steelngine_core::config::{BANDS, Band, BandKind, Equalizer, db_to_gain};
use steelngine_core::eq::{Coefficients, design};

pub const RATE: f32 = 48_000.0;

pub type Frame = [f32; 2];

/// Filtr drugiego rzędu razem ze swoim stanem.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    c: Coefficients,
    state: [[f64; 2]; 2],
}

impl Biquad {
    pub fn new(band: &Band) -> Self {
        Self {
            c: design(band),
            state: [[0.0; 2]; 2],
        }
    }

    /// Zmienia charakterystykę bez zerowania stanu, więc bez trzasku.
    pub fn retune(&mut self, band: &Band) {
        self.c = design(band);
    }

    #[inline]
    pub fn run(&mut self, channel: usize, x: f32) -> f32 {
        let (x, c, s) = (x as f64, &self.c, &mut self.state[channel]);
        let y = c.b0 * x + s[0];
        s[0] = c.b1 * x - c.a1 * y + s[1];
        s[1] = c.b2 * x - c.a2 * y;
        y as f32
    }
}

/// Korektor w postaci, którą można skopiować do wątku dźwięku.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqParams {
    pub on: bool,
    pub gain: f32,
    pub bands: [Band; BANDS],
}

impl From<&Equalizer> for EqParams {
    fn from(eq: &Equalizer) -> Self {
        Self {
            on: eq.on,
            gain: eq.gain,
            bands: eq.bands,
        }
    }
}

pub struct Eq {
    params: EqParams,
    filters: [Biquad; BANDS],
    gain: Smooth,
}

impl Eq {
    pub fn new(params: EqParams) -> Self {
        let mut eq = Self {
            params,
            filters: params.bands.map(|b| Biquad::new(&b)),
            gain: Smooth::new(1.0),
        };
        eq.gain = Smooth::new(eq.target_gain());
        eq
    }

    fn target_gain(&self) -> f32 {
        if self.params.on {
            db_to_gain(self.params.gain)
        } else {
            1.0
        }
    }

    pub fn set(&mut self, params: EqParams) {
        if params == self.params {
            return;
        }
        for (filter, band) in self.filters.iter_mut().zip(&params.bands) {
            filter.retune(band);
        }
        self.params = params;
        self.gain.target = self.target_gain();
    }

    #[inline]
    pub fn run(&mut self, frame: Frame) -> Frame {
        let gain = self.gain.next();
        let mut out = frame.map(|x| x * gain);
        if self.params.on {
            for (filter, band) in self.filters.iter_mut().zip(&self.params.bands) {
                if band.on && !is_neutral(band) {
                    out = [filter.run(0, out[0]), filter.run(1, out[1])];
                }
            }
        }
        out
    }
}

fn is_neutral(band: &Band) -> bool {
    matches!(
        band.kind,
        BandKind::Peak | BandKind::LowShelf | BandKind::HighShelf
    ) && band.gain == 0.0
}

/// Wzmocnienie, które dochodzi do celu w około 10 ms, bez trzasków.
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    value: f32,
    pub target: f32,
}

impl Smooth {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
        }
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        self.value += (self.target - self.value) * 0.004;
        self.value
    }
}

const LOOKAHEAD: usize = 64;
const CEILING: f32 = 0.966; // -0,3 dBFS

/// Limiter z wyprzedzeniem 1,3 ms: nie przepuszcza szczytów ponad próg.
pub struct Limiter {
    delay: [Frame; LOOKAHEAD],
    needed: [f32; LOOKAHEAD],
    recent: [f32; LOOKAHEAD],
    sum: f64,
    envelope: f32,
    at: usize,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            delay: [[0.0; 2]; LOOKAHEAD],
            needed: [1.0; LOOKAHEAD],
            recent: [1.0; LOOKAHEAD],
            sum: LOOKAHEAD as f64,
            envelope: 1.0,
            at: 0,
        }
    }
}

impl Limiter {
    #[inline]
    pub fn run(&mut self, frame: Frame) -> Frame {
        let peak = frame[0].abs().max(frame[1].abs());
        let at = self.at;
        self.needed[at] = if peak > CEILING { CEILING / peak } else { 1.0 };
        let held = self.needed.iter().copied().fold(1.0, f32::min);
        // Powrót trwa około 100 ms, zejście jest natychmiastowe.
        let recovered = self.envelope + (held - self.envelope) * 0.0002;
        self.envelope = held.min(recovered);
        self.sum += (self.envelope - self.recent[at]) as f64;
        self.recent[at] = self.envelope;
        self.delay[at] = frame;
        self.at = (at + 1) % LOOKAHEAD;
        let gain = (self.sum / LOOKAHEAD as f64) as f32;
        self.delay[self.at].map(|x| (x * gain).clamp(-1.0, 1.0))
    }
}

/// Bramka: ucisza przerwy między zdaniami.
pub struct Gate {
    level: f32,
    gain: f32,
    hold: u32,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            level: 0.0,
            gain: 0.0,
            hold: 0,
        }
    }
}

impl Gate {
    const FLOOR: f32 = 0.01;
    const HOLD: u32 = 12_000; // 250 ms

    #[inline]
    pub fn run(&mut self, x: f32, threshold: f32) -> f32 {
        self.level = x.abs().max(self.level * 0.9985);
        if self.level > threshold {
            self.hold = Self::HOLD;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        let (target, speed) = if self.hold > 0 {
            (1.0, 0.01)
        } else {
            (Self::FLOOR, 0.0004)
        };
        self.gain += (target - self.gain) * speed;
        x * self.gain
    }
}

/// Stabilizator: ciche zdania podnosi, głośne ścisza.
pub struct Stabilizer {
    power: f32,
    gain_db: f32,
}

impl Default for Stabilizer {
    fn default() -> Self {
        Self {
            power: 0.0,
            gain_db: 0.0,
        }
    }
}

impl Stabilizer {
    const TARGET_DB: f32 = -20.0;
    /// Poniżej tego poziomu to już nie mowa, więc nic nie podnosimy.
    const SPEECH_DB: f32 = -50.0;
    const RANGE_DB: f32 = 15.0;

    /// Wołane raz na blok; zwraca wzmocnienie dla bloku.
    pub fn block(&mut self, samples: &[f32], amount: f32) -> f32 {
        let power = samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32;
        let speed = if power > self.power { 0.3 } else { 0.05 };
        self.power += (power - self.power) * speed;
        let level = 10.0 * self.power.max(1e-10).log10();
        if level > Self::SPEECH_DB {
            let wanted =
                ((Self::TARGET_DB - level) * amount).clamp(-Self::RANGE_DB, Self::RANGE_DB);
            let speed = if wanted < self.gain_db { 0.15 } else { 0.01 };
            self.gain_db += (wanted - self.gain_db) * speed;
        }
        db_to_gain(self.gain_db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(kind: BandKind, freq: f32, gain: f32, q: f32) -> Band {
        Band {
            on: true,
            kind,
            freq,
            gain,
            q,
        }
    }

    fn sine(freq: f32, amplitude: f32, len: usize) -> impl Iterator<Item = f32> {
        (0..len).map(move |n| {
            (2.0 * std::f64::consts::PI * freq as f64 * n as f64 / RATE as f64).sin() as f32
                * amplitude
        })
    }

    /// Zmierzone wzmocnienie sinusa w dB, po ustaniu stanu przejściowego.
    fn response(freq: f32, mut run: impl FnMut(f32) -> f32) -> f32 {
        let (mut input, mut output) = (0f64, 0f64);
        for (n, x) in sine(freq, 0.1, 96_000).enumerate() {
            let y = run(x);
            if n >= 48_000 {
                input += (x * x) as f64;
                output += (y * y) as f64;
            }
        }
        (10.0 * (output / input).log10()) as f32
    }

    #[test]
    fn filters_reach_their_gain_where_they_should() {
        let mut peak = Biquad::new(&band(BandKind::Peak, 142.0, 8.7, 0.5));
        assert!((response(142.0, |x| peak.run(0, x)) - 8.7).abs() < 0.05);
        let mut low = Biquad::new(&band(BandKind::LowShelf, 200.0, -12.0, 0.707));
        assert!((response(20.0, |x| low.run(0, x)) + 12.0).abs() < 0.2);
        let mut high = Biquad::new(&band(BandKind::HighShelf, 8000.0, 6.0, 0.707));
        assert!((response(20_000.0, |x| high.run(0, x)) - 6.0).abs() < 0.2);
        assert!(response(100.0, |x| high.run(1, x)).abs() < 0.05);
        let mut pass = Biquad::new(&band(BandKind::HighPass, 80.0, 0.0, 0.707));
        assert!((response(80.0, |x| pass.run(0, x)) + 3.0).abs() < 0.1);
    }

    #[test]
    fn flat_or_disabled_equalizer_changes_nothing() {
        let mut params = EqParams::from(&Equalizer::default());
        let mut flat = Eq::new(params);
        params.on = false;
        params.gain = 12.0;
        params.bands[3].gain = 9.0;
        let mut off = Eq::new(params);
        for x in sine(1000.0, 0.5, 4800) {
            assert_eq!(flat.run([x, -x]), [x, -x]);
            assert_eq!(off.run([x, -x]), [x, -x]);
        }
    }

    #[test]
    fn limiter_holds_the_ceiling_and_leaves_quiet_sound_alone() {
        let mut limiter = Limiter::default();
        let loud = sine(60.0, 4.0, 48_000).chain([9.0; 3]);
        for x in loud.chain(sine(5000.0, 2.0, 48_000)) {
            let [l, r] = limiter.run([x, 0.3 * x]);
            assert!(l.abs() <= CEILING + 1e-4 && r.abs() <= CEILING, "{l}");
        }
        let mut limiter = Limiter::default();
        let input: Vec<f32> = sine(440.0, 0.9, 4800).collect();
        let output: Vec<f32> = input.iter().map(|x| limiter.run([*x, *x])[0]).collect();
        for (x, y) in input.iter().zip(&output[LOOKAHEAD - 1..]) {
            assert!((x - y).abs() < 1e-5);
        }
    }

    #[test]
    fn gate_closes_on_hiss_and_opens_for_voice() {
        let threshold = db_to_gain(-45.0);
        let mut gate = Gate::default();
        let hiss = sine(3000.0, db_to_gain(-55.0), 48_000)
            .map(|x| gate.run(x, threshold))
            .skip(24_000)
            .fold(0f32, |m, y| m.max(y.abs()));
        assert!(hiss < db_to_gain(-90.0));
        let voice = sine(300.0, 0.2, 4800)
            .map(|x| gate.run(x, threshold))
            .skip(2400)
            .fold(0f32, |m, y| m.max(y.abs()));
        assert!(voice > 0.19);
    }

    #[test]
    fn stabilizer_brings_levels_together_and_ignores_silence() {
        let settle = |amplitude: f32| {
            let mut stabilizer = Stabilizer::default();
            let samples: Vec<f32> = sine(200.0, amplitude, 480_000).collect();
            samples
                .chunks(480)
                .map(|block| stabilizer.block(block, 1.0))
                .last()
                .unwrap()
                * amplitude
        };
        let (quiet, loud) = (settle(0.05), settle(0.5));
        assert!((loud / quiet) < 1.2, "{quiet} {loud}");
        assert!((settle(0.0005) / 0.0005 - 1.0).abs() < 1e-3);
    }
}
