//! Shared parametric EQ settings, filter design and frequency response.
use serde::{Deserialize, Serialize};

use std::f64::consts::PI;

pub const BANDS: usize = 10;
pub const RATE: f64 = 48_000.0;

/// Efekt działający wewnątrz silnika dźwięku Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectState {
    /// Niezainstalowany.
    #[default]
    Absent,
    /// Wpięty, ale nic jeszcze przez niego nie szło.
    Waiting,
    Working,
    /// Wpięty, a Windows go nie wczytuje.
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BandKind {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub on: bool,
    pub kind: BandKind,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub name: String,
    pub on: bool,
    /// Wzmocnienie całego kanału w dB.
    pub gain: f32,
    pub bands: [Band; BANDS],
}

impl Default for Equalizer {
    fn default() -> Self {
        const FREQS: [f32; BANDS] = [
            31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
        ];
        Self {
            name: ngine_core::t!("steel.eq.flat").into(),
            on: true,
            gain: 0.0,
            bands: FREQS.map(|freq| Band {
                on: true,
                kind: BandKind::Peak,
                freq,
                gain: 0.0,
                q: std::f32::consts::FRAC_1_SQRT_2,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Coefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

/// Filtr drugiego rzędu według wzorów Roberta Bristow-Johnsona.
pub fn design(band: &Band) -> Coefficients {
    design_at(band, RATE)
}

/// To samo dla innej częstotliwości próbkowania.
pub fn design_at(band: &Band, rate: f64) -> Coefficients {
    let freq = (band.freq as f64).clamp(10.0, 23_000.0f64.min(rate * 0.479));
    let q = (band.q as f64).max(0.05);
    let a = 10f64.powf(band.gain as f64 / 40.0);
    let w = 2.0 * PI * freq / rate;
    let (sin, cos) = w.sin_cos();
    let alpha = sin / (2.0 * q);
    let shelf = 2.0 * a.sqrt() * alpha;
    let (b0, b1, b2, a0, a1, a2) = match band.kind {
        BandKind::Peak => (
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        ),
        BandKind::LowShelf => (
            a * ((a + 1.0) - (a - 1.0) * cos + shelf),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - shelf),
            (a + 1.0) + (a - 1.0) * cos + shelf,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - shelf,
        ),
        BandKind::HighShelf => (
            a * ((a + 1.0) + (a - 1.0) * cos + shelf),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - shelf),
            (a + 1.0) - (a - 1.0) * cos + shelf,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - shelf,
        ),
        BandKind::LowPass => {
            let k = (1.0 - cos) / 2.0;
            (k, 2.0 * k, k, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
        }
        BandKind::HighPass => {
            let k = (1.0 + cos) / 2.0;
            (k, -2.0 * k, k, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
        }
        BandKind::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
    };
    Coefficients {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

impl Coefficients {
    fn db(&self, freq: f32) -> f32 {
        let w = 2.0 * PI * freq as f64 / RATE;
        let part = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = c1 * w.sin() + c2 * (2.0 * w).sin();
            re * re + im * im
        };
        let power = part(self.b0, self.b1, self.b2) / part(1.0, self.a1, self.a2);
        (10.0 * power.max(1e-9).log10()) as f32
    }
}

/// Charakterystyka samych pasm w dB, bez wzmocnienia całości.
pub fn response(eq: &Equalizer, freqs: impl Iterator<Item = f32>) -> Vec<f32> {
    let filters: Vec<_> = eq.bands.iter().filter(|b| b.on).map(design).collect();
    freqs
        .map(|f| filters.iter().map(|c| c.db(f)).sum())
        .collect()
}
