//! Korektor zapisany w słuchawkach. Rodziny różnią się tylko zapisem pasm.

use std::sync::Arc;

use ngine_core::device::{Choice, Input, Setting, Settings, Unit, Value};
use ngine_core::t;

use crate::settings::Values;

pub const BANDS: [u16; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];
/// Częstotliwości, które rodziny `Half` i `Tenth` dostają w pakiecie.
const CENTRES: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];
/// Dobroć 1,414 w tysięcznych.
const QUALITY: u16 = 1414;

const COMMAND: u8 = 0x33;
/// Kształt ułożony z pasm, a nie wybrany z listy.
const CUSTOM: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// Bajt na pasmo, kroki po 0,5 dB. Liczba to bajt oznaczający 0 dB,
    /// a zarazem największe podbicie w krokach.
    Plain(u8),
    /// Sześć pasm bez podanych częstotliwości, więc tylko gotowe kształty.
    SixBands(u8),
    /// Częstotliwość, rodzaj, wzmocnienie i dobroć. Kroki po 0,5 dB od 20.
    Half,
    /// To samo, ale wzmocnienie ze znakiem w krokach po 0,1 dB.
    Tenth,
}

/// Gotowe kształty w decybelach.
const SHAPES: [[f32; 10]; 4] = [
    [0.0; 10],
    [5.0, 5.0, 4.0, 2.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0],
    [4.0, 3.5, 2.0, -1.0, -2.5, -2.5, -1.0, 2.0, 3.5, 4.0],
    [-5.0, -4.0, -2.0, -1.0, 0.0, 2.0, 5.0, 5.0, 2.0, 0.0],
];

fn presets(own: bool) -> Arc<[Choice]> {
    let ready = [
        (0, t!("steel.eq.flat")),
        (1, t!("steel.eq.bass")),
        (2, t!("steel.eq.smile")),
        (3, t!("steel.controls.steps")),
    ];
    let custom = own.then_some((CUSTOM, t!("steel.eq.user")));
    Choice::list(&ready.into_iter().chain(custom).collect::<Vec<_>>())
}

/// Wzmocnienia gotowego kształtu w krokach po 0,5 dB.
fn half_decibels(preset: u32) -> [i16; 10] {
    let shape = SHAPES.get(preset as usize).unwrap_or(&SHAPES[0]);
    shape.map(|db| (db * 2.0).round() as i16)
}

pub fn is_part(setting: Setting) -> bool {
    matches!(
        setting,
        Setting::EqualiserPreset | Setting::EqualiserBand(_)
    )
}

/// Suwaki dziesięciu pasm. `zero` to krok oznaczający 0 dB.
pub fn bands(settings: Settings, zero: u32, gain: impl Fn(usize) -> Option<u32>) -> Settings {
    let slider = |n| {
        let unit = Unit::HalfDecibels { zero };
        Input::range(gain(n).unwrap_or(zero), 0..=2 * zero, 1, unit)
    };
    BANDS.iter().enumerate().fold(settings, |all, (n, hertz)| {
        all.with(Setting::EqualiserBand(*hertz), slider(n))
    })
}

impl Scale {
    fn zero(self) -> u32 {
        match self {
            Self::Plain(zero) | Self::SixBands(zero) => zero as u32,
            Self::Half | Self::Tenth => 20,
        }
    }

    fn has_bands(self) -> bool {
        !matches!(self, Self::SixBands(_))
    }

    pub fn describe(self, known: &Values, settings: Settings) -> Settings {
        let preset = known.number(Setting::EqualiserPreset).unwrap_or(0);
        let options = presets(self.has_bands());
        let settings = settings.with(Setting::EqualiserPreset, Input::choice(preset, &options));
        if !self.has_bands() {
            return settings;
        }
        let ready = half_decibels(preset);
        bands(settings, self.zero(), |n| {
            let own = known.number(Setting::EqualiserBand(BANDS[n]));
            own.or(Some((self.zero() as i16 + ready[n]) as u32))
        })
    }

    /// Gotowy kształt przestawia suwaki, a ruszony suwak daje własny kształt.
    pub fn reshape(self, changed: Setting, mut draft: Settings) -> Settings {
        match changed {
            Setting::EqualiserBand(_) => {
                draft.set(Setting::EqualiserPreset, Value::Number(CUSTOM));
            }
            Setting::EqualiserPreset => {
                let preset = draft.number(Setting::EqualiserPreset).unwrap_or(CUSTOM);
                if preset != CUSTOM {
                    for (hertz, gain) in BANDS.iter().zip(half_decibels(preset)) {
                        let step = (self.zero() as i16 + gain) as u32;
                        draft.set(Setting::EqualiserBand(*hertz), Value::Number(step));
                    }
                }
            }
            _ => {}
        }
        draft
    }

    /// Wszystkie pasma idą jednym pakietem, nawet gdy zmieniło się jedno.
    pub fn packet(self, wanted: &Values) -> Vec<u8> {
        let zero = self.zero() as i16;
        let preset = wanted.number(Setting::EqualiserPreset).unwrap_or(0);
        let ready = half_decibels(preset);
        let gain = |n: usize| {
            let own = wanted.number(Setting::EqualiserBand(BANDS[n]));
            own.map_or(ready[n], |step| step.min(2 * zero as u32) as i16 - zero)
        };
        let mut bytes = vec![COMMAND];
        match self {
            Self::Plain(_) => bytes.extend((0..10).map(|n| (zero + gain(n)) as u8)),
            // Sześć pasm bierzemy równomiernie z dziesięciu.
            Self::SixBands(_) => bytes.extend((0..6).map(|n| (zero + ready[n * 9 / 5]) as u8)),
            Self::Half | Self::Tenth => {
                for (n, centre) in CENTRES.iter().enumerate() {
                    let level = match self {
                        Self::Half => (zero + gain(n)) as u8,
                        _ => (gain(n) * 5) as i8 as u8,
                    };
                    let [low, high] = centre.to_le_bytes();
                    let [q_low, q_high] = QUALITY.to_le_bytes();
                    bytes.extend([low, high, 1, level, q_low, q_high]);
                }
            }
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Origin, Storage};

    fn described(scale: Scale) -> Settings {
        let empty = Settings::new(Storage::Device, Origin::Assumed);
        scale.describe(&Values::default(), empty)
    }

    fn chosen(scale: Scale, preset: u32) -> Settings {
        let mut draft = described(scale);
        assert!(draft.set(Setting::EqualiserPreset, Value::Number(preset)));
        scale.reshape(Setting::EqualiserPreset, draft)
    }

    #[test]
    fn ready_shapes_use_the_scale_of_each_family() {
        let bytes = |scale, preset| scale_packet(scale, &chosen(scale, preset));
        assert_eq!(
            bytes(Scale::Plain(24), 0),
            [&[0x33][..], &[24; 10]].concat()
        );
        assert_eq!(bytes(Scale::Plain(20), 1)[1..7], [30, 30, 28, 24, 20, 18]);
        assert_eq!(bytes(Scale::SixBands(20), 3)[1..], [10, 12, 18, 24, 30, 20]);
        assert_eq!(bytes(Scale::Half, 1)[1..7], [32, 0, 1, 30, 0x86, 0x05]);
        assert_eq!(bytes(Scale::Tenth, 3)[1..7], [32, 0, 1, 206, 0x86, 0x05]);
    }

    fn scale_packet(scale: Scale, draft: &Settings) -> Vec<u8> {
        scale.packet(&Values::of(draft))
    }

    #[test]
    fn moving_one_band_keeps_the_rest_of_the_shape() {
        let scale = Scale::Plain(20);
        let mut draft = chosen(scale, 1);
        let band = Setting::EqualiserBand(31);
        assert!(draft.set(band, Value::Number(0)));
        let draft = scale.reshape(band, draft);
        assert_eq!(draft.number(Setting::EqualiserPreset), Some(CUSTOM));
        assert_eq!(scale_packet(scale, &draft)[1..7], [0, 30, 28, 24, 20, 18]);
    }
}
