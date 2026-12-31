//! Kolory, ustawienia efektów RGB i profile gier.
use crate::equalizer::Equalizer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Zmiany, które obowiązują, gdy na wierzchu jest dana gra.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    /// Nazwa pliku, na przykład `cs2.exe`.
    pub exe: String,
    pub on: bool,
    pub game_eq: Option<Equalizer>,
    pub lighting: Option<Lighting>,
    pub dpi: Option<Vec<u16>>,
    pub other_dpi: BTreeMap<String, Vec<u16>>,
    pub macros_off: bool,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// To samo co `round() as u8` dla każdej wartości `f32`, ale bez wywołania
/// biblioteki, bo trafia tu każdy kanał każdej diody. Równe 0,5 zawyżyłoby
/// liczbę tuż przed połówką.
fn byte(value: f32) -> u8 {
    const HALF: f32 = 0.5_f32.next_down();
    (value + HALF) as u8
}

impl Rgb {
    pub fn scale(self, by: f32) -> Self {
        let f = |c: u8| byte(c as f32 * by.clamp(0.0, 1.0));
        Self(f(self.0), f(self.1), f(self.2))
    }

    /// Wzór bez wygaszonych obszarów (np. tęcza) przepuszcza część
    /// koloru tła. Brak tła nie przyciemnia dotychczasowych ustawień.
    pub fn over(self, background: Self) -> Self {
        if background == Self::default() {
            self
        } else {
            background.mix(self, 2. / 3.)
        }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| byte(a as f32 + (b as f32 - a as f32) * t);
        Self(f(self.0, other.0), f(self.1, other.1), f(self.2, other.2))
    }

    /// Barwa 0.0–1.0 przy pełnym nasyceniu.
    pub fn hue(h: f32) -> Self {
        let h = (h - h.floor()) * 6.0;
        let sector = h as u32;
        // `h % 2.0` bez wywołania biblioteki.
        let x = 1.0 - (h - (sector & !1) as f32 - 1.0).abs();
        let (r, g, b) = match sector {
            0 => (1.0, x, 0.0),
            1 => (x, 1.0, 0.0),
            2 => (0.0, 1.0, x),
            3 => (0.0, x, 1.0),
            4 => (x, 0.0, 1.0),
            _ => (1.0, 0.0, x),
        };
        let f = |v: f32| byte(v * 255.0);
        Self(f(r), f(g), f(b))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Urządzenie świeci samo, tak jak zapisano w jego pamięci.
    Device,
    Off,
    Solid,
    Gradient,
    Breathe,
    /// Całość powoli zmienia kolor.
    Cycle,
    Heartbeat,
    Aurora,
    Lava,
    Ocean,
    Plasma,
    Rainbow,
    Wave,
    Stripes,
    Comet,
    /// Światło biega tam i z powrotem.
    Scanner,
    Swirl,
    Radar,
    Fire,
    Stars,
    Rain,
    Storm,
    /// Klawisz rozświetla się po naciśnięciu.
    Reactive,
    Ripple,
    Desk,
    Cross,
    /// Pasek rośnie razem z tempem pisania.
    Typing,
    /// Najczęściej używane klawisze świecą najmocniej.
    Usage,
    /// Słupki widma dźwięku.
    Spectrum,
    /// Kolory widma na całej wysokości.
    Bands,
    Volume,
    /// Całość świeci w rytm basu.
    Pulse,
    /// Każde uderzenie basu wysyła krąg od środka.
    Beats,
    Sparks,
}

impl Effect {
    pub const GROUPS: [(&'static str, &'static [(Effect, &'static str)]); 4] = [
        (
            "Spokojne",
            &[
                (Effect::Device, "Fabryczne"),
                (Effect::Off, "Brak"),
                (Effect::Solid, "Stałe"),
                (Effect::Gradient, "Przejście"),
                (Effect::Breathe, "Oddech"),
                (Effect::Cycle, "Zmiana kolorów"),
                (Effect::Heartbeat, "Bicie serca"),
                (Effect::Aurora, "Zorza"),
                (Effect::Lava, "Lawa"),
                (Effect::Ocean, "Morze"),
                (Effect::Plasma, "Plazma"),
            ],
        ),
        (
            "W ruchu",
            &[
                (Effect::Rainbow, "Tęcza"),
                (Effect::Wave, "Fala"),
                (Effect::Stripes, "Pasy"),
                (Effect::Comet, "Kometa"),
                (Effect::Scanner, "Skaner"),
                (Effect::Swirl, "Wir"),
                (Effect::Radar, "Radar"),
                (Effect::Fire, "Ogień"),
                (Effect::Stars, "Gwiazdy"),
                (Effect::Rain, "Deszcz"),
                (Effect::Storm, "Burza"),
            ],
        ),
        (
            "Po naciśnięciu",
            &[
                (Effect::Reactive, "Reakcja"),
                (Effect::Desk, "Biurko"),
                (Effect::Ripple, "Kręgi"),
                (Effect::Cross, "Krzyż"),
                (Effect::Typing, "Tempo pisania"),
                (Effect::Usage, "Mapa używania"),
            ],
        ),
        (
            "Do muzyki",
            &[
                (Effect::Spectrum, "Widmo muzyki"),
                (Effect::Bands, "Pasma"),
                (Effect::Volume, "Głośność"),
                (Effect::Pulse, "Rytm basu"),
                (Effect::Beats, "Uderzenia basu"),
                (Effect::Sparks, "Iskry"),
            ],
        ),
    ];

    pub fn needs_sound(self) -> bool {
        matches!(
            self,
            Effect::Spectrum
                | Effect::Bands
                | Effect::Volume
                | Effect::Pulse
                | Effect::Beats
                | Effect::Sparks
        )
    }

    pub fn needs_keys(self) -> bool {
        matches!(
            self,
            Effect::Desk
                | Effect::Reactive
                | Effect::Ripple
                | Effect::Cross
                | Effect::Typing
                | Effect::Usage
        )
    }
}

/// Opcjonalna warstwa barw nad wzorem. Dotychczasowe profile domyślnie
/// korzystają z własnej palety wybranego efektu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tint {
    #[default]
    Original,
    Dual,
    Gradient,
}

impl Tint {
    pub fn options() -> [(Self, &'static str); 3] {
        [
            (Self::Original, crate::t!("hub.tint.original")),
            (Self::Dual, crate::t!("hub.tint.dual")),
            (Self::Gradient, crate::t!("hub.tint.gradient")),
        ]
    }

    /// Pierwszy kolor rysuje efekt, drugi zachowuje kontrast wewnątrz
    /// wielobarwnych wzorów. Tło jest niezależne od obu.
    pub fn colors(self, primary: Rgb, secondary: Rgb, position: f32, phase: f32) -> (Rgb, Rgb) {
        match self {
            Self::Original => (primary, secondary),
            Self::Dual => {
                let t = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
                (primary.mix(secondary, t), secondary.mix(primary, t))
            }
            Self::Gradient => {
                let color = primary.mix(secondary, position);
                (color, color.scale(0.28))
            }
        }
    }

    pub fn fixed_phase(position: f32) -> f32 {
        if position < 0.5 { 0. } else { 0.5 }
    }
}

/// Gotowe zestawy kolorów.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Palette {
    /// Dwa kolory wybrane przez użytkownika.
    #[default]
    Own,
    Rainbow,
    Neon,
    Sunset,
    Ocean,
    Forest,
    Ice,
    Candy,
    Lava,
    Toxic,
}

impl Palette {
    pub const ALL: [(Palette, &'static str); 10] = [
        (Palette::Own, "Własne"),
        (Palette::Rainbow, "Tęcza"),
        (Palette::Neon, "Neon"),
        (Palette::Sunset, "Zachód słońca"),
        (Palette::Ocean, "Ocean"),
        (Palette::Forest, "Las"),
        (Palette::Ice, "Lód"),
        (Palette::Candy, "Cukierki"),
        (Palette::Lava, "Żar"),
        (Palette::Toxic, "Toksyczne"),
    ];
}

/// W którą stronę układa się wzór.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    #[default]
    Across,
    Up,
    Diagonal,
    Center,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    pub effect: Effect,
    /// Parametry wspólnego renderera poza pierwotnym formatem. Brak pola
    /// zachowuje zgodność historycznych profili i ich próbkowania.
    #[serde(rename = "studio_v1", skip_serializing_if = "Option::is_none")]
    pub studio: Option<crate::desk::LocalEffect>,
    pub tint: Tint,
    pub color: Rgb,
    pub accent: Rgb,
    pub background: Rgb,
    pub brightness: f32,
    pub speed: f32,
    pub reverse: bool,
    pub palette: Palette,
    pub axis: Axis,
    /// Wielkość wzoru. 0.5 to zwykła.
    pub size: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            effect: Effect::Device,
            studio: None,
            tint: Tint::Original,
            color: Rgb(255, 24, 0),
            accent: Rgb(255, 255, 255),
            background: Rgb::default(),
            brightness: 1.0,
            speed: 0.4,
            reverse: false,
            palette: Palette::Own,
            axis: Axis::Across,
            size: 0.5,
        }
    }
}

impl Lighting {
    /// Barwa pojedynczej strefy, wspólna dla klawiszy, pasków i myszy.
    pub fn tinted(&self, position: f32, phase: f32) -> Self {
        if self.tint == Tint::Original {
            return self.clone();
        }
        let phase = if matches!(self.effect, Effect::Solid | Effect::Gradient) {
            Tint::fixed_phase(position)
        } else {
            phase
        };
        let (color, accent) = self.tint.colors(self.color, self.accent, position, phase);
        Self {
            color,
            accent,
            palette: Palette::Own,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tint_tests {
    use super::*;
    #[test]
    fn legacy_lighting_defaults_and_both_ends_of_each_color_mode() {
        let light: Lighting = serde_json::from_str("{}").unwrap();
        assert_eq!(light.tint, Tint::Original);
        let (a, b) = (light.color, light.accent);
        assert_eq!(Tint::Gradient.colors(a, b, 0., 0.4).0, a);
        assert_eq!(Tint::Gradient.colors(a, b, 1., 0.4).0, b);
        assert_eq!(Tint::Dual.colors(a, b, 0.2, 0.), (a, b));
        assert_eq!(Tint::Dual.colors(a, b, 0.2, 0.5), (b, a));
    }

    #[test]
    fn colors_round_exactly_like_the_library_functions() {
        for whole in 0..=u8::MAX {
            let half = f32::from(whole) + 0.5;
            for value in [half.next_down(), half, half.next_up(), half - 0.5] {
                assert_eq!(byte(value), value.round() as u8, "{value}");
            }
        }
        for step in -5000..5000 {
            let turn = step as f32 / 1536.0;
            let h = turn.rem_euclid(1.0) * 6.0;
            let level = 1.0 - (h % 2.0 - 1.0).abs();
            let Rgb(r, g, b) = Rgb::hue(turn);
            let mut channels = [r, g, b];
            channels.sort_unstable();
            assert_eq!(channels, [0, (level * 255.0).round() as u8, 255], "{turn}");
        }
    }
}
