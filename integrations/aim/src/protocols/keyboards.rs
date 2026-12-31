//! Bateria klawiatur bezprzewodowych. Każda rodzina wysyła tylko pytanie
//! o baterię. Źródła i licencje: docs/review-aim.md.

use std::time::Duration;

use super::{
    Family,
    answers::{Answer, known_level, state, sum, wait},
    sheet,
};
use ngine_core::{
    device::{Battery, Error, Settings},
    protocols::reports::{Place, Port},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// CHERRY MX 3.0S i PIXIU 75.
    Cherry,
    /// CHERRY MX 2.0S. Prawda oznacza WL Pro, który ma to na interfejsie 1.
    CherryMx2(bool),
    /// ATK A87 Ultra na kablu.
    AtkCable,
    /// Starszy kabel ATK A87 Ultra.
    AtkOldCable,
    /// Odbiornik 8K. Dzieli raport na części i czeka na ich potwierdzenie.
    AtkReceiver,
    Alienware,
}

const BATTERY: u8 = 0x1a;

/// `04 <suma, 2 bajty> 1A <argumenty>`.
fn cherry_request(arguments: &[u8]) -> [u8; 64] {
    let mut request = [0; 64];
    request[0] = 4;
    request[3] = BATTERY;
    request[4..4 + arguments.len()].copy_from_slice(arguments);
    request[1] = sum(&request[3..]);
    request
}

/// `04 .. .. 1A .. .. .. .. <poziom> <zasilanie>`. MX 2.0S powtarza początek
/// pytania, a o pozostałych tego nie wiadomo.
fn cherry_answer(repeated: Option<&[u8]>, report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 10] = report.first_chunk()?;
    if frame[0] != 4 || frame[3] != BATTERY || repeated.is_some_and(|start| frame[..5] != *start) {
        return None;
    }
    Some(known_level(frame[8], state(frame[9])))
}

fn cherry(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut found = Err(Error::Asleep);
    // Pierwsze pytanie po przerwie odbiornik potrafi zgubić.
    for _ in 0..2 {
        port.send_output(&cherry_request(&[3, 0, 0, 0x55]))?;
        let patience = Duration::from_millis(400);
        found = wait(port, 4, patience, |report| cherry_answer(None, report));
        if found != Err(Error::Asleep) {
            break;
        }
    }
    found
}

fn cherry_mx2(port: &mut dyn Port) -> Result<Battery, Error> {
    let request = cherry_request(&[6]);
    port.send_output(&request)?;
    wait(port, 4, Duration::from_millis(1500), |report| {
        cherry_answer(Some(&request[..5]), report)
    })
}

/// Numer raportu z opisu kolekcji ATK.
const ATK: u8 = 9;
const ATK_PATIENCE: Duration = Duration::from_millis(600);

/// `09 87 00 00 01 .. <FF minus suma>`.
fn atk_request() -> [u8; 64] {
    let mut request = [0; 64];
    request[..5].copy_from_slice(&[ATK, 0x87, 0, 0, 1]);
    request[63] = 0xff - sum(&request);
    request
}

/// `87 00 00 01 00 02 <poziom> <ładowanie w górnej połowie>`.
fn atk_answer(data: &[u8]) -> Answer<(u8, bool)> {
    match *data {
        [0x87, 0, 0, 1, 0, 2, percent, power, ..] => Some(Ok((percent, power & 0xf0 != 0))),
        _ => None,
    }
}

/// Na kablu brak znacznika nie wyklucza ładowania.
fn on_cable((percent, charging): (u8, bool)) -> Result<Battery, Error> {
    known_level(percent, charging.then_some(true))
}

fn atk_cable(port: &mut dyn Port) -> Result<Battery, Error> {
    port.send_output(&atk_request())?;
    let answer = |report: &[u8]| atk_answer(report.strip_prefix(&[ATK])?);
    on_cable(wait(port, ATK, ATK_PATIENCE, answer)?)
}

fn atk_old_cable(port: &mut dyn Port) -> Result<Battery, Error> {
    port.send_output(&[0, 2, 0x96, 0x24])?;
    let answer = |report: &[u8]| match *report {
        // Zero to odczytane z powrotem pytanie.
        [2, 0x96, 0x24, percent, power, ..] if percent > 0 => Some(Ok((percent, power != 0))),
        _ => None,
    };
    on_cable(wait(port, 0, ATK_PATIENCE, answer)?)
}

/// Część raportu: `09 66 <ile części> <która> <długość> <dane> <suma>`.
/// Najwyższe bity trzech pól to licznik.
struct Part {
    header: [u8; 3],
    data: Vec<u8>,
}

const PART: u8 = 0x66;
const PART_DATA: usize = 14;

impl Part {
    fn new(count: usize, index: usize, data: &[u8]) -> Self {
        let counted = |value: usize, bit: usize| value as u8 | ((index >> bit) as u8 & 1) << 7;
        Self {
            header: [counted(count, 2), counted(index, 1), counted(0, 0)],
            data: data.to_vec(),
        }
    }

    /// Potwierdzenie to ta sama część bez danych.
    fn receipt(&self) -> Self {
        Self {
            header: self.header,
            data: vec![],
        }
    }

    fn report(&self) -> [u8; 20] {
        let [count, index, counter] = self.header;
        let mut report = [0; 20];
        let end = 5 + self.data.len();
        let length = counter | self.data.len() as u8;
        report[..5].copy_from_slice(&[ATK, PART, count, index, length]);
        report[5..end].copy_from_slice(&self.data);
        report[end] = sum(&report[1..end]);
        report
    }

    fn parse(report: &[u8]) -> Option<Self> {
        let &[ATK, PART, count, index, length, ref rest @ ..] = report else {
            return None;
        };
        let end = usize::from(length & 0x7f);
        let is_whole = rest.get(end) == Some(&sum(&report[1..5 + end.min(rest.len())]));
        is_whole.then(|| Self {
            header: [count, index, length & 0x80],
            data: rest[..end].to_vec(),
        })
    }

    fn is_receipt_of(&self, sent: &Self) -> bool {
        self.data.is_empty() && self.header == sent.header
    }

    fn is_last(&self) -> bool {
        self.header[0] & 0x7f == self.header[1] & 0x7f
    }
}

fn atk_receiver(port: &mut dyn Port) -> Result<Battery, Error> {
    let request = atk_request();
    let parts = request.chunks(PART_DATA);
    let count = parts.len();
    for (index, data) in (1..).zip(parts) {
        let part = Part::new(count, index, data);
        let mut received = Err(Error::Asleep);
        for _ in 0..3 {
            port.send_output(&part.report())?;
            received = wait(port, ATK, Duration::from_millis(150), |report| {
                Part::parse(report)?.is_receipt_of(&part).then_some(Ok(()))
            });
            if received != Err(Error::Asleep) {
                break;
            }
        }
        received?;
    }
    // Poziom jest w pierwszej części, ale odbiornik czeka na potwierdzenie
    // każdej z nich.
    let mut found = None;
    loop {
        let part = wait(port, ATK, ATK_PATIENCE, |report| {
            Part::parse(report)
                .filter(|part| !part.data.is_empty())
                .map(Ok)
        })?;
        port.send_output(&part.receipt().report())?;
        // Pakiet może zaczynać się od numeru raportu, tak jak pytanie.
        let data = part.data.strip_prefix(&[ATK]).unwrap_or(&part.data);
        found = found.or_else(|| atk_answer(data));
        if part.is_last() {
            break;
        }
    }
    let (percent, charging) = found.unwrap_or(Err(Error::UnexpectedReply))?;
    known_level(percent, Some(charging))
}

/// Pytanie to raport cech bez numeru, a odpowiedź to zwykły raport
/// `0E A1 <poziom> <4 na kablu>`.
fn alienware(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut request = [0; 65];
    request[1..3].copy_from_slice(&[0x0e, 0xa1]);
    port.send_feature(&request)?;
    wait(
        port,
        0,
        Duration::from_millis(1500),
        |report| match *report {
            [0x0e, 0xa1, percent, power, ..] => {
                let charging = match power {
                    0 => Some(false),
                    4 => Some(true),
                    _ => None,
                };
                Some(known_level(percent, charging))
            }
            _ => None,
        },
    )
}

impl Family for Keyboard {
    fn place(&self) -> Place {
        let usages: &'static [(u16, Option<u16>)] = match self {
            Self::Cherry | Self::CherryMx2(_) => &[(0xff1c, Some(0x92))],
            Self::AtkCable | Self::AtkOldCable | Self::AtkReceiver => &[(0xff60, Some(0x61))],
            Self::Alienware => &[(0xff00, Some(1))],
        };
        Place {
            interface: (*self == Self::CherryMx2(true)).then_some(1),
            usages,
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let battery = match self {
            Self::Cherry => cherry(port),
            Self::CherryMx2(_) => cherry_mx2(port),
            Self::AtkCable => atk_cable(port),
            Self::AtkOldCable => atk_old_cable(port),
            Self::AtkReceiver => atk_receiver(port),
            Self::Alienware => alienware(port),
        };
        Ok(sheet(Some(battery?)))
    }
}

#[cfg(test)]
mod tests;
