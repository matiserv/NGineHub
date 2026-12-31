//! Modele miksera, mikrofonu i wirtualnych połączeń audio.
use crate::equalizer::Equalizer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[cfg(windows)]
pub mod remote;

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
    /// Programy przypisane do Gry ręcznie. Pozostałe trafiają tam same.
    pub game_apps: Vec<String>,
    /// Programy do rozmów, bez rozszerzenia.
    pub chat_apps: Vec<String>,
    /// Programy, które użytkownik zostawił poza miksem.
    pub bypass_apps: Vec<String>,
    /// Położenie głośności programów, gdy grają prosto w słuchawki. Powyżej 1.0
    /// program gra głośniej niż jego kanał, bo ktoś podniósł go w Windows.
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
            bypass_apps: Vec::new(),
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

/// Nazwa, pod którą występują dźwięki samego Windows.
pub const SYSTEM_SOUNDS: &str = "system";

/// Kanał miksu, w którym gra program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Game,
    Chat,
}

/// Program bez przypisania to Gra. `None`: użytkownik zostawił go poza miksem.
/// Dźwięki Windows nie są programem, więc do kanału trafiają tylko ręcznie.
pub fn lane(exe: &str, game: &[String], chat: &[String], bypass: &[String]) -> Option<Lane> {
    let key = program_key(exe);
    let on = |apps: &[String]| apps.iter().any(|app| program_key(app) == key);
    if on(chat) {
        Some(Lane::Chat)
    } else if on(game) {
        Some(Lane::Game)
    } else {
        (!on(bypass) && !key.is_empty() && key != SYSTEM_SOUNDS).then_some(Lane::Game)
    }
}

impl Channels {
    pub fn lane(&self, exe: &str) -> Option<Lane> {
        lane(exe, &self.game_apps, &self.chat_apps, &self.bypass_apps)
    }

    /// Program jest zawsze na jednej liście, także gdy zostaje poza miksem.
    pub fn assign(&mut self, exe: &str, lane: Option<Lane>) {
        let key = program_key(exe);
        for apps in [
            &mut self.game_apps,
            &mut self.chat_apps,
            &mut self.bypass_apps,
        ] {
            apps.retain(|app| program_key(app) != key);
        }
        match lane {
            Some(Lane::Game) => &mut self.game_apps,
            Some(Lane::Chat) => &mut self.chat_apps,
            None => &mut self.bypass_apps,
        }
        .push(key);
    }
}

#[test]
fn a_program_joins_the_game_until_it_is_moved_or_left_out() {
    let mut channels = Channels {
        chat_apps: vec!["Discord.exe".into()],
        ..Default::default()
    };
    assert_eq!(channels.lane("discord"), Some(Lane::Chat));
    assert_eq!(channels.lane("cs2.exe"), Some(Lane::Game));
    assert_eq!(channels.lane("system"), None);
    assert_eq!(channels.lane(""), None);
    channels.assign("system", Some(Lane::Game));
    channels.assign("DISCORD.EXE", Some(Lane::Game));
    assert_eq!(channels.game_apps, ["system", "discord"]);
    assert!(channels.chat_apps.is_empty());
    channels.assign("Spotify.exe", None);
    assert_eq!(channels.lane("spotify"), None);
    channels.assign("Spotify.exe", Some(Lane::Chat));
    assert_eq!(channels.lane("spotify"), Some(Lane::Chat));
    assert!(channels.bypass_apps.is_empty());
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Use {
    Free,
    Game,
    Chat,
    Mic,
}

/// Every virtual cable can feed at most one route, in both the PC and phone
/// editor. Assigning a new role releases the previous one in the same patch.
pub fn assign_cable(channels: &mut Channels, mic: &mut Mic, entrance: &str, role: Use) {
    let places = [
        (&mut channels.game.device, Use::Game),
        (&mut channels.chat.device, Use::Chat),
        (&mut mic.output, Use::Mic),
    ];
    for (place, own) in places {
        if own == role {
            *place = Some(entrance.into());
        } else if place.as_deref() == Some(entrance) {
            *place = None;
        }
    }
}
