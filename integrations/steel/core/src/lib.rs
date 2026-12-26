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
pub mod settings;
pub mod switches;

use serde::{Deserialize, Serialize};

use config::Config;
use family::HeadsetState;
use nova::NovaState;
use oled::Live;
use settings::{Reading, Request};

/// Programy nie mają konsoli, więc przyczyna awarii trafia do pliku obok nich.
pub fn log_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(exe) = std::env::current_exe() {
            let when = std::time::SystemTime::UNIX_EPOCH
                .elapsed()
                .map_or(0, |t| t.as_secs());
            let trace = std::backtrace::Backtrace::force_capture();
            let text = format!("[{when}] {info}\n{trace}\n\n");
            let _ = std::fs::write(exe.with_extension("awaria.txt"), text);
        }
        usual(info);
    }));
}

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

/// Który ekran OLED.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Panel {
    #[default]
    Station,
    Keyboard,
}

/// Panel → silnik.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Config(Box<Config>),
    /// AudioNgine requests the physical ChatMix dial only while it is selected.
    MonitorDial,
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
}

pub const AUDIO_STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("AudioNgine", "audiongine-engine.exe", " --startup");

pub const STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("SteelNgine", "steelngine-engine.exe", "");
