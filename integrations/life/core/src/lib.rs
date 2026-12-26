//! Wspólna część silnika, okna i narzędzia testowego: protokół urządzeń,
//! ustawienia i rozmowa między programami. Sama nie dotyka sprzętu.

pub mod catalog;
pub mod command;
pub mod config;
pub mod controls;
pub mod gadget;
pub mod hidpp;
pub mod icon;
pub mod ipc;
pub mod keys;
pub mod lamps;
pub mod lights;
pub mod onboard;
pub mod report;
pub mod shared;

use serde::{Deserialize, Serialize};

use config::Config;
use gadget::{Gadget, GadgetSettings, Light};
use onboard::Stored;
use report::Report;

pub const VENDOR: u16 = 0x046d;

/// Kierownica, która zna siedmiobajtowe komendy z `command`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub name: &'static str,
    /// Numer produktu w trybie natywnym.
    pub native: u16,
    /// Numer w trybie PS4 i komenda, która z niego wychodzi, razem z numerem
    /// raportu.
    pub ps4: Option<(u16, [u8; 5])>,
    pub leds: bool,
    /// Czy znamy układ jej raportu. Bez niego działa zakres, sprężyna i diody,
    /// a nie działają podgląd i przypisania przycisków.
    pub report: bool,
    /// Numer w sterowniku osi Logitech, gdy umie on liczyć krzywe tego modelu.
    pub axes: Option<u32>,
}

const fn model(name: &'static str, native: u16, leds: bool) -> Model {
    Model {
        name,
        native,
        ps4: None,
        leds,
        report: false,
        axes: None,
    }
}

/// Na sprzęcie sprawdzona jest tylko G29.
pub const WHEELS: [Model; 5] = [
    Model {
        ps4: Some((0xc260, [0x30, 0xf8, 0x09, 0x05, 0x01])),
        report: true,
        axes: Some(0x3f),
        ..model("Logitech G29", 0xc24f, true)
    },
    Model {
        ps4: Some((0xc267, [0x30, 0xf8, 0x09, 0x07, 0x01])),
        axes: Some(0x41),
        ..model("Logitech G923", 0xc266, true)
    },
    model("Logitech G27", 0xc29b, true),
    model("Logitech Driving Force GT", 0xc29a, false),
    model("Logitech G25", 0xc299, false),
];

impl Model {
    pub fn of(product: u16) -> Option<(&'static Self, Mode)> {
        WHEELS.iter().find_map(|wheel| match wheel.ps4 {
            _ if wheel.native == product => Some((wheel, Mode::Native)),
            Some((ps4, _)) if ps4 == product => Some((wheel, Mode::Ps4)),
            _ => None,
        })
    }
}

/// Tryb, w jakim kierownica zgłasza się komputerowi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Pełna obsługa na PC: siła zwrotna, zakres i diody.
    Native,
    /// Tak kierownica zgłasza się po podłączeniu.
    Ps4,
}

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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Connection {
    #[default]
    Absent,
    /// Kierownica przechodzi z trybu PS4 na natywny.
    Switching,
    /// Nazwa podłączonej kierownicy i czy znamy jej raport.
    Ready {
        name: String,
        live: bool,
    },
    Failed(String),
}

/// To, co silnik widzi. Wysyłane, gdy coś się zmieni.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub wheel: Connection,
    /// Czy gry mają bibliotekę siły zwrotnej Logitech.
    pub force_library: bool,
    pub hub_running: bool,
    pub autostart: bool,
    /// Czy G HUB startuje z Windows. `None`, gdy nie ma go w autostarcie.
    pub hub_autostart: Option<bool>,
    /// Zainstalowane symulatory ciężarówek.
    pub trucks: Vec<Truck>,
    /// Numer działającej gry na liście `Config::games`.
    pub game: Option<usize>,
    /// Programy, które były ostatnio na wierzchu, do dodania jako gry.
    pub recent: Vec<String>,
    /// Gra, z której idą teraz obroty.
    pub telemetry: Option<String>,
    /// Pozostałe urządzenia Logitech G.
    pub gadgets: Vec<Gadget>,
    /// Co poszło nie tak przy ostatnim poleceniu.
    pub error: Option<String>,
    /// To samo dla poleceń kierownicy i gier. Tych nie widać przy myszy.
    #[serde(default)]
    pub wheel_error: Option<String>,
}

/// Gra, która potrzebuje dodatku, żeby podać obroty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Truck {
    pub name: String,
    pub plugin: bool,
}

/// Kierownica na żywo, tylko gdy okno tego potrzebuje.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub report: Option<Report>,
    pub shift: bool,
    pub leds: u8,
    /// Krzywa kierownicy czeka, aż ktoś skręci nią trochę w obie strony.
    pub turn_wheel: bool,
    pub engine: Option<Engine>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Engine {
    pub rpm: f32,
    pub limit: f32,
}

/// Próba siły na życzenie użytkownika.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForceTest {
    Left,
    Right,
    Spring,
    Damper,
    Vibration,
}

/// Okno → silnik.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Jawne otwarcie panelu lub zwykły start silnika. Samo sprawdzenie
    /// dostępności IPC nie włącza obsługi kierownicy.
    Activate,
    /// Ostatnia znana lista urządzeń. Bez otwierania interfejsów USB.
    Probe,
    Config(Box<Config>),
    /// Zmiana tylko jednego urządzenia z aktualnej sesji.
    Gadget(String, u64, Box<GadgetSettings>),
    Autostart(bool),
    HubAutostart(bool),
    /// Dodaje dodatek do symulatorów ciężarówek albo go usuwa.
    TruckPlugin(bool),
    /// Okno pokazuje podgląd na żywo.
    Viewing(bool),
    /// Próba siły i jej moc w procentach.
    Force(ForceTest, u8),
    StopForce,
    TestLeds,
    /// Zmiana w pamięci urządzenia o tym numerze.
    Onboard(String, u64, OnboardOrder),
    /// Świeży odczyt egzemplarza o tym identyfikatorze USB. Liczba wraca
    /// w odpowiedzi, żeby spóźniona nie udawała potwierdzenia zapisu.
    Read(u64, String),
    Quit,
}

/// Jedno urządzenie razem z ustawieniami, które silnik mu narzuca.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub gadget: Gadget,
    pub settings: GadgetSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OnboardOrder {
    /// Zapisuje profil o tym numerze na stałe.
    Save(u8, Box<Stored>),
    /// Przełącza urządzenie na zapisany profil.
    Use(u8),
    /// Przywraca pamięć sprzed pierwszego zapisu.
    Restore,
    /// Zapisuje na stałe efekt świateł w urządzeniu bez profili.
    Light(Light),
}

/// Silnik → okno.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Update {
    /// Wysyłane przy połączeniu i gdy ustawienia zmieni sam silnik.
    Config(Box<Config>),
    State(Box<State>),
    Live(Live),
    /// Odpowiedź na `Command::Read`, tylko dla tego, kto pytał. `None`, gdy
    /// urządzenia nie ma albo śpi.
    Reading(u64, Option<Box<Reading>>),
}

impl Connection {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    /// Czy widać położenie i przyciski.
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Ready { live: true, .. })
    }
}

pub const STARTUP: ngine_core::startup::Startup =
    ngine_core::startup::Startup::new("LifeNgine", "lifengine-engine.exe", "");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_maps_to_exactly_one_wheel_and_xbox_stays_on_hidpp() {
        let mut products = std::collections::BTreeSet::new();
        for model in WHEELS {
            assert!(products.insert(model.native));
            assert_eq!(Model::of(model.native), Some((&model, Mode::Native)));
            if let Some((pid, _)) = model.ps4 {
                assert!(products.insert(pid));
                assert_eq!(Model::of(pid), Some((&model, Mode::Ps4)));
            }
        }
        for pid in [0xc262, 0xc26e] {
            assert!(Model::of(pid).is_none());
        }
    }

    #[test]
    fn wheels_are_known_in_both_modes() {
        let known = |product| Model::of(product).map(|(model, mode)| (model.name, mode));
        assert_eq!(known(0xc24f), Some(("Logitech G29", Mode::Native)));
        assert_eq!(known(0xc260), Some(("Logitech G29", Mode::Ps4)));
        assert_eq!(known(0xc29b), Some(("Logitech G27", Mode::Native)));
        assert_eq!(known(0xc08b), None);
    }
}
