//! Widmo tego, co słychać w słuchawkach. Nasłuch działa tylko, gdy ktoś go
//! pokazuje.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::Result;
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use steelngine_core::oled::SPECTRUM;

use crate::dsp::{Frame, RATE};
use crate::nap::Nap;
use crate::wasapi::{self, Mode, Stream};

const SIZE: usize = 2048;
const LOW: f32 = 40.0;
const HIGH: f32 = 14_000.0;

#[derive(Default)]
pub struct Shared {
    wanted: AtomicBool,
    stop: AtomicBool,
    worker: OnceLock<thread::Thread>,
    device: Mutex<Option<String>>,
    bands: Mutex<[f32; SPECTRUM]>,
}

impl Shared {
    pub fn listen_to(&self, device: Option<String>) {
        let mut current = self.device.lock().unwrap();
        if *current != device {
            self.wanted.store(device.is_some(), Relaxed);
            *current = device;
            self.wake();
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
        self.wake();
    }

    fn wake(&self) {
        if let Some(worker) = self.worker.get() {
            worker.unpark();
        }
    }

    pub fn bands(&self) -> Vec<u8> {
        if !self.wanted.load(Relaxed) {
            return Vec::new();
        }
        let bands = self.bands.lock().unwrap();
        bands.iter().map(|b| (b * 255.0) as u8).collect()
    }
}

pub fn spawn(shared: Arc<Shared>) -> JoinHandle<()> {
    thread::spawn(move || {
        wasapi::init_thread();
        let _ = shared.worker.set(thread::current());
        let mut analyzer = None;
        while !shared.stop.load(Relaxed) {
            let device = shared.device.lock().unwrap().clone();
            let Some(device) = device else {
                // Bez wizualizacji nie planujemy FFT ani cyklicznych pobudek.
                thread::park();
                continue;
            };
            if listen(&device, &shared, analyzer.get_or_insert_with(Analyzer::new)).is_err() {
                // Odłączone słuchawki wrócą, więc próbujemy dalej.
                thread::park_timeout(Duration::from_secs(1));
            }
            *shared.bands.lock().unwrap() = [0.0; SPECTRUM];
        }
    })
}

fn listen(device: &str, shared: &Shared, analyzer: &mut Analyzer) -> Result<()> {
    let stream = Stream::open(device, Mode::Loopback)?;
    let nap = Nap::new();
    while shared.wanted.load(Relaxed) && !shared.stop.load(Relaxed) {
        if shared.device.lock().unwrap().as_deref() != Some(device) {
            return Ok(());
        }
        let mut heard = false;
        stream.wait(Duration::from_millis(30));
        stream.read(|frames| {
            heard = true;
            analyzer.add(frames);
        })?;
        if !heard {
            // Gdy nic nie gra, Windows milczy, a widmo ma opaść.
            analyzer.add(&[[0.0; 2]; 960]);
        }
        let bands = analyzer.run();
        *shared.bands.lock().unwrap() = bands;
        nap.rest(Duration::from_millis(12));
    }
    Ok(())
}

/// Słupki mają tę samą wysokość niezależnie od głośności, z jaką słuchasz.
/// Dopiero dźwięk cichszy niż ten próg robi się na wykresie niższy.
const QUIETEST: f32 = -30.0;
const SPAN: f32 = 48.0;

struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    recent: Vec<f32>,
    window: Vec<f32>,
    work: Vec<Complex32>,
    shown: [f32; SPECTRUM],
    /// Najgłośniejsze pasmo z ostatnich sekund, w dB.
    top: f32,
}

impl Analyzer {
    fn new() -> Self {
        let hann = |n: usize| {
            let turn = std::f32::consts::TAU * n as f32 / SIZE as f32;
            0.5 - 0.5 * turn.cos()
        };
        Self {
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            recent: vec![0.0; SIZE],
            window: (0..SIZE).map(hann).collect(),
            work: vec![Complex32::default(); SIZE],
            shown: [0.0; SPECTRUM],
            top: QUIETEST,
        }
    }

    fn add(&mut self, frames: &[Frame]) {
        self.recent
            .extend(frames.iter().map(|f| (f[0] + f[1]) * 0.5));
        let extra = self.recent.len() - SIZE;
        self.recent.drain(..extra);
    }

    fn run(&mut self) -> [f32; SPECTRUM] {
        for ((out, x), w) in self.work.iter_mut().zip(&self.recent).zip(&self.window) {
            *out = Complex32::new(x * w, 0.0);
        }
        self.fft.process(&mut self.work);
        let edge = |n: usize| LOW * (HIGH / LOW).powf(n as f32 / SPECTRUM as f32);
        let mut levels = [0f32; SPECTRUM];
        for (n, level) in levels.iter_mut().enumerate() {
            let bin = |freq: f32| (freq * SIZE as f32 / RATE).round() as usize;
            let from = bin(edge(n)).max(1);
            let to = bin(edge(n + 1)).max(from + 1).min(SIZE / 2);
            let power = self.work[from..to]
                .iter()
                .fold(0f32, |m, c| m.max(c.norm_sqr()));
            // Pełna skala sinusa po oknie Hanna to SIZE / 4.
            let db = 10.0 * (power / (SIZE as f32 / 4.0).powi(2)).max(1e-10).log10();
            // Muzyka ma mniej energii u góry, więc sopran podnosimy.
            let tilt = n as f32 / SPECTRUM as f32 * 18.0;
            *level = db + tilt;
        }
        // Opada o około 6 dB na sekundę: nadąża za pokrętłem, a przerwa w utworze
        // nie pompuje słupków.
        let loudest = levels.iter().copied().fold(QUIETEST, f32::max);
        self.top = loudest.max(self.top - 0.08);
        for (shown, level) in self.shown.iter_mut().zip(levels) {
            let level = ((level - self.top + SPAN) / (SPAN + 4.0)).clamp(0.0, 1.0);
            // Rośnie od razu, opada łagodnie.
            *shown = if level > *shown {
                *shown + (level - *shown) * 0.7
            } else {
                *shown + (level - *shown) * 0.22
            };
        }
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lights_its_own_band_and_silence_fades() {
        let loudest = |analyzer: &mut Analyzer, freq: f32, level: f32| {
            let tone: Vec<Frame> = (0..SIZE)
                .map(|n| [(n as f32 * freq * std::f32::consts::TAU / RATE).sin() * level; 2])
                .collect();
            let mut bands = [0.0; SPECTRUM];
            for _ in 0..20 {
                analyzer.add(&tone);
                bands = analyzer.run();
            }
            let top = (0..SPECTRUM).max_by(|a, b| bands[*a].total_cmp(&bands[*b]));
            (top.unwrap(), bands)
        };
        // Przy pokrętle skręconym prawie do zera widmo ma dalej żyć.
        let (quiet, bands) = loudest(&mut Analyzer::new(), 100.0, 0.003);
        assert!(bands[quiet] > 0.4, "{bands:?}");
        let mut analyzer = Analyzer::new();
        let (low, _) = loudest(&mut analyzer, 100.0, 0.3);
        assert_eq!(quiet, low);
        let (high, bands) = loudest(&mut analyzer, 6000.0, 0.3);
        assert!((3..8).contains(&low), "{low}");
        assert!((25..29).contains(&high), "{high}");
        assert!(bands[high] > 0.7 && bands[0] < 0.2, "{bands:?}");
        for _ in 0..60 {
            analyzer.add(&[[0.0; 2]; SIZE]);
            analyzer.run();
        }
        assert!(analyzer.shown.iter().all(|b| *b < 0.01));
    }
}
