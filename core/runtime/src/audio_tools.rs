//! Modele miksera, mikrofonu i wirtualnych połączeń audio.
use crate::equalizer::Equalizer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VolumeReview {
    pub legacy: std::collections::BTreeMap<String, f32>,
    #[serde(default)]
    pub disconnected: std::collections::BTreeMap<String, usize>,
    #[serde(default)]
    pub check_mic: bool,
    pub broken: bool,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum VolumeChoice {
    ArchiveBroken,
    AcknowledgeMic,
    Restore {
        name: String,
        base: f32,
        output: String,
    },
    Skip {
        name: String,
        base: f32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatMixSource {
    #[default]
    Dial,
    Slider,
}

/// Dźwięk, który trafia na wybrane wyjście Windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channels {
    /// Identyfikator wyjścia, na którym słuchasz.
    pub output: Option<String>,
    pub follow_default: bool,
    pub mix_source: ChatMixSource,
    /// Od -100 (tylko Gra) do 100 (tylko Czat), przed zastosowaniem dial_floor.
    pub balance: i16,
    pub game: Channel,
    pub chat: Channel,
    /// Only explicitly assigned applications participate in direct mixing.
    pub game_apps: Vec<String>,
    #[serde(default)]
    pub review_game_assignments: bool,
    /// Programy do rozmów, bez rozszerzenia.
    pub chat_apps: Vec<String>,
    /// Głośność poszczególnych programów, gdy grają prosto w słuchawki.
    pub volumes: BTreeMap<String, f32>,
    /// Poniżej tej części pokrętło nie ścisza kanału. 0.0: aż do ciszy.
    pub dial_floor: f32,
    /// Ściszaj Grę, gdy ktoś mówi na Czacie.
    pub duck: bool,
    /// Położenie głośności Gry na czas rozmowy, 0.0–1.0.
    pub duck_level: f32,
    /// Czy Gra i Czat mają być domyślnymi urządzeniami Windows.
    pub take_defaults: bool,
}

impl Default for Channels {
    fn default() -> Self {
        Self {
            output: None,
            follow_default: false,
            mix_source: ChatMixSource::default(),
            balance: 0,
            game: Channel::default(),
            chat: Channel::default(),
            game_apps: Vec::new(),
            review_game_assignments: false,
            chat_apps: [
                "discord",
                "discordptb",
                "discordcanary",
                "vesktop",
                "teamspeak",
                "ts3client_win64",
                "mumble",
                "ms-teams",
                "zoom",
                "skype",
                "slack",
                "signal",
            ]
            .map(String::from)
            .to_vec(),
            volumes: BTreeMap::new(),
            dial_floor: 0.0,
            duck: false,
            duck_level: 0.5,
            take_defaults: false,
        }
    }
}

/// Nazwa programu bez rozszerzenia, małymi literami.
pub fn program_key(exe: &str) -> String {
    let exe = exe.to_lowercase();
    exe.strip_suffix(".exe").unwrap_or(&exe).to_string()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    /// Wirtualne wyjście, z którego silnik zbiera dźwięk.
    pub device: Option<String>,
    /// Położenie suwaka 0.0–1.0.
    pub volume: f32,
    pub muted: bool,
    pub eq: Equalizer,
    /// Czyszczenie głosu rozmówców.
    pub clean: bool,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            device: None,
            volume: 1.0,
            muted: false,
            eq: Equalizer::default(),
            clean: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Denoiser {
    Off,
    DeepFilter,
    Nvidia,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mic {
    /// Prawdziwy mikrofon.
    pub input: Option<String>,
    /// Wirtualne wyjście, które Discord widzi jako mikrofon.
    pub output: Option<String>,
    /// Czy drugi koniec tego kabla ma być domyślnym mikrofonem Windows.
    pub take_default: bool,
    pub muted: bool,
    pub denoiser: Denoiser,
    /// 0.0–1.0: ile szumu wolno usunąć.
    pub strength: f32,
    pub high_pass: bool,
    pub gate: bool,
    pub gate_db: f32,
    pub stabilizer: bool,
    /// 0.0–1.0.
    pub stabilizer_amount: f32,
    pub eq: Equalizer,
    /// Odsłuch siebie w słuchawkach, 0.0 wyłącza.
    pub monitor: f32,
    /// Folder z NVIDIA Audio Effects SDK.
    pub nvidia_path: Option<String>,
}

impl Default for Mic {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            take_default: false,
            muted: false,
            denoiser: Denoiser::DeepFilter,
            strength: 1.0,
            high_pass: true,
            gate: true,
            gate_db: -45.0,
            stabilizer: true,
            stabilizer_amount: 0.5,
            eq: Equalizer::default(),
            monitor: 0.0,
            nvidia_path: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Kabel, czyli urządzenie bez głośnika na końcu.
    pub is_virtual: bool,
    /// Sterownik zajął miejsce na systemowy efekt dla tego kierunku audio.
    #[serde(default)]
    pub driver_effects: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Health {
    /// Brakuje wybranego urządzenia.
    #[default]
    Unset,
    Running,
    Failed(String),
}

/// Próbka do porównania silników głosu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sample {
    #[default]
    None,
    Recording,
    Processing,
    Ready {
        nvidia: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SampleKind {
    Raw,
    DeepFilter,
    Nvidia,
}

/// Poziomy w dBFS i liczniki, wysyłane często.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meters {
    pub game: f32,
    pub chat: f32,
    pub mic_in: f32,
    pub mic_out: f32,
    /// Średni czas czyszczenia jednej ramki 10 ms.
    pub denoise_ms: f32,
    /// Dźwięk czekający w buforach między kanałami a słuchawkami.
    pub buffered_ms: f32,
    /// Przerwy w dźwięku od startu.
    pub dropouts: u32,
    /// Szczyty programów grających prosto w słuchawki, w dBFS.
    pub programs: Vec<(String, f32)>,
    /// Czy Gra jest teraz ściszona, bo ktoś mówi.
    pub ducked: bool,
}

impl Default for Meters {
    fn default() -> Self {
        // 0 dBFS to pełna skala. Przed pierwszym pomiarem pokazujemy ciszę.
        Self {
            game: -120.0,
            chat: -120.0,
            mic_in: -120.0,
            mic_out: -120.0,
            denoise_ms: 0.0,
            buffered_ms: 0.0,
            dropouts: 0,
            programs: Vec::new(),
            ducked: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cable {
    /// Udawane wyjście, na którym się gra.
    pub entrance: Device,
    /// Udawany mikrofon, z którego się słucha.
    pub exit: Option<Device>,
}

/// Do czego służy kabel. Jeden kabel niesie jedną rzecz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Free,
    Game,
    Chat,
    Mic,
}
