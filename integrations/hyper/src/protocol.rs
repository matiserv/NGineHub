//! Języki, którymi mówią urządzenia: polecenia zamienione na raporty HID
//! i raporty zamienione na zmiany stanu. Bez dotykania sprzętu.

mod headset;
mod microphone;
mod mouse;

use std::time::Duration;

use crate::audio::Level;
use crate::devices::{Charge, Model, Noise, Polar};

pub use microphone::{STATUS_REQUEST, status};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// Samo podświetlenie albo sam dźwięk w Windows.
    None,
    /// Mikrofony. Zapis `raport polecenie wartość`, odczyt z bitem 0x80.
    Codec {
        report: u8,
        mute: u8,
        /// Mikrofon nie zgłasza wyciszenia wiarygodnie, trzeba o nie pytać.
        polled: bool,
        /// Odsłuch własnego głosu.
        monitors: bool,
    },
    /// SoloCast z układem Conexant.
    Conexant,
    /// QuadCast S tylko zgłasza stan. Położenie wyciszenia i charakterystyki
    /// w raporcie stanu zależy od wersji sprzętu.
    ReportsOnly {
        mute_at: usize,
        polar_at: usize,
        /// Przed stanem przychodzi osobne potwierdzenie.
        acknowledged: bool,
    },
    /// Cloud II Wireless.
    CloudII,
    FlightS,
    /// `06 FF BB`. Nie wszystkie dają się wyciszyć poleceniem.
    Dts {
        mutes: bool,
    },
    /// Cloud Alpha Wireless, `21 BB`.
    Alpha,
    /// Cloud II Core i Cloud III Wireless, `66`.
    CloudCore {
        /// Tylko Cloud II Core ma opisaną bramkę szumów.
        gate: bool,
    },
    /// Cloud III S, `0C 02 03`.
    CloudS,
    /// Cloud Mix 2: jak Cloud III S, ale z tłumieniem otoczenia.
    Mix2,
    /// Nadajnik w laptopie, `0C 02 02`.
    Laptop,
    /// Cloud III na kablu.
    CloudIII {
        /// Dla wersji z 2026 roku źródło zna tylko przełącznik odsłuchu.
        answers: bool,
    },
    /// Cloud Flight, mówi tylko o baterii.
    Flight,
    /// Cloud Stinger Core i Cloud Core: jedno pytanie, odpowiedzią jest napięcie.
    Voltage(Cell),
    Buds,
    Buds2,
    /// Stacja Cloud Alpha 2.
    Dock,
    /// Wspólny język nowszych myszy, klawiatur i słuchawek.
    Universal,
    /// Pulsefire Dart i pokrewne.
    Radio,
}

/// Z której krzywej liczy się procent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Stinger,
    Flight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// Pyta odbiornik, czy urządzenie po drugiej stronie działa.
    Reach,
    /// Pyta o wszystko, na przykład zaraz po podłączeniu.
    Refresh,
    /// Pyta o to, co zmienia się samo.
    Poll,
    Mute(bool),
    Polar(Polar),
    HighPass(bool),
    Sidetone(bool),
    VoicePrompts(bool),
    Gate(bool),
    /// Minuty, zero wyłącza.
    AutoOff(u16),
    Noise(Noise),
    Motion(Motion),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub dpi: u16,
    /// Ile razy na sekundę mysz zgłasza ruch.
    pub rate: u16,
}

impl Motion {
    /// Ograniczenia konkretnego sensora obowiązują też po wczytaniu pliku INI.
    pub fn valid_for(self, model: &Model) -> bool {
        let Some(max) = model.max_dpi else {
            return false;
        };
        (200..=max).contains(&self.dpi)
            && self.dpi.is_multiple_of(50)
            && crate::config::RATES.contains(&self.rate)
    }
}

/// Zmiana zgłoszona przez urządzenie albo Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Czy urządzenie po drugiej stronie odbiornika działa.
    Awake(bool),
    Muted(bool),
    Polar(Polar),
    HighPass(bool),
    Battery(u8),
    Charge(Charge),
    Sidetone(bool),
    VoicePrompts(bool),
    Gate(bool),
    AutoOff(u16),
    Noise(Noise),
    Gain(Option<Level>),
    Volume(Option<Level>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packet {
    Output(Vec<u8>),
    Feature(Vec<u8>),
    /// Raport funkcji, po którym odpowiedź czeka pod tym samym numerem.
    Ask(Vec<u8>),
}

impl Packet {
    #[cfg(test)]
    pub fn bytes(&self) -> &[u8] {
        let (Self::Output(bytes) | Self::Feature(bytes) | Self::Ask(bytes)) = self;
        bytes
    }
}

/// Wyłączanie po bezczynności, które oferuje każdy model.
pub const AUTO_OFF: [u16; 4] = [0, 10, 20, 30];

impl Protocol {
    pub fn mutes(self) -> bool {
        use Protocol::*;
        matches!(
            self,
            Codec { .. }
                | Conexant
                | Dts { mutes: true }
                | Alpha
                | CloudCore { .. }
                | CloudS
                | Mix2
                | Laptop
                | Buds2
        )
    }

    pub fn sidetone(self) -> bool {
        use Protocol::*;
        matches!(
            self,
            Codec { monitors: true, .. }
                | CloudII
                | FlightS
                | Dts { .. }
                | Alpha
                | CloudCore { .. }
                | CloudS
                | Mix2
                | Laptop
                | CloudIII { .. }
        )
    }

    /// Czy da się ustawić wyłączanie po bezczynności.
    pub fn auto_off(self, model: &Model) -> bool {
        use Protocol::*;
        match self {
            CloudII | Dts { .. } | Alpha | CloudCore { .. } | CloudS | Laptop => true,
            Universal => model.has_microphone(),
            _ => false,
        }
    }

    pub fn voice_prompts(self) -> bool {
        matches!(self, Protocol::Alpha | Protocol::CloudS)
    }

    pub fn gate(self) -> bool {
        self == Protocol::CloudCore { gate: true }
    }

    pub fn noise(self) -> bool {
        matches!(self, Protocol::Mix2 | Protocol::Buds2)
    }

    /// Czy urządzenie przysyła raporty. Cloud III i Buds odpowiadają tylko
    /// na pytania i odczyt skończyłby się na nich błędem.
    pub fn speaks(self) -> bool {
        !matches!(
            self,
            Protocol::None | Protocol::CloudIII { .. } | Protocol::Buds | Protocol::Voltage(_)
        )
    }

    /// Jak często pytać o to, czego urządzenie samo nie zgłasza.
    pub fn poll(self, model: &Model) -> Option<Duration> {
        use Protocol::*;
        match self {
            Codec { polled: true, .. } | Conexant => Some(Duration::from_millis(250)),
            Codec { .. } | ReportsOnly { .. } | None | CloudIII { .. } => Option::None,
            // Na samym kablu nie ma baterii.
            Universal | Radio if model.dongle.is_empty() => Option::None,
            _ => Some(Duration::from_secs(60)),
        }
    }

    /// Co ile i ile razy czytać odpowiedź na `Packet::Ask`. Odbiornik Cloud
    /// Stinger Core trzyma ją tylko przez chwilę.
    pub fn listen(self) -> (Duration, usize) {
        match self {
            Protocol::Voltage(_) => (Duration::from_millis(20), 10),
            _ => (Duration::from_millis(50), 1),
        }
    }

    /// Odstęp między raportami. Odbiorniki radiowe gubią zbyt częste pytania.
    pub fn pause(self) -> Duration {
        use Protocol::*;
        match self {
            Codec { .. } | Conexant | ReportsOnly { .. } => Duration::ZERO,
            _ => Duration::from_millis(40),
        }
    }
}

/// Raporty realizujące polecenie. Biblioteka HID dopełnia je zerami do
/// długości, której wymaga urządzenie.
pub fn packets(model: &Model, command: Command) -> Vec<Packet> {
    use Protocol::*;
    match command {
        Command::Motion(motion) if !motion.valid_for(model) => return vec![],
        Command::AutoOff(minutes) if !AUTO_OFF.contains(&minutes) => return vec![],
        _ => {}
    }
    match model.protocol {
        None => vec![],
        Codec { .. } | Conexant | ReportsOnly { .. } => microphone::packets(model, command),
        Universal | Radio => mouse::packets(model, command),
        _ => headset::packets(model.protocol, command),
    }
}

/// Zmiany wynikające z raportu, który przysłało urządzenie.
pub fn parse(model: &Model, report: &[u8]) -> Vec<Change> {
    use Protocol::*;
    // Zero oznacza m.in. wyłączenie wyciszenia. Nie dopisujemy go w miejsce
    // bajtu, którego urządzenie nie przysłało.
    if report.len() < 3 {
        return vec![];
    }
    match model.protocol {
        None => vec![],
        Codec { .. } | Conexant | ReportsOnly { .. } => {
            microphone::parse(model, report).into_iter().collect()
        }
        Universal | Radio => mouse::parse(model, report),
        _ => headset::parse(model.protocol, report),
    }
}

/// Zmiany wynikające z odpowiedzi na `Packet::Ask`.
pub fn answer(model: &Model, asked: &[u8], reply: &[u8]) -> Vec<Change> {
    headset::answer(model.protocol, asked, reply)
}

fn charge(raw: u8) -> Vec<Change> {
    match raw {
        0 => vec![Change::Charge(Charge::None)],
        1 => vec![Change::Charge(Charge::Charging)],
        2 => vec![Change::Charge(Charge::Full)],
        _ => vec![],
    }
}

/// Odrzuca wartości, których nie da się pokazać jako procent.
fn battery(raw: u8) -> Vec<Change> {
    match raw {
        0..=100 => vec![Change::Battery(raw)],
        _ => vec![],
    }
}

#[cfg(test)]
pub(crate) fn named(name: &str) -> &'static Model {
    let found = crate::models::MODELS.iter().find(|m| m.name == name);
    found.unwrap_or_else(|| panic!("brak modelu {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MODELS;

    fn every_command() -> Vec<Command> {
        let mut all = vec![Command::Reach, Command::Refresh, Command::Poll];
        for on in [false, true] {
            all.extend([
                Command::Mute(on),
                Command::HighPass(on),
                Command::Sidetone(on),
                Command::VoicePrompts(on),
                Command::Gate(on),
            ]);
        }
        all.extend(AUTO_OFF.map(Command::AutoOff));
        all.extend(
            [
                Polar::Bidirectional,
                Polar::Cardioid,
                Polar::Omni,
                Polar::Stereo,
            ]
            .map(Command::Polar),
        );
        all.extend([Noise::Off, Noise::Cancel, Noise::Ambient].map(Command::Noise));
        all.push(Command::Motion(Motion {
            dpi: 800,
            rate: 1000,
        }));
        all
    }

    /// Program nie może wysłać niczego, co kasuje ustawienia albo wprowadza
    /// urządzenie w tryb aktualizacji.
    #[test]
    fn only_the_reports_we_know_are_ever_sent() {
        for model in MODELS {
            for command in every_command() {
                for packet in packets(model, command) {
                    let b = packet.bytes();
                    let known = match model.protocol {
                        Protocol::Codec { report, .. } => b[0] == report,
                        Protocol::Conexant => b[0] == 0x30,
                        Protocol::CloudII | Protocol::FlightS => {
                            b[..5] == [6, 0, 2, 0, 0x9A] && b[14] == 0xBB
                        }
                        Protocol::Dts { .. } => b[..3] == [6, 0xFF, 0xBB],
                        Protocol::Alpha => b[..2] == [0x21, 0xBB],
                        Protocol::CloudCore { .. } => b[0] == 0x66,
                        Protocol::CloudS | Protocol::Mix2 => b[..3] == [0x0C, 2, 3],
                        // `0C 01 01 01 08` kasuje parowanie.
                        Protocol::Laptop => b[..3] == [0x0C, 2, 2] || b[..] == [0x0C, 1, 1, 2, 1],
                        Protocol::CloudIII { answers } => b[0] == 0x20 && (answers || b[1] == 0x86),
                        // `10 02` uruchamia tryb aktualizacji stacji.
                        Protocol::Dock => matches!(b[..], [0x50 | 0x60, 0x02]),
                        Protocol::Flight => b[..] == [0x21, 0xFF, 5],
                        Protocol::Voltage(_) => {
                            b[..] == [0xFF, 7, 0, 0xFD, 4, 12, 0xF1, 2, 1, 4, 0xF0, 12]
                        }
                        Protocol::Buds | Protocol::Buds2 => b[..2] == [0x0C, 0x1E],
                        Protocol::Universal => {
                            matches!(b[0], 0x50 | 0x52 | 0x54 | 0x32)
                        }
                        // Zapis do pamięci (`DE`) należy wyłącznie do `memory`.
                        Protocol::Radio => b[0] == 0 && matches!(b[1], 0x46 | 0x51 | 0xD3),
                        Protocol::None | Protocol::ReportsOnly { .. } => false,
                    };
                    assert!(known, "{} {command:?} {b:02X?}", model.name);
                }
            }
        }
    }

    #[test]
    fn features_and_packets_agree() {
        for model in MODELS {
            let sends = |command| !packets(model, command).is_empty();
            let protocol = model.protocol;
            assert_eq!(sends(Command::Mute(true)), protocol.mutes());
            assert_eq!(sends(Command::Sidetone(true)), protocol.sidetone());
            assert_eq!(sends(Command::VoicePrompts(true)), protocol.voice_prompts());
            assert_eq!(sends(Command::Gate(true)), protocol.gate());
            assert_eq!(sends(Command::AutoOff(10)), protocol.auto_off(model));
            assert_eq!(sends(Command::Noise(Noise::Cancel)), protocol.noise());
            let motion = Command::Motion(Motion {
                dpi: 800,
                rate: 1000,
            });
            assert_eq!(sends(motion), model.max_dpi.is_some(), "{}", model.name);
            assert_eq!(sends(Command::Poll), protocol.poll(model).is_some());
        }
    }

    #[test]
    fn out_of_range_settings_never_reach_hardware() {
        for model in MODELS {
            assert!(packets(model, Command::AutoOff(u16::MAX)).is_empty());
            let send = |dpi, rate| packets(model, Command::Motion(Motion { dpi, rate }));
            for dpi in [0, 199, 205, u16::MAX] {
                assert!(send(dpi, 1000).is_empty());
            }
            assert!(send(800, 900).is_empty());
            if let Some(max) = model.max_dpi {
                assert!(!send(max, 1000).is_empty());
                assert!(send(max + 100, 1000).is_empty());
            }
        }
    }

    #[test]
    fn incomplete_reports_do_not_change_mute_battery_or_power_state() {
        for (name, report) in [
            ("Cloud II Wireless", &[11, 0, 0xBB, 8, 1][..]),
            ("Cloud II Wireless DTS", &[6, 0xFF, 0xBB, 2, 0, 0, 0, 55]),
            ("Cloud Alpha Wireless", &[0x21, 0xBB, 0x0A, 1]),
            ("Cloud III Wireless", &[0x66, 0x89, 15, 5, 33]),
            ("Cloud III S Wireless", &[12, 2, 3, 1, 0, 4, 1]),
            ("Cloud III S Wireless", &[13, 2, 3, 0, 3, 1]),
            ("Cloud III S Wireless", &[12, 2, 3, 1, 0, 0x4B, 7, 8]),
            ("Słuchawki HyperX", &[13, 2, 2, 3, 13, 15, 0, 43]),
            ("Cloud Flight Wireless", &[0x21, 0xFF, 5, 0x0E, 0xCF]),
            ("Cloud Mix Buds 2", &[13, 0x3E, 1, 77, 78]),
            ("Pulsefire Dart", &[0x51, 0, 0, 0, 52, 1]),
            ("Pulsefire Fuse Wireless", &[0x51, 2, 55, 1]),
            ("Cloud Flight 2", &[0x55, 2, 0xB0, 4, 0]),
        ] {
            assert!(!parse(named(name), report).is_empty(), "{name}");
            for len in 0..report.len() {
                assert!(
                    parse(named(name), &report[..len]).is_empty(),
                    "{name} {len}"
                );
            }
        }
    }

    #[test]
    fn garbage_never_panics() {
        for model in MODELS {
            for len in 0..=64 {
                for byte in [0x00, 0x01, 0x06, 0x0C, 0x21, 0x66, 0xBB, 0xFF] {
                    parse(model, &vec![byte; len]);
                    answer(model, &[0x0C, 0x1E, byte], &vec![byte; len]);
                }
            }
        }
    }
}
