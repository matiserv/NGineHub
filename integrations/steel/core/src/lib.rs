//! Wspólna część silnika i panelu: ustawienia, stan i rozmowa między nimi.

pub mod boards;
pub mod cable;
pub mod catalog;
pub mod config;
pub mod controls;
pub use ngine_core::effects;
pub mod eq;
pub mod family;
pub mod gadgets;
pub mod headsets;
pub mod icon;
pub mod ipc;
pub mod keeper;
pub mod keyboards;
pub use ngine_core::keys;
pub mod lamps;
pub mod mice;
pub use ngine_core::moment;
pub use ngine_core::noise;
pub mod nova;
pub use ngine_core::oled;
mod onboard_eq;
pub mod packet;
pub mod screens;
pub mod settings;
pub mod switches;

use serde::{Deserialize, Serialize};

use config::Config;
use family::HeadsetState;
use nova::NovaState;
use oled::Live;
use settings::{Reading, Request};

/// To, co silnik widzi: urządzenia, pokrętło, błędy.
/// Stały identyfikator egzemplarza wybiera profil. Numer sesji jest ważny
/// tylko do odłączenia myszy i zabezpiecza kolejkę oczekujących poleceń.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectedMouse {
    pub instance: String,
    pub pid: u16,
    pub session: u64,
    pub battery: Option<(u8, bool)>,
}

/// Czas próbki dotyczy odpowiedzi sprzętu. Odczyt stanu z IPC go nie odnawia.
pub fn battery_fresh(sample: Option<std::time::SystemTime>) -> bool {
    sample
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age <= std::time::Duration::from_secs(75))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub nova: Option<NovaState>,
    /// Słuchawki spoza rodziny Nova Pro.
    pub headset: Option<HeadsetState>,
    /// Numery USB podłączonych modeli.
    pub mouse: Option<u16>,
    #[serde(default)]
    pub mice: Vec<ConnectedMouse>,
    #[serde(default)]
    pub mouse_samples: std::collections::BTreeMap<u64, std::time::SystemTime>,
    pub keyboard: Option<u16>,
    pub lamp: Option<u16>,
    /// Egzemplarze USB, od których zależą zapisane światła.
    #[serde(default)]
    pub keyboard_id: Option<String>,
    #[serde(default)]
    pub lamp_id: Option<String>,
    /// Oświetlenie słuchawek ma osobny kanał od podkładki QcK.
    #[serde(default)]
    pub headset_lamp: Option<u16>,
    /// Bateria myszy i to, czy się ładuje.
    pub mouse_battery: Option<(u8, bool)>,
    /// Urządzenia SteelSeries, których nie umiemy obsłużyć.
    pub unknown: Vec<(u16, String)>,
    /// Położenie ChatMix z pokrętła lub suwaka, Gra i Czat po 0–100.
    pub chatmix: (u8, u8),
    pub channels: Health,
    pub mic: Health,
    /// Silnik głosu, który faktycznie pracuje.
    pub denoiser: String,
    pub denoiser_error: Option<String>,
    pub game: Option<String>,
    /// Ostatnio używane programy, najnowszy pierwszy.
    pub recent: Vec<String>,
    /// Programy, które grają teraz prosto w słuchawki.
    pub programs: Vec<String>,
    #[serde(default)]
    pub volume_review: ngine_core::audio_tools::VolumeReview,
    pub gamesense_games: Vec<String>,
    pub gamesense_error: Option<String>,
    pub gg_running: bool,
    /// Korektory Gry i Czatu wewnątrz Windows.
    pub effect: EffectState,
    /// Czysty głos prosto w mikrofonie.
    pub voice: EffectState,
    pub sample: Sample,
    /// Makra i skróty, których klawisz zajął już inny program.
    pub macro_errors: Vec<String>,
}

pub use ngine_core::audio_tools::{Device, Health, Meters, Sample, SampleKind};

pub use ngine_core::equalizer::EffectState;

pub use ngine_core::oled::Panel;

/// Panel → silnik.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Config(Box<Config>),
    /// Change a single lighting setting only if the previous value still matches.
    LightsSleep {
        before: u16,
        minutes: u16,
    },
    /// AudioNGine requests the physical ChatMix dial only while it is selected.
    MonitorDial,
    /// Volatile and valid only for the lifetime of this IPC connection.
    DpiShift {
        instance: String,
        dpi: u16,
    },
    SelectMouse(String),
    /// Odczyt albo zapis ustawień jednego egzemplarza.
    Device(Request),
    ImportSonar,
    RecordSample,
    PlaySample(SampleKind),
    /// Podgląd poziomu wejścia tylko na stronie mikrofonu.
    MicPreview(bool),
    /// Panel pokazuje podgląd, więc potrzebuje widma, muzyki i statystyk.
    Viewing(bool),
    /// Przytrzymuje stronę ekranu na czas edycji: ekran i numer strony.
    ShowPage(Option<(Panel, usize)>),
    /// Szuka urządzeń od nowa, na przykład po powrocie słuchawek.
    Refresh,
    Quit,
    SetBalance(i16),
    ReviewVolume(ngine_core::audio_tools::VolumeChoice),
}

/// Silnik → panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Update {
    /// Wysyłane przy połączeniu i gdy ustawienia zmieni sam silnik.
    Config(Box<Config>),
    /// Enkoder zmienił wyłącznie suwak. Pozostaw pozostałe edycje panelu.
    Balance(i16),
    State(Box<State>),
    Meters(Meters),
    Live(Box<Live>),
    /// Odpowiedź tylko dla tego, kto pytał.
    Device(Result<Reading, ngine_core::device::Error>),
    LightsSleep(Result<(), ngine_core::device::Error>),
}

pub const AUDIO_STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("AudioNGine", "audiongine-engine.exe", " --startup");

pub const STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("SteelNGine", "steelngine-engine.exe", "");
