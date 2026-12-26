//! Czym różnią się obsługiwane urządzenia. Same modele są w `models.rs`.

use std::ops::RangeInclusive;

use crate::memory::Memory;
use crate::protocol::Protocol;
use ngine_core::lights::{Board, Spot};

/// Fragmenty ścieżki urządzenia HID, od najlepszego. Wielkie litery.
pub type Paths = &'static [&'static str];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Microphone,
    Headset,
    Mouse,
    Mousepad,
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polar {
    Cardioid,
    Omni,
    Stereo,
    Bidirectional,
}

/// Tłumienie otoczenia w słuchawkach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    Off,
    Cancel,
    Ambient,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charge {
    #[default]
    None,
    Charging,
    Full,
}

#[derive(Debug)]
pub struct Model {
    pub name: &'static str,
    pub kind: Kind,
    /// Interfejs, który przyjmuje polecenia i zgłasza stan.
    pub control: Paths,
    /// Ten sam interfejs w odbiorniku radiowym. Urządzenie po drugiej stronie
    /// może być wyłączone albo uśpione.
    pub dongle: Paths,
    pub protocol: Protocol,
    /// Wersje oprogramowania, których dotyczy ten opis. Wersja 1 oznacza tryb
    /// aktualizacji: takiego urządzenia nie ruszamy.
    pub firmware: RangeInclusive<u16>,
    /// Dostępne charakterystyki i ich numery w protokole tego modelu.
    pub polars: &'static [(u8, Polar)],
    pub high_pass: bool,
    /// Karty dźwiękowe urządzenia w Windows.
    pub audio: Paths,
    pub lights: Option<Lights>,
    /// Największa rozdzielczość, którą program ustawia do odłączenia myszy.
    /// Mysz z opisaną pamięcią trzyma własne poziomy.
    pub max_dpi: Option<u16>,
    /// Źródło potwierdza, że zmiany z `protocol` przetrwają odłączenie.
    pub keeps_settings: bool,
    /// Zapis do pamięci urządzenia, jeśli jest udokumentowany.
    pub memory: Option<&'static dyn Memory>,
}

/// Wartości, od których zaczyna się opis każdego modelu.
pub const BLANK: Model = Model {
    name: "",
    kind: Kind::Microphone,
    control: &[],
    dongle: &[],
    protocol: Protocol::None,
    firmware: 2..=u16::MAX,
    polars: &[],
    high_pass: false,
    audio: &[],
    lights: None,
    max_dpi: None,
    keeps_settings: false,
    memory: None,
};

#[derive(Debug)]
pub struct Lights {
    /// Osobny kontroler diod. Pusto, jeśli steruje nimi główny interfejs.
    pub paths: Paths,
    pub format: Format,
    /// Diody w kolejności raportu. `None` to miejsce bez znanej diody.
    pub leds: &'static [Option<Spot>],
    /// Rozmiar klawiatury, a w pozostałych urządzeniach nic.
    pub board: Option<Board>,
    /// Bez tego diody świecą tylko na czerwono.
    pub color: bool,
}

/// Zapis kolorów w raportach HID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Zapowiedź `04 F2`, potem tyle stron po 16 diod.
    Pages(u8),
    /// `44 02` i po 20 diod. Starsze myszy nie znają zapowiedzi `44 01`,
    /// w której jest liczba stron.
    Universal { announced: bool },
    /// To samo, ale zapowiedź ma zawsze cztery strony. Liczbę wysłanych
    /// stron podaje źródło.
    Origins2 { pages: u8 },
    /// Stacja Cloud Alpha 2: strony, a dopiero po nich `44 01`.
    Dock,
    /// Osobny raport na każdą składową, na końcu pasek: miejsca składowych
    /// diod, które na liście stoją po klawiszach.
    Planes { bar: &'static [[u8; 3]] },
    /// Alloy Origins Core: składowe na przemian po 16.
    Interleaved,
    /// `07 0A` i kolory kolejnych stref.
    Zones,
    /// Pulsefire Surge: 32 diody dookoła i logo.
    Ring,
    /// `D2`: jeden raport na strefę o podanym numerze.
    Radio { zones: &'static [u8] },
    /// `D8`: kółko i logo w jednym raporcie.
    WheelAndLogo,
}

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Model {
    /// Tych mikrofonów nie da się wyciszyć poleceniem, robi to Windows.
    pub fn muted_by_windows(&self) -> bool {
        !self.protocol.mutes()
    }

    /// Charakterystykę zmienia się tylko pokrętłem.
    pub fn polar_by_hand(&self) -> bool {
        matches!(self.protocol, Protocol::ReportsOnly { .. })
    }

    /// Uśpione urządzenie za odbiornikiem nie poda swojego stanu.
    pub fn answers_only_awake(&self) -> bool {
        !self.dongle.is_empty() && (self.has_microphone() || self.memory.is_some())
    }

    pub fn has_microphone(&self) -> bool {
        matches!(self.kind, Kind::Microphone | Kind::Headset)
    }

    pub fn polar(&self, raw: u8) -> Option<Polar> {
        self.polars.iter().find(|(r, _)| *r == raw).map(|(_, p)| *p)
    }

    pub fn raw(&self, polar: Polar) -> Option<u8> {
        self.polars
            .iter()
            .find(|(_, p)| *p == polar)
            .map(|(r, _)| *r)
    }
}

/// Porównuje identyfikator sprzętu w ścieżce HID lub punkcie końcowym USB.
/// Nie szukamy częściowej zgodności w numerze seryjnym ani w nazwie urządzenia.
pub fn matches(path: &str, fragments: &[&str]) -> bool {
    let id = path
        .split_once('#')
        .or_else(|| path.split_once('\\'))
        .map_or(path, |(_, id)| id);
    fragments.iter().any(|fragment| {
        let Some((head, tail)) = id.as_bytes().split_at_checked(fragment.len()) else {
            return false;
        };
        head.eq_ignore_ascii_case(fragment.as_bytes())
            && (fragment.ends_with('#') || matches!(tail, [] | [b'&' | b'#' | b'\\', ..]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MODELS;

    #[test]
    fn paths_match_regardless_of_case() {
        let path = r"\\?\HID#VID_03F0&PID_07B4&MI_02&Col04#9&abfd048&0&0003#{4d1e55b2}";
        assert!(matches(path, MODELS[0].control));
        assert!(matches(&path.to_lowercase(), MODELS[0].control));
        assert!(!matches(path, MODELS[1].control));
        assert!(!matches("", MODELS[0].control));
    }

    #[test]
    fn similar_identifiers_or_serial_numbers_do_not_match() {
        let paths = MODELS[0].control;
        for path in [
            r"\\?\HID#VID_03F0&PID_07B4&MI_02&Col040#0",
            r"\\?\HID#VID_1234&PID_1234#VID_03F0&PID_07B4&MI_02&Col04#0",
            r"\\?\HID#VID_03F0&PID_07B4&MI_02&Col03#0",
        ] {
            assert!(!matches(path, paths), "{path}");
        }
    }

    #[test]
    fn every_catalog_entry_matches_a_windows_interface_path() {
        for model in MODELS {
            for path in model
                .control
                .iter()
                .chain(model.dongle)
                .chain(model.lights.iter().flat_map(|l| l.paths))
            {
                let id = path.trim_end_matches('#');
                let path_in_windows = format!(r"\\?\HID#{id}#7&1234&0&0003#{{4d1e55b2}}");
                assert!(matches(&path_in_windows.to_lowercase(), &[path]), "{path}");
            }
        }
    }

    #[test]
    fn polar_numbers_round_trip_on_every_model() {
        for model in MODELS {
            for (raw, polar) in model.polars {
                assert_eq!(model.polar(*raw), Some(*polar));
                assert_eq!(model.raw(*polar), Some(*raw));
            }
            assert_eq!(model.polar(9), None);
        }
    }
}
