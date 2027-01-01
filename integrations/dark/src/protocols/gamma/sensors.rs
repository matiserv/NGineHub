//! Pomiary przełączników: podgląd skoku i kalibracja. Klawiatura oddaje je
//! w dwóch połowach po 89 liczb, każdą w trzech raportach. Tylko pierwszy z nich
//! ma nagłówek.

use std::time::Duration;

use ngine_core::device::Error;

use super::{
    DELAY, HEADER, KEYS, MARK, Memory, REPLY, REPLY_ATTEMPTS, REPLY_TIME, REPORT_SIZE, SYSTEM,
    WRITE_DELAY, send,
};
use crate::protocols::{Sensors, port::Port};

const COMMAND: u8 = 0x12;
const TRAVEL: u8 = 2;
const CALIBRATION: u8 = 6;
const START: u8 = 0x0c;
const STOP: u8 = 0x0d;
pub(super) const HALF: usize = 89;
/// Dalsze raporty mają same dane i zera na końcu.
const PAYLOAD: usize = 60;
/// Pełny skok w mikrometrach, tak jak liczy go konfigurator.
pub(super) const FULL: u32 = 3800;
/// Skalibrowany klawisz zgłasza wartość większą od zera i mniejszą od tej.
const CALIBRATED: u16 = 200;
/// Umowny kod klawisza Fn, który nie ma swojego numeru HID.
const FN: u16 = 0xf0;

/// Położenia czujników w kolejności `KEYS`.
#[rustfmt::skip]
const PLACES: [u8; KEYS.len()] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 16,
    21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36,
    37, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56,
    57, 58, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 102, 110,
    112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 123, 125, 131, 132, 133, 137,
    141, 143, 144, 145, 146, 147,
];
const FN_PLACE: u8 = 142;

pub static SENSORS: Sensors = Sensors {
    travel,
    calibrate,
    calibrated,
    keys: || KEYS.iter().map(|&key| key.into()).chain([FN]).collect(),
};

fn samples(port: &mut dyn Port, kind: u8, half: u8) -> Result<Vec<u16>, Error> {
    read_half(port, kind, half, false)
}

pub(super) fn depths(port: &mut dyn Port, half: u8) -> Result<Vec<u16>, Error> {
    read_half(port, TRAVEL, half, true)
}

fn read_half(port: &mut dyn Port, kind: u8, half: u8, live: bool) -> Result<Vec<u16>, Error> {
    let receive = |port: &mut dyn Port, wait: Duration| {
        if live {
            port.pressure(wait)
        } else {
            port.input(wait)
        }
    };
    for n in 0..REPLY_ATTEMPTS {
        if receive(port, Duration::ZERO)?.is_none() {
            break;
        }
        if live && n + 1 == REPLY_ATTEMPTS {
            return Err(Error::UnexpectedReply);
        }
    }
    send(port, COMMAND, 4, &[kind, half, 0xff, 0xff], DELAY)?;
    let mut bytes = Vec::with_capacity(HALF * 2 + 1);
    for _ in 0..REPLY_ATTEMPTS {
        let wait = if live {
            Duration::from_millis(3)
        } else {
            REPLY_TIME
        };
        let Some(reply) = receive(port, wait)? else {
            break;
        };
        if reply.len() != REPORT_SIZE - 1 {
            if live {
                return Err(Error::UnexpectedReply);
            }
            continue;
        }
        if !bytes.is_empty() {
            if live && reply[PAYLOAD..].iter().any(|&v| v != 0) {
                return Err(Error::UnexpectedReply);
            }
            bytes.extend(&reply[..PAYLOAD]);
        } else if [reply[0], reply[2], reply[HEADER + 1]] == [MARK, COMMAND | REPLY, kind] {
            bytes.extend(&reply[HEADER + 2..]);
        } else if live {
            return Err(Error::UnexpectedReply);
        }
        if let Some(bytes) = bytes.get(..HALF * 2) {
            let numbers = bytes.as_chunks().0.iter();
            return Ok(numbers.map(|pair| u16::from_le_bytes(*pair)).collect());
        }
    }
    Err(Error::UnexpectedReply)
}

pub(super) fn position(key: u16) -> Result<usize, Error> {
    let known = KEYS.iter().position(|&other| u16::from(other) == key);
    Ok(usize::from(PLACES[known.ok_or(Error::OtherModel)?]))
}

fn travel(port: &mut dyn Port, key: u16) -> Result<Option<u8>, Error> {
    let sensor = position(key)?;
    let samples = samples(port, TRAVEL, (sensor / HALF) as u8 + 1)?;
    let distance = u32::from(samples[sensor % HALF]);
    Ok(Some((distance * 100 / FULL).min(100) as u8))
}

fn calibrate(port: &mut dyn Port, on: bool) -> Result<(), Error> {
    if on {
        // Obca elektronika za tym samym numerem nie dostanie tego polecenia.
        Memory::read(port)?;
    }
    let command = if on { START } else { STOP };
    send(port, SYSTEM, 3, &[command, 0xff, 0xff], WRITE_DELAY)
}

fn calibrated(port: &mut dyn Port) -> Result<Vec<u16>, Error> {
    let mut all = samples(port, CALIBRATION, 1)?;
    all.extend(samples(port, CALIBRATION, 2)?);
    let keys = KEYS.iter().map(|&key| u16::from(key)).chain([FN]);
    let places = PLACES.iter().chain([&FN_PLACE]);
    let done = keys
        .zip(places)
        .filter(|(_, place)| (1..CALIBRATED).contains(&all[usize::from(**place)]));
    Ok(done.map(|(key, _)| key).collect())
}
