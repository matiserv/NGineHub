//! NXP: starsze myszy, klawiatury, podkładka MM800 i stojak ST100. Raport ma
//! 64 bajty bez numeru. Odpowiedź mają tylko pytania i zaczyna się ona od
//! powtórzonego pytania, więc każdy zapis sprawdzamy odczytem.
//!
//! Lista `Command` jest pełna: reset, tryb aktualizacji i pozostałe polecenia
//! zapisu do pamięci nie mają tu zapisu.

pub mod lights;
pub mod mouse;
#[cfg(test)]
pub mod tests;

use std::time::Duration;

use ngine_core::{
    device::{Error, Input, Origin, Setting, Settings, Storage},
    protocols::mouse as shared,
};

use super::{
    After, Family,
    port::{Port, Usage},
};

/// Źródła nie podają funkcji kolekcji, a raport wyjściowy ma tylko jedna.
pub const PLACE: Usage = (0xffc2, None);
const REPORT: usize = 64;
type Report = [u8; REPORT];

/// Ustawienia czujnika myszy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensor {
    CurrentStage,
    LiftOff,
    AngleSnapping,
    /// Bit 0 to snajper, bity od 1 do 5 to poziomy.
    EnabledStages,
    /// Od 0 do 5, zero to snajper.
    Stage(u8),
}

impl Sensor {
    fn code(self) -> u8 {
        match self {
            Self::CurrentStage => 0x02,
            Self::LiftOff => 0x03,
            Self::AngleSnapping => 0x04,
            Self::EnabledStages => 0x05,
            Self::Stage(number) => 0xd0 + number.min(5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Lamp {
    Mouse = 0x01,
    /// Klawiatura i stojak.
    Keyboard = 0x03,
    Mousepad = 0x04,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Channel {
    Red = 1,
    Green = 2,
    Blue = 3,
}

#[derive(Clone, Copy, Debug)]
pub enum Command<'a> {
    Identify,
    Read(Sensor, bool),
    /// `true` zapisuje w pamięci myszy, `false` działa od razu.
    Write(Sensor, bool, &'a [u8]),
    /// Kto obsługuje przyciski czułości, snajpera i klawisze G.
    ButtonsToProgram,
    ButtonsToHardware,
    LightsToProgram(Lamp),
    /// Odstęp między raportami w milisekundach. Urządzenie zapamiętuje także
    /// błędną wartość, dlatego przyjmujemy tylko znane.
    Interval(u8),
    /// Strefy myszy: numer i trzy składowe.
    Zones(&'a [[u8; 4]]),
    /// Diody podkładki lub stojaka po kolei.
    Strip(&'a [[u8; 3]]),
    /// Original K55, three fixed colours from left to right.
    ThreeZones([[u8; 3]; 3]),
    /// Część jednej barwy klawiszy, liczona od 1.
    Part(u8, &'a [u8]),
    ShowPart(Channel),
}

const SET: u8 = 0x07;
const GET: u8 = 0x0e;

impl Command<'_> {
    fn report(self) -> Report {
        let bytes = match self {
            Self::Identify => vec![GET, 0x01],
            Self::Read(sensor, stored) => vec![GET, 0x13, sensor.code(), stored.into()],
            Self::Write(sensor, stored, value) => {
                [&[SET, 0x13, sensor.code(), stored.into()], value].concat()
            }
            Self::ButtonsToHardware => vec![SET, 0x04, 1],
            Self::ButtonsToProgram => vec![SET, 0x04, 2],
            Self::LightsToProgram(lamp) => vec![SET, 0x05, 2, 0, lamp as u8],
            Self::Interval(milliseconds) => vec![SET, 0x0a, 0, 0, milliseconds],
            Self::Zones(zones) => {
                [&[SET, 0x22, zones.len() as u8, 1], zones.as_flattened()].concat()
            }
            Self::ThreeZones(zones) => [&[SET, 0x25, 0, 0], zones.as_flattened()].concat(),
            Self::Strip(leds) => [&[SET, 0x22, leds.len() as u8, 0], leds.as_flattened()].concat(),
            Self::Part(number, colours) => {
                [&[0x7f, number, colours.len() as u8, 0], colours].concat()
            }
            Self::ShowPart(channel) => {
                let last = if channel == Channel::Blue { 2 } else { 1 };
                vec![SET, 0x28, channel as u8, 3, last]
            }
        };
        let mut report = [0; REPORT];
        for (place, byte) in report.iter_mut().zip(bytes) {
            *place = byte;
        }
        report
    }
}

fn send(port: &mut dyn Port, command: Command) -> Result<(), Error> {
    port.send(0, &command.report())
}

/// Powtórzony początek pytania. Zdarzenia klawiszy zaczynają się inaczej.
fn answers(request: &Report, reply: &[u8]) -> Option<Report> {
    let head = if request[1] == 0x01 { 2 } else { 4 };
    let reply: Report = reply.get(..REPORT)?.try_into().ok()?;
    (reply[..head] == request[..head]).then_some(reply)
}

fn ask(port: &mut dyn Port, command: Command) -> Result<Report, Error> {
    const UNRELATED: usize = 32;
    const REPLY: Duration = Duration::from_millis(500);
    for _ in 0..UNRELATED {
        if port.receive(Duration::ZERO)?.is_none() {
            break;
        }
    }
    let request = command.report();
    port.send(0, &request)?;
    for _ in 0..UNRELATED {
        let Some(report) = port.receive(REPLY)? else {
            break;
        };
        if let Some(reply) = answers(&request, &report) {
            return Ok(reply);
        }
    }
    // Oprogramowanie starsze niż 1.20 zostawia odpowiedź w raporcie Feature.
    let reply = port.feature(0)?;
    answers(&request, &reply).ok_or(Error::UnexpectedReply)
}

/// Bieżąca częstotliwość z opisu urządzenia.
fn polling_rate(port: &mut dyn Port) -> Result<Input, Error> {
    let milliseconds = ask(port, Command::Identify)?[16];
    let hertz = shared::rate_from_code(&INTERVALS, milliseconds).ok_or(Error::UnexpectedReply)?;
    Ok(shared::polling_rate(hertz, 1000))
}

const INTERVALS: [(u32, u8); 4] = [(125, 8), (250, 4), (500, 2), (1000, 1)];

/// NXP identifies the wireless receiver, not the keyboard behind it.
/// Changing its interval would reset the receiver.
pub struct K63Receiver;

impl Family for K63Receiver {
    const PLACE: Usage = PLACE;
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let info = ask(port, Command::Identify)?;
        if info[12..16] != [0x1c, 0x1b, 0x50, 0x1b] {
            return Err(Error::OtherModel);
        }
        let rate = shared::rate_from_code(&INTERVALS, info[16]).ok_or(Error::UnexpectedReply)?;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings
            .details
            .push((Setting::PollingRate.label(), format!("{rate} Hz")));
        Ok(settings)
    }

    fn write(&self, _: &mut dyn Port, _: &Settings, _: &Settings) -> Result<After, Error> {
        Err(Error::Unavailable)
    }
}

/// Po tej zmianie urządzenie odłącza się i podłącza na nowo.
fn set_polling_rate(port: &mut dyn Port, after: &Settings) -> Result<After, Error> {
    let hertz = after.number(Setting::PollingRate);
    let interval = hertz.and_then(|hertz| shared::rate_code(&INTERVALS, hertz));
    send(
        port,
        Command::Interval(interval.ok_or(Error::NotConfirmed)?),
    )?;
    Ok(After::Reconnects)
}

/// Klawiatura ma wspólne ustawienie z myszą, a profile zna tylko iCUE.
pub struct Keyboard;

impl Family for Keyboard {
    const PLACE: Usage = PLACE;

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(Settings::new(Storage::Device, Origin::Device)
            .with(Setting::PollingRate, polling_rate(port)?))
    }

    fn write(&self, port: &mut dyn Port, _: &Settings, after: &Settings) -> Result<After, Error> {
        set_polling_rate(port, after)
    }
}
