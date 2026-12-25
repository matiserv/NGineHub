//! Podświetlenie zapisywane w urządzeniu (klasa 0F). Efekt działa potem bez
//! programu. Klatki animacji ze wspólnego RGB idą przez OpenRGB i tu nie trafiają.

mod models;

use ngine_core::config::Rgb;
use ngine_core::device::Error;

use super::{Fault, Opcode, Reply, Session, confirm};

const READ_EFFECT: Opcode = (0x0f, 0x82);
const WRITE_EFFECT: Opcode = (0x0f, 0x02);
const READ_BRIGHTNESS: Opcode = (0x0f, 0x84);
const WRITE_BRIGHTNESS: Opcode = (0x0f, 0x04);
const SET_MODE: Opcode = (0, 0x04);
/// Jedyne tempo fali i koła barw potwierdzone w źródłach.
const WAVE_SPEED: u8 = 0x28;

/// Efekt bez parametrów. Liczba to jego numer w protokole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Off = 0,
    Static = 1,
    Breathing = 2,
    Spectrum = 3,
    Wave = 4,
    Reactive = 5,
    Starlight = 7,
    Wheel = 10,
}

impl Kind {
    /// Urządzenie może samo losować kolor.
    pub fn can_be_random(self) -> bool {
        matches!(self, Self::Breathing | Self::Starlight)
    }
}

/// Efekt razem z parametrami, które zapamiętuje urządzenie.
/// `duration` rośnie wraz z czasem trwania rozbłysku.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Static(Rgb),
    Breathing(Option<Rgb>),
    Spectrum,
    Wave { direction: u8 },
    Reactive { duration: u8, colour: Rgb },
    Starlight { duration: u8, colour: Option<Rgb> },
    Wheel { direction: u8 },
}

impl Effect {
    pub fn kind(self) -> Kind {
        match self {
            Self::Off => Kind::Off,
            Self::Static(_) => Kind::Static,
            Self::Breathing(_) => Kind::Breathing,
            Self::Spectrum => Kind::Spectrum,
            Self::Wave { .. } => Kind::Wave,
            Self::Reactive { .. } => Kind::Reactive,
            Self::Starlight { .. } => Kind::Starlight,
            Self::Wheel { .. } => Kind::Wheel,
        }
    }

    /// Bajty po numerze pamięci i diody. Długość zależy od liczby kolorów.
    fn encode(self) -> Vec<u8> {
        let number = self.kind() as u8;
        let with_colour = |start: [u8; 4], Rgb(r, g, b): Rgb| [&start[..], &[r, g, b]].concat();
        match self {
            Self::Off | Self::Spectrum | Self::Breathing(None) => vec![number, 0, 0, 0],
            Self::Static(colour) => with_colour([number, 0, 0, 1], colour),
            Self::Breathing(Some(colour)) => with_colour([number, 1, 0, 1], colour),
            Self::Wave { direction } | Self::Wheel { direction } => {
                vec![number, direction, WAVE_SPEED, 0]
            }
            Self::Reactive { duration, colour } => with_colour([number, 0, duration, 1], colour),
            Self::Starlight {
                duration,
                colour: None,
            } => vec![number, 0, duration, 0],
            Self::Starlight {
                duration,
                colour: Some(colour),
            } => with_colour([number, 0, duration, 1], colour),
        }
    }

    /// Dwa kolory, klatki programu i nowe efekty pozostają nierozpoznane.
    fn decode(bytes: &[u8]) -> Option<Self> {
        let colour = Rgb(bytes[4], bytes[5], bytes[6]);
        Some(match bytes[..4] {
            [0, ..] => Self::Off,
            [1, ..] => Self::Static(colour),
            [2, 0, ..] => Self::Breathing(None),
            [2, 1, ..] => Self::Breathing(Some(colour)),
            [3, ..] => Self::Spectrum,
            [4, direction, ..] => Self::Wave { direction },
            [5, _, duration, _] => Self::Reactive { duration, colour },
            [7, _, duration, 0] => Self::Starlight {
                duration,
                colour: None,
            },
            [7, _, duration, 1] => Self::Starlight {
                duration,
                colour: Some(colour),
            },
            [10, direction, ..] => Self::Wheel { direction },
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BrightnessLeds {
    write: &'static [u8],
    /// `None`, gdy źródła nie potwierdzają odczytu.
    read: Option<u8>,
}

/// Sposób sterowania światłem jednego modelu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lighting {
    transaction: u8,
    /// Efekty, które na tym modelu mają inny numer transakcji.
    exceptions: &'static [(Kind, u8)],
    leds: &'static [u8],
    /// Puste, gdy źródła nie potwierdzają odczytu efektu.
    readable_leds: &'static [u8],
    /// Stacja dokująca odsyła zawsze ten sam numer diody.
    fixed_echo: Option<u8>,
    pub effects: &'static [Kind],
    brightness: Option<BrightnessLeds>,
    /// Numery kierunków: w prawo i w lewo.
    pub directions: [u8; 2],
    /// Transakcja polecenia, które oddaje światło pamięci urządzenia.
    leave_program_mode: Option<u8>,
}

impl Lighting {
    pub fn reports_effect(self) -> bool {
        !self.readable_leds.is_empty()
    }

    pub fn has_brightness(self) -> bool {
        self.brightness.is_some()
    }

    pub fn reports_brightness(self) -> bool {
        self.brightness.is_some_and(|leds| leds.read.is_some())
    }

    /// `None`, gdy strefy świecą różnie albo efekt jest nieznany.
    pub fn read_effect(self, bank: u8, session: &mut Session) -> Reply<Option<Effect>> {
        let mut common = None;
        for (index, led) in self.readable_leds.iter().enumerate() {
            let effect = self.read_led(*led, bank, session)?;
            if index > 0 && effect != common {
                return Ok(None);
            }
            common = effect;
        }
        Ok(common)
    }

    fn read_led(self, led: u8, bank: u8, session: &mut Session) -> Reply<Option<Effect>> {
        let mut query = [0; 12];
        query[..2].copy_from_slice(&[bank, led]);
        let reply = session.get(self.transaction, READ_EFFECT, &query, 12)?;
        if reply[1] != self.fixed_echo.unwrap_or(led) {
            return Err(Fault::Broken(Error::UnexpectedReply));
        }
        Ok(Effect::decode(&reply[2..12]))
    }

    /// Ten sam efekt trafia do wszystkich stref.
    pub fn write_effect(self, effect: Effect, bank: u8, session: &mut Session) -> Reply<()> {
        if let Some(transaction) = self.leave_program_mode {
            session.set(transaction, SET_MODE, &[0, 0])?;
        }
        let exception = self
            .exceptions
            .iter()
            .find(|(kind, _)| *kind == effect.kind());
        let transaction = exception.map_or(self.transaction, |(_, transaction)| *transaction);
        for led in self.leds {
            let command = [&[bank, *led], &effect.encode()[..]].concat();
            session.set(transaction, WRITE_EFFECT, &command)?;
        }
        if !self.reports_effect() {
            return Ok(());
        }
        confirm(&Some(effect), || self.read_effect(bank, session))
    }

    pub fn read_brightness(self, bank: u8, session: &mut Session) -> Reply<u8> {
        let led = self
            .brightness
            .and_then(|leds| leds.read)
            .ok_or(Fault::Refused)?;
        Ok(session.get(self.transaction, READ_BRIGHTNESS, &[bank, led, 0], 3)?[2])
    }

    pub fn write_brightness(self, level: u8, bank: u8, session: &mut Session) -> Reply<()> {
        let leds = self.brightness.ok_or(Fault::Refused)?;
        for led in leds.write {
            session.set(self.transaction, WRITE_BRIGHTNESS, &[bank, *led, level])?;
        }
        if leds.read.is_none() {
            return Ok(());
        }
        confirm(&level, || self.read_brightness(bank, session))
    }
}
