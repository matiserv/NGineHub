//! Bragi: nowsze myszy, klawiatury, podkładki, słuchawki i odbiorniki.
//! Pytanie to cel, polecenie i argumenty, a odpowiedź to źródło, powtórzone
//! polecenie, stan i dane. Nazwy właściwości odpowiedź nie podaje, dlatego
//! czekamy na każdą z osobna.
//!
//! Lista `Command` jest pełna: polecenia, które tworzą albo kasują pliki
//! w pamięci, parują urządzenia i resetują odbiornik, nie mają tu zapisu.

pub mod headset;
pub mod lights;
pub mod peripheral;
#[cfg(test)]
pub mod tests;

use std::time::Duration;

use ngine_core::device::{Error, Input, Unit};

use super::port::{Port, Usage};

/// Druga kolekcja tej strony, z funkcją 2, tylko zgłasza zdarzenia.
pub const PLACE: Usage = (0xff42, Some(1));

/// Samo urządzenie albo odbiornik. Sparowane urządzenia mają numery od 1 do 7.
pub const SELF: u8 = 0x08;
const REPLY: Duration = Duration::from_millis(500);

/// Właściwości, które wolno zapisać.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Property {
    PollingRate = 0x01,
    /// Od 0 do 1000. Urządzenie zapisuje ją w pamięci.
    Brightness = 0x02,
    Mode = 0x03,
    AngleSnapping = 0x07,
    SleepEnabled = 0x0d,
    /// Milisekundy.
    SleepTime = 0x0e,
    /// Bieżąca czułość obu osi naraz.
    Dpi = 0x20,
    DpiX = 0x21,
    DpiY = 0x22,
    /// Od 0 do 3, w klawiaturach bez dokładnej jasności.
    BrightnessLevel = 0x44,
    WindowsLock = 0x45,
    /// 1 wyłącza odsłuch mikrofonu.
    SidetoneOff = 0x46,
    SidetoneLevel = 0x47,
    NoiseCancelling = 0xd1,
}

/// Właściwości tylko do odczytu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Fact {
    /// Dziesiąte części procenta.
    Battery = 0x0f,
    ProductId = 0x12,
    /// Bity od 1 do 7: urządzenia połączone z odbiornikiem.
    Children = 0x36,
}

/// Zasób z kolorami diod.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Canvas {
    /// Najpierw cała czerwień, potem zieleń i błękit.
    Planes = 0x01,
    /// Kolejne trójki RGB.
    Triplets = 0x22,
}

#[derive(Clone, Copy, Debug)]
pub enum Command<'a> {
    Get(Property),
    Ask(Fact),
    Set(Property, u32),
    Open(Canvas),
    Close,
    /// Początek zapisu do otwartego zasobu i długość całości.
    Write(u32, &'a [u8]),
    Continue(&'a [u8]),
    Ping,
}

/// Nagłówki zapisu razem z bajtem celu.
const WRITE_HEAD: usize = 7;
const CONTINUE_HEAD: usize = 3;

impl Command<'_> {
    fn bytes(self) -> Vec<u8> {
        /// Zawsze używamy tego samego uchwytu zasobu.
        const HANDLE: u8 = 0;
        match self {
            Self::Get(property) => vec![0x02, property as u8, 0],
            Self::Ask(fact) => vec![0x02, fact as u8, 0],
            Self::Set(property, value) => {
                [&[0x01, property as u8, 0], &value.to_le_bytes()[..]].concat()
            }
            Self::Open(canvas) => vec![0x0d, HANDLE, canvas as u8, 0],
            Self::Close => vec![0x05, 0x01, HANDLE],
            Self::Write(length, data) => {
                [&[0x06, HANDLE], &length.to_le_bytes()[..], data].concat()
            }
            Self::Continue(data) => [&[0x07, HANDLE], data].concat(),
            Self::Ping => vec![0x12],
        }
    }
}

const DONE: u8 = 0x00;
const HANDLE_BUSY: u8 = 0x03;
/// Urządzenie słucha tej właściwości dopiero w trybie programu.
const NEEDS_SOFTWARE_MODE: u8 = 0x09;
/// Mimo tych stanów nowa wartość działa.
const DONE_ANYWAY: [u8; 2] = [0x0d, 0x37];

const HARDWARE: u32 = 1;
const SOFTWARE: u32 = 2;

/// Częstotliwości wyższe niż 1000 Hz potwierdza tylko jedno źródło, więc
/// można je odczytać, ale nie wybrać.
pub const RATES: [(u32, u8); 7] = [
    (125, 1),
    (250, 2),
    (500, 3),
    (1000, 4),
    (2000, 5),
    (4000, 6),
    (8000, 7),
];

/// Numery raportów. Słuchawki je mają, pozostałe urządzenia nie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Plain,
    Headset,
}

struct Reply {
    status: u8,
    data: Vec<u8>,
}

/// Bieżąca czułość. Starsze modele mają jedną wartość dla obu osi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sensitivity {
    pub x: u32,
    /// `None`, gdy osie nie są rozdzielone.
    pub y: Option<u32>,
}

/// Urządzenia, które to zadanie przełączyło w tryb programu.
#[must_use]
struct Entered(Vec<u8>);

/// Rozmowa z jednym celem za otwartym portem.
pub struct Link<'a> {
    pub port: &'a mut dyn Port,
    pub wire: Wire,
    pub target: u8,
}

impl Link<'_> {
    pub fn aimed(&mut self, target: u8) -> Link<'_> {
        Link {
            port: &mut *self.port,
            wire: self.wire,
            target,
        }
    }

    fn exchange(&mut self, command: Command) -> Result<Reply, Error> {
        const UNRELATED: usize = 64;
        // Spóźniona odpowiedź na poprzednie pytanie wyglądałaby jak nasza.
        for _ in 0..UNRELATED {
            if self.port.receive(Duration::ZERO)?.is_none() {
                break;
            }
        }
        let bytes = command.bytes();
        let number = match self.wire {
            Wire::Plain => 0x00,
            Wire::Headset => 0x02,
        };
        let request = [&[self.target], &bytes[..]].concat();
        self.port.send(number, &request)?;
        for _ in 0..UNRELATED {
            let Some(report) = self.port.receive(REPLY)? else {
                break;
            };
            if let Some(reply) = self.reply_to(bytes[0], &report) {
                return Ok(reply);
            }
        }
        // Odbiornik odpowiada zawsze, a mysz za nim może spać.
        Err(if self.target == SELF {
            Error::Unavailable
        } else {
            Error::Asleep
        })
    }

    /// Między odpowiedziami słuchawki wysyłają zdarzenia pod innym numerem.
    fn reply_to(&self, command: u8, report: &[u8]) -> Option<Reply> {
        let body = match self.wire {
            Wire::Plain => report,
            Wire::Headset => report.strip_prefix(&[0x01])?,
        };
        match body {
            [source, echo, status, data @ ..]
                if *source == self.target & 0x07 && *echo == command =>
            {
                Some(Reply {
                    status: *status,
                    data: data.to_vec(),
                })
            }
            _ => None,
        }
    }

    fn value(&mut self, command: Command, width: usize) -> Result<Option<u32>, Error> {
        let reply = self.exchange(command)?;
        if reply.status != DONE {
            return Ok(None);
        }
        let bytes = reply.data.get(..width).ok_or(Error::UnexpectedReply)?;
        let digits = bytes.iter().rev();
        Ok(Some(
            digits.fold(0, |value, byte| value << 8 | u32::from(*byte)),
        ))
    }

    /// `None`, gdy urządzenie nie ma tej właściwości.
    pub fn get(&mut self, property: Property) -> Result<Option<u32>, Error> {
        let width = match property {
            Property::SleepTime => 4,
            Property::Brightness
            | Property::Dpi
            | Property::DpiX
            | Property::DpiY
            | Property::SidetoneLevel => 2,
            _ => 1,
        };
        self.value(Command::Get(property), width)
    }

    pub fn ask(&mut self, fact: Fact) -> Result<Option<u32>, Error> {
        let width = match fact {
            Fact::Children => 1,
            Fact::Battery | Fact::ProductId => 2,
        };
        self.value(Command::Ask(fact), width)
    }

    pub fn battery(&mut self) -> Result<Option<u8>, Error> {
        let tenths = self.ask(Fact::Battery)?.filter(|tenths| *tenths <= 1000);
        Ok(tenths.map(|tenths| (tenths / 10) as u8))
    }

    /// `false`, gdy zapis wymaga trybu programu.
    fn try_set(&mut self, property: Property, value: u32) -> Result<bool, Error> {
        match self.exchange(Command::Set(property, value))?.status {
            NEEDS_SOFTWARE_MODE => Ok(false),
            status if status == DONE || DONE_ANYWAY.contains(&status) => Ok(true),
            _ => Err(Error::NotConfirmed),
        }
    }

    fn set(&mut self, property: Property, value: u32) -> Result<(), Error> {
        match self.try_set(property, value)? {
            true => Ok(()),
            false => Err(Error::NotConfirmed),
        }
    }

    /// Zapisuje kolejne właściwości. Tryb programu włącza tylko na chwilę
    /// i tylko wtedy, gdy urządzenie bez niego odmawia.
    pub fn apply(&mut self, changes: &[(Property, u32)]) -> Result<(), Error> {
        let mut refused = Vec::new();
        for &(property, value) in changes {
            if !self.try_set(property, value)? {
                refused.push((property, value));
            }
        }
        if refused.is_empty() {
            return Ok(());
        }
        let entered = self.enter_software()?;
        let written = refused
            .into_iter()
            .try_for_each(|(property, value)| self.set(property, value));
        let left = self.leave_software(entered);
        written.and(left)
    }

    /// Odbiornik musi przejść w tryb programu przed urządzeniem za nim.
    fn chain(&self) -> Vec<u8> {
        match self.target {
            SELF => vec![SELF],
            target => vec![SELF, target],
        }
    }

    /// Kto już jest w trybie programu, bo trwa animacja, zostaje w nim także
    /// po `leave_software`.
    fn enter_software(&mut self) -> Result<Entered, Error> {
        let sensitivity = self.sensitivity()?;
        let mut entered = Entered(Vec::new());
        for target in self.chain() {
            let mut link = self.aimed(target);
            let switched = match link.get(Property::Mode) {
                Ok(Some(SOFTWARE)) => continue,
                Ok(_) => link.set(Property::Mode, SOFTWARE),
                Err(error) => Err(error),
            };
            // Nawet bez potwierdzenia tryb mógł się już zmienić.
            entered.0.push(target);
            if let Err(error) = switched {
                let _ = self.leave_software(entered);
                return Err(error);
            }
        }
        self.keep_sensitivity(sensitivity);
        Ok(entered)
    }

    fn leave_software(&mut self, entered: Entered) -> Result<(), Error> {
        let sensitivity = self.sensitivity();
        let mut result = Ok(());
        for target in entered.0.into_iter().rev() {
            // Milczący cel nie zwalnia z przywrócenia pozostałych.
            result = result.and(self.aimed(target).set(Property::Mode, HARDWARE));
        }
        if let Ok(sensitivity) = sensitivity {
            self.keep_sensitivity(sensitivity);
        }
        result
    }

    /// `None`, gdy to nie mysz.
    pub fn sensitivity(&mut self) -> Result<Option<Sensitivity>, Error> {
        if let Some(x) = self.get(Property::DpiX)? {
            let y = self.get(Property::DpiY)?;
            return Ok(Some(Sensitivity { x, y }));
        }
        let both = self.get(Property::Dpi)?;
        Ok(both.map(|x| Sensitivity { x, y: None }))
    }

    /// Zmiana trybu przywraca czułość z profilu myszy, więc podajemy ją
    /// ponownie. Bez niej mysz działa dalej, tylko z inną czułością.
    fn keep_sensitivity(&mut self, wanted: Option<Sensitivity>) {
        let Some(wanted) = wanted else { return };
        if self.sensitivity() == Ok(Some(wanted)) {
            return;
        }
        for (property, value) in wanted.changes() {
            let _ = self.try_set(property, value);
        }
    }
}

impl Sensitivity {
    pub fn changes(self) -> Vec<(Property, u32)> {
        match self.y {
            Some(y) => vec![(Property::DpiX, self.x), (Property::DpiY, y)],
            None => vec![(Property::Dpi, self.x)],
        }
    }
}

const MINUTE: u32 = 60_000;

/// Czas do uśpienia w minutach. `None`, gdy urządzenie nie usypia się samo.
fn sleep_time(link: &mut Link) -> Result<Option<Input>, Error> {
    let Some(enabled) = link.get(Property::SleepEnabled)? else {
        return Ok(None);
    };
    let Some(time) = link.get(Property::SleepTime)? else {
        return Ok(None);
    };
    let minutes = match enabled {
        0 => 0,
        // Pół minuty to nadal włączone usypianie, a zero by je wyłączyło.
        _ => (time / MINUTE).max(1),
    };
    Ok(Some(Input::range(minutes, 0..=90, 1, Unit::MinutesOrOff)))
}

fn sleep_changes(minutes: u32) -> Vec<(Property, u32)> {
    match minutes {
        0 => vec![(Property::SleepEnabled, 0)],
        _ => vec![
            (Property::SleepTime, minutes * MINUTE),
            (Property::SleepEnabled, 1),
        ],
    }
}

/// Jasność w procentach.
fn brightness(link: &mut Link) -> Result<Option<Input>, Error> {
    let level = link.get(Property::Brightness)?;
    Ok(level.map(|level| Input::range(level / 10, 0..=100, 1, Unit::Percent)))
}
