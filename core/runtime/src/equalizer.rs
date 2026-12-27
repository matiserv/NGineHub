//! Shared parametric EQ settings. Response and DSP remain with the audio engine.
use serde::{Deserialize, Serialize};

pub const BANDS: usize = 10;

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
