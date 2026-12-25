//! Kolory i ustawienia efektów RGB.
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn scale(self, by: f32) -> Self {
        let f = |c: u8| (c as f32 * by.clamp(0.0, 1.0)).round() as u8;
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
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Self(f(self.0, other.0), f(self.1, other.1), f(self.2, other.2))
    }

    /// Barwa 0.0–1.0 przy pełnym nasyceniu.
    pub fn hue(h: f32) -> Self {
        let h = h.rem_euclid(1.0) * 6.0;
        let x = 1.0 - (h % 2.0 - 1.0).abs();
        let (r, g, b) = match h as u32 {
            0 => (1.0, x, 0.0),
            1 => (x, 1.0, 0.0),
            2 => (0.0, 1.0, x),
            3 => (0.0, x, 1.0),
            4 => (x, 0.0, 1.0),
            _ => (1.0, 0.0, x),
        };
        let f = |v: f32| (v * 255.0).round() as u8;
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
