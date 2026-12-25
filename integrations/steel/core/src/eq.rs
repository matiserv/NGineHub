//! Matematyka korektora: współczynniki filtrów i ich wykres.

use std::f64::consts::PI;

use crate::config::{Band, BandKind, Equalizer};

pub const RATE: f64 = 48_000.0;

/// Środki pasm korektora w stacji.
pub const STATION_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0,
];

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

/// Najbliższe ustawienie korektora w stacji. Stacja ma sztywne pasma co oktawę
/// i zakres ±10 dB, więc zbyt wysoki wykres obniżamy w całości.
pub fn for_station(eq: &Equalizer) -> [f32; 10] {
    let mut bands = STATION_FREQS.map(|center| {
        let around = [-0.35f32, 0.0, 0.35].map(|octave| center * 2f32.powf(octave));
        response(eq, around.into_iter()).iter().sum::<f32>() / 3.0
    });
    let over = bands.iter().fold(0f32, |m, b| m.max(*b)) - 10.0;
    for band in &mut bands {
        *band = ((*band - over.max(0.0)).clamp(-10.0, 10.0) * 2.0).round() / 2.0;
    }
    bands
}

/// Zapis zgodny z Equalizer APO i AutoEq.
pub fn to_text(eq: &Equalizer) -> String {
    let mut text = format!("Preamp: {:.1} dB\n", eq.gain);
    for (n, band) in eq.bands.iter().enumerate() {
        let on = if band.on { "ON" } else { "OFF" };
        let (kind, gain) = match band.kind {
            BandKind::Peak => ("PK", true),
            BandKind::LowShelf => ("LSC", true),
            BandKind::HighShelf => ("HSC", true),
            BandKind::LowPass => ("LPQ", false),
            BandKind::HighPass => ("HPQ", false),
            BandKind::Notch => ("NO", false),
        };
        text += &format!("Filter {}: {on} {kind} Fc {:.0} Hz", n + 1, band.freq);
        if gain {
            text += &format!(" Gain {:.1} dB", band.gain);
        }
        text += &format!(" Q {:.3}\n", band.q);
    }
    text
}

/// Czyta zapis Equalizer APO. `None`, gdy nie ma w nim żadnego filtra.
pub fn from_text(text: &str) -> Option<Equalizer> {
    let mut eq = Equalizer {
        name: ngine_core::t!("steel.presets.pasted").into(),
        ..Default::default()
    };
    for band in &mut eq.bands {
        band.on = false;
    }
    let mut used = 0;
    for line in text.lines() {
        let line = line.trim().replace(',', ".");
        let words: Vec<&str> = line.split_whitespace().collect();
        let after = |name: &str| -> Option<f32> {
            let at = words.iter().position(|w| w.eq_ignore_ascii_case(name))?;
            words
                .get(at + 1)?
                .parse()
                .ok()
                .filter(|v: &f32| v.is_finite())
        };
        if let Some(gain) = after("Preamp:") {
            eq.gain = gain.clamp(-24.0, 24.0);
        }
        if !line.starts_with("Filter") || used == eq.bands.len() {
            continue;
        }
        let kind = words.iter().find_map(|word| {
            Some(match *word {
                "PK" | "PEQ" | "Modal" => BandKind::Peak,
                "LS" | "LSC" | "LSQ" => BandKind::LowShelf,
                "HS" | "HSC" | "HSQ" => BandKind::HighShelf,
                "LP" | "LPQ" => BandKind::LowPass,
                "HP" | "HPQ" => BandKind::HighPass,
                "NO" => BandKind::Notch,
                _ => return None,
            })
        });
        let (Some(kind), Some(freq)) = (kind, after("Fc")) else {
            continue;
        };
        eq.bands[used] = Band {
            on: words.contains(&"ON"),
            kind,
            freq: freq.clamp(20.0, 20_000.0),
            gain: after("Gain").unwrap_or(0.0).clamp(-18.0, 18.0),
            q: after("Q").unwrap_or(0.707).clamp(0.2, 10.0),
        };
        used += 1;
    }
    (used > 0).then_some(eq)
}

/// Gotowe korektory: nazwa, wzmocnienie całości i pasma (częstotliwość, dB, Q).
pub fn ready_made() -> Vec<Equalizer> {
    type Shape = (&'static str, f32, &'static [(BandKind, f32, f32, f32)]);
    use BandKind::{HighPass, HighShelf, LowShelf, Peak};
    const SHAPES: [Shape; 9] = [
        ("Płaski", 0.0, &[]),
        (
            "Kroki i strzały",
            -3.0,
            &[
                (LowShelf, 110.0, -5.0, 0.7),
                (Peak, 300.0, -2.0, 1.0),
                (Peak, 2600.0, 4.0, 1.1),
                (Peak, 4500.0, 3.0, 1.6),
                (Peak, 7500.0, -1.5, 2.5),
            ],
        ),
        (
            "Mocny bas",
            -5.0,
            &[(LowShelf, 90.0, 6.0, 0.8), (Peak, 220.0, -1.5, 1.0)],
        ),
        (
            "Muzyka",
            -3.0,
            &[
                (LowShelf, 100.0, 3.0, 0.7),
                (Peak, 400.0, -1.5, 0.9),
                (HighShelf, 9000.0, 2.5, 0.7),
            ],
        ),
        (
            "Film",
            -3.0,
            &[
                (LowShelf, 80.0, 3.5, 0.7),
                (Peak, 1800.0, 2.5, 0.9),
                (HighShelf, 10_000.0, 1.0, 0.7),
            ],
        ),
        (
            "Wyraźna mowa",
            -2.0,
            &[
                (HighPass, 110.0, 0.0, 0.7),
                (Peak, 300.0, -3.0, 1.0),
                (Peak, 2800.0, 3.5, 0.9),
                (HighShelf, 8000.0, -1.0, 0.7),
            ],
        ),
        (
            "Mniej syczenia",
            0.0,
            &[(Peak, 6500.0, -5.0, 2.2), (HighShelf, 10_000.0, -2.0, 0.7)],
        ),
        (
            "Na noc",
            0.0,
            &[
                (LowShelf, 150.0, -8.0, 0.7),
                (Peak, 2500.0, 2.0, 0.8),
                (HighShelf, 9000.0, -3.0, 0.7),
            ],
        ),
        (
            "Głos radiowy",
            -3.0,
            &[
                (HighPass, 80.0, 0.0, 0.7),
                (Peak, 160.0, 3.0, 1.0),
                (Peak, 420.0, -3.0, 1.2),
                (Peak, 3500.0, 3.0, 0.9),
                (HighShelf, 10_000.0, 2.0, 0.7),
            ],
        ),
    ];
    SHAPES
        .iter()
        .map(|(name, gain, bands)| {
            let mut eq = Equalizer {
                name: ngine_core::i18n::label(name).into(),
                gain: *gain,
                ..Default::default()
            };
            for (slot, (kind, freq, gain, q)) in eq.bands.iter_mut().zip(*bands) {
                *slot = Band {
                    on: true,
                    kind: *kind,
                    freq: *freq,
                    gain: *gain,
                    q: *q,
                };
            }
            // Wolne pasma rozkładamy tak, żeby nie leżały jedno na drugim.
            let free = eq.bands.len() - bands.len();
            for (n, slot) in eq.bands[bands.len()..].iter_mut().enumerate() {
                if !bands.is_empty() {
                    let at = (n as f32 + 0.5) / free as f32;
                    slot.freq = (30.0 * (16_000.0f32 / 30.0).powf(at)).round();
                }
            }
            eq
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(kind: BandKind, freq: f32, gain: f32) -> Equalizer {
        let mut eq = Equalizer::default();
        eq.bands[0] = Band {
            on: true,
            kind,
            freq,
            gain,
            q: std::f32::consts::FRAC_1_SQRT_2,
        };
        eq
    }

    #[test]
    fn curve_peaks_where_the_band_is() {
        let at = |eq: &Equalizer, f: f32| response(eq, [f].into_iter())[0];
        let peak = single(BandKind::Peak, 1000.0, 6.0);
        assert!((at(&peak, 1000.0) - 6.0).abs() < 0.01);
        assert!(at(&peak, 30.0).abs() < 0.1);
        let shelf = single(BandKind::LowShelf, 100.0, -12.0);
        assert!((at(&shelf, 10.0) + 12.0).abs() < 0.3);
        assert!(at(&shelf, 5000.0).abs() < 0.1);
    }

    #[test]
    fn station_curve_keeps_its_shape_within_limits() {
        assert_eq!(for_station(&Equalizer::default()), [0.0; 10]);
        let mut eq = single(BandKind::Peak, 60.0, 12.0);
        eq.bands[1] = Band {
            gain: 9.0,
            freq: 90.0,
            ..eq.bands[0]
        };
        let bands = for_station(&eq);
        assert!(bands.iter().all(|b| (-10.0..=10.0).contains(b)));
        assert_eq!(bands.iter().copied().fold(f32::MIN, f32::max), 10.0);
        assert!(bands[1] > bands[3] && bands[3] > bands[9]);
    }

    #[test]
    fn equalizers_survive_the_clipboard() {
        for eq in ready_made() {
            let back = from_text(&to_text(&eq)).unwrap();
            assert_eq!(back.gain, eq.gain);
            for (a, b) in back.bands.iter().zip(&eq.bands) {
                assert_eq!(
                    (a.on, a.kind, a.freq, a.gain),
                    (b.on, b.kind, b.freq, b.gain)
                );
                assert!((a.q - b.q).abs() < 0.001);
            }
        }
    }

    #[test]
    fn autoeq_files_are_understood() {
        let text = "Preamp: -6,1 dB\nFilter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70\n\
                    Filter 2: OFF PK Fc 3200 Hz Gain -4.0 dB Q 2.10\nGraphicEQ: 20 1; 30 2";
        let eq = from_text(text).unwrap();
        assert_eq!((eq.gain, eq.bands[0].kind), (-6.1, BandKind::LowShelf));
        assert_eq!((eq.bands[0].freq, eq.bands[0].gain), (105.0, 5.5));
        assert!(eq.bands[0].on && !eq.bands[1].on && !eq.bands[2].on);
        assert!(from_text("cokolwiek innego").is_none());
        assert!(from_text("Filter 1: ON PK Fc NaN Hz").is_none());
    }
}
