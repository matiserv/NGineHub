//! Bateria słuchawek bezprzewodowych. Każda rodzina wysyła tylko pytanie
//! o baterię. Źródła formatów i ich licencje: docs/review-aim.md.

use std::time::Duration;

use super::{
    Family,
    answers::{Answer, known_level, level, padded, sum, wait},
    sheet,
};
use ngine_core::{
    device::{Battery, Error, Settings},
    protocols::{
        race,
        reports::{Place, Port},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Headset {
    /// Układy Airoha: Audeze, AKG, Skullcandy, Alienware Pro.
    Race,
    Aw920h,
    /// C-Media, pytanie `55 65 01`.
    Media(Media),
    /// Nowsze MCHOSE, ramki `55 AA`.
    Mc,
    /// JBL Quantum 520 do 950.
    Quantum,
    /// Starsze JBL Quantum. Odbiornik trzyma ostatni znany poziom.
    QuantumStored(Stored),
    Jabra(Address, Usage),
    Epos(Epos),
    /// Fractal Design Scape. Prawda oznacza odbiornik.
    Scape(bool),
    Moondrop,
    Inzone,
    InzoneBuds,
    /// Lenovo Wireless VoIP.
    Voip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Usual,
    /// Podaje też stan 0, a źródła nie są zgodne, co on znaczy.
    UnclearState,
    /// VGN nie przysyła bajtu stanu i ma inną kolekcję.
    LevelOnly,
}

/// Kolekcja, w której starsze JBL trzymają raporty 49 i 68.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Vendor,
    Desktop,
}

/// Do kogo trafia pytanie Jabry. Liczba jest adresem z protokołu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Address {
    Base = 1,
    BehindDongle = 4,
    OnUsb = 8,
}

/// Funkcja HID, pod którą Jabra ma swoją kolekcję na stronie FF00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usage {
    First,
    Fifth,
    Any,
}

/// Do kogo trafia pytanie EPOS. Odpowiedź wraca z adresu o jeden niższego.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Epos {
    OnUsb = 1,
    BehindDongle = 5,
}

const SHORT: Duration = Duration::from_millis(500);
const LONG: Duration = Duration::from_millis(1000);

/// `07 C0 0A 09 00 <połączone> <poziom> <ładowanie> <krytyczny> .. .. <poziom
/// krytyczny> <tryb> <xor bajtów 3..=12>`.
fn aw920h_answer(report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 14] = report.first_chunk()?;
    if frame[..4] != [7, 0xc0, 0x0a, 9] || frame[3..13].iter().fold(0, |x, b| x ^ b) != frame[13] {
        return None;
    }
    if frame[5] == 0 {
        return Some(Err(Error::Asleep));
    }
    let percent = if frame[8] == 1 { frame[11] } else { frame[6] };
    Some(known_level(percent, Some(frame[7] == 1)))
}

/// Odbiornik nie wysyła odpowiedzi sam, więc pobieramy raport na żądanie.
/// Zapamiętana stara odpowiedź się nie liczy.
fn aw920h(port: &mut dyn Port) -> Result<Battery, Error> {
    let empty = |report: &[u8]| report.get(1).is_none_or(|&length| length == 0);
    for _ in 0..3 {
        let mut stale = Vec::new();
        for _ in 0..8 {
            stale = port.fetch_input(7, race::LENGTH)?;
            if empty(&stale) {
                stale.clear();
                break;
            }
        }
        port.send_output(&padded(race::LENGTH, &[6, 0xc0, 0x0a]))?;
        for _ in 0..12 {
            port.pause(Duration::from_millis(15));
            let report = port.fetch_input(7, race::LENGTH)?;
            if empty(&report) {
                stale.clear();
            } else if report != stale
                && let Some(answer) = aw920h_answer(&report)
            {
                return answer;
            }
        }
    }
    Err(Error::Asleep)
}

fn media_answer(kind: Media, report: &[u8]) -> Answer<Battery> {
    let &[0x55, 0x65, percent, state, ..] = report else {
        return None;
    };
    if kind == Media::LevelOnly {
        return Some(known_level(percent, None));
    }
    Some(match state {
        0x1a => Err(Error::Asleep),
        2 | 4 => known_level(percent, Some(false)),
        3 => known_level(percent, Some(true)),
        0 if kind == Media::UnclearState => known_level(percent, None),
        _ => return None,
    })
}

/// `55 AA 01 <suma?> <długość> 00 <rodzaj> <polecenie> <włączone> <poziom>`.
/// Ósmy bit poziomu oznacza ładowanie. Suma to XOR od czwartego bajtu.
fn mc_answer(report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 11] = report.first_chunk()?;
    let is_reply = frame[5..8] == [0, 1, 0x0b];
    let is_notice = frame[5..8] == [0, 4, 0x22];
    if frame[..3] != [0x55, 0xaa, 1] || !(is_reply || is_notice) {
        return None;
    }
    if frame[3] & 1 != 0 && frame[3..10].iter().fold(0, |x, b| x ^ b) != frame[10] {
        return None;
    }
    Some(match frame[8] {
        0 => Err(Error::Asleep),
        _ => level(frame[9] & 0x7f, Some(frame[9] & 0x80 != 0)),
    })
}

/// `86 00 DD 01 00 01 .. .. .. .. <błąd> 0D 00 <rozmiar> 00 <wartość>`.
fn quantum_answer(report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 16] = report.first_chunk()?;
    if frame[..6] != [0x86, 0, 0xdd, 1, 0, 1] {
        return None;
    }
    if frame[10] & 0x80 != 0 {
        return Some(Err(Error::Asleep));
    }
    if frame[11..13] != [0x0d, 0] || frame[13..15] == [0, 0] {
        return None;
    }
    let percent = frame[15] & 0x7f;
    Some(match percent {
        // Jedne źródła czytają to jako procenty, a inne jako sześć kresek.
        0..=6 => Err(Error::UnexpectedReply),
        _ => level(percent, Some(frame[15] & 0x80 != 0)),
    })
}

/// Raport 68 mówi, czy słuchawki są połączone. Bez niego poziom z raportu 49
/// zostałby na ekranie także po ich wyłączeniu.
fn quantum_stored(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut stored = |id| match port.feature(id, 64)?.as_slice() {
        &[number, value, ..] if number == id => Ok(value),
        _ => Err(Error::UnexpectedReply),
    };
    if stored(0x68)? != 1 {
        return Err(Error::Asleep);
    }
    known_level(stored(0x49)?, None)
}

/// Numer pytania. Odpowiedź go powtarza, więc nie weźmiemy cudzej.
const JABRA_TURN: u8 = 0x4e;

/// `05 00 <od> <numer> <C0|długość> 12 02 <stan> <poziom>`. Polecenie FE
/// oznacza odmowę, czyli brak słuchawek pod tym adresem.
fn jabra_answer(from: Address, report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 9] = report.first_chunk()?;
    if frame[..2] != [5, 0] || frame[3] != JABRA_TURN || frame[4] >> 6 != 3 {
        return None;
    }
    if frame[5] == 0xfe {
        return Some(Err(Error::Asleep));
    }
    if frame[2] != from as u8 || frame[5..7] != [0x12, 2] {
        return None;
    }
    Some(match frame[4] & 0x3f {
        8.. => level(frame[8], Some(frame[7] & 1 != 0)),
        _ => Err(Error::UnexpectedReply),
    })
}

/// CRC-8 z wielomianem 07, od wartości FF.
fn epos_sum(payload: &[u8]) -> u8 {
    payload.iter().fold(0xff, |sum, byte| {
        (0..8).fold(sum ^ byte, |sum: u8, _| {
            (sum << 1) ^ if sum & 0x80 != 0 { 7 } else { 0 }
        })
    })
}

const EPOS_BATTERY: [u8; 4] = [0x12, 0, 3, 0];

fn epos_request(target: Epos) -> Vec<u8> {
    let mut report = vec![1, 0xeb, 0xfe, 1, 0, 4, 0, target as u8, 0, 4, 0];
    report.extend([epos_sum(&EPOS_BATTERY), 0]);
    report.extend(EPOS_BATTERY);
    padded(107, &report)
}

fn epos_answer(target: Epos, report: &[u8]) -> Answer<Battery> {
    let header: &[u8; 13] = report.first_chunk()?;
    if header[..3] != [1, 0xeb, 0xfe] || header[5..7] != [4, 0] || header[8] != 0 {
        return None;
    }
    let length = usize::from(u16::from_le_bytes([header[9], header[10]]));
    let payload = report.get(13..13 + length)?;
    if header[11..] != [epos_sum(payload), 0] || !payload.starts_with(&EPOS_BATTERY) {
        return None;
    }
    let from = header[7];
    if from != target as u8 - 1 {
        // Odbiornik odsyła pytanie, którego nie miał komu przekazać.
        let returned = target == Epos::BehindDongle && from == Epos::OnUsb as u8;
        return returned.then_some(Err(Error::Asleep));
    }
    Some(match payload[4..] {
        [percent, 0] => level(percent, None),
        _ => Err(Error::UnexpectedReply),
    })
}

/// Bajt 15 to poziom, 19 połączenie radiowe, a 23 kabel USB.
fn scape_answer(radio: bool, report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 24] = report.first_chunk()?;
    if frame[..4] != [2, 0xf1, 0x21, 0] {
        return None;
    }
    Some(match radio && frame[19] != 1 {
        true => Err(Error::Asleep),
        false => level(frame[15], Some(frame[23] == 1)),
    })
}

/// `4B 80 27 06 00 00 00 00 <połączone> <poziom>`.
fn moondrop_answer(report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 10] = report.first_chunk()?;
    if frame[..3] != [0x4b, 0x80, 0x27] || frame[3] < 6 {
        return None;
    }
    Some(match frame[8] {
        0 => Err(Error::Asleep),
        _ => level(frame[9], None),
    })
}

/// Numer pytania. INZONE Hub zaczyna od małych liczb.
const INZONE_TURN: [u8; 2] = [0x0d, 0x40];

fn inzone_request() -> Vec<u8> {
    let mut report = vec![2, 0x0c, 1, 0, 0xfc, 8, 0x96, 0xc3, 0x41, 4, 1];
    report.extend(INZONE_TURN);
    report.push(sum(&report[6..]));
    padded(64, &report)
}

/// `02 <długość> 04 FF .. 00 96 C3 14 04 10 <numer> <dane> <suma>`.
fn inzone_payload(report: &[u8]) -> Option<&[u8]> {
    let length = usize::from(*report.get(1)?);
    let body = report.get(5..=length)?;
    let is_ours = report[0] == 2
        && report[2..4] == [4, 0xff]
        && body.starts_with(&[0, 0x96, 0xc3, 0x14, 4, 0x10])
        && body.get(6..8) == Some(&INZONE_TURN)
        && report.get(length + 1) == Some(&sum(body));
    is_ours.then(|| &body[8..])
}

fn inzone_answer(report: &[u8]) -> Answer<Battery> {
    let &[charging, percent] = inzone_payload(report)? else {
        return Some(Err(Error::UnexpectedReply));
    };
    Some(match percent {
        0xff => Err(Error::Asleep),
        _ => level(percent, Some(charging != 0)),
    })
}

/// Trzy pary stan i poziom: lewa, prawa i etui. FF oznacza brak odczytu.
/// Pokazujemy słabszą słuchawkę, bo ona kończy słuchanie.
fn buds_answer(report: &[u8]) -> Answer<Battery> {
    let &[_, left, _, right, ..] = inzone_payload(report)? else {
        return Some(Err(Error::UnexpectedReply));
    };
    Some(match left.min(right) {
        0xff => Err(Error::Asleep),
        percent => level(percent, None),
    })
}

fn voip_answer(report: &[u8]) -> Answer<Battery> {
    let &[0x27, 1, error, _, _, _, _, percent, ..] = report else {
        return None;
    };
    Some(match error {
        0 => known_level(percent, None),
        _ => Err(Error::Asleep),
    })
}

impl Headset {
    fn ask(self, port: &mut dyn Port) -> Result<Battery, Error> {
        match self {
            Self::Race => known_level(race::battery(port)?, None),
            Self::Aw920h => aw920h(port),
            Self::Media(kind) => {
                port.send_output(&padded(64, &[0x55, 0x65, 1]))?;
                wait(port, 0x55, SHORT, |report| media_answer(kind, report))
            }
            Self::Mc => {
                port.send_output(&padded(64, &[0x55, 0xaa, 1, 0, 1, 0, 1, 0x0b]))?;
                wait(port, 0x55, SHORT, mc_answer)
            }
            Self::Quantum => {
                let request = [0x88, 0, 0xdd, 1, 0, 1, 0, 2, 0, 0x0d, 0];
                port.send_feature(&padded(64, &request))?;
                wait(port, 0x86, LONG, quantum_answer)
            }
            Self::QuantumStored(_) => quantum_stored(port),
            Self::Jabra(address, _) => {
                let request = [5, address as u8, 0, JABRA_TURN, 0x46, 0x12, 2];
                port.send_output(&padded(64, &request))?;
                wait(port, 5, LONG, |report| jabra_answer(address, report))
            }
            Self::Epos(target) => {
                port.send_output(&epos_request(target))?;
                wait(port, 1, LONG, |report| epos_answer(target, report))
            }
            Self::Scape(radio) => {
                port.send_output(&[2, 0xf1, 0x21, 0])?;
                wait(port, 2, LONG, |report| scape_answer(radio, report))
            }
            Self::Moondrop => {
                port.send_output(&padded(64, &[0x4b, 0x80, 0x27]))?;
                wait(port, 0x4b, SHORT, moondrop_answer)
            }
            Self::Inzone => {
                port.send_output(&inzone_request())?;
                wait(port, 2, LONG, inzone_answer)
            }
            Self::InzoneBuds => {
                port.send_output(&inzone_request())?;
                wait(port, 2, LONG, buds_answer)
            }
            Self::Voip => {
                port.send_feature(&padded(61, &[0x24, 1]))?;
                wait(port, 0x27, SHORT, voip_answer)
            }
        }
    }
}

impl Family for Headset {
    fn place(&self) -> Place {
        let interface = match self {
            Self::Aw920h => Some(5),
            Self::Voip => Some(3),
            _ => None,
        };
        let usages: &'static [(u16, Option<u16>)] = match self {
            Self::Race | Self::Aw920h => race::PLACE.usages,
            Self::Media(Media::LevelOnly) | Self::Moondrop => &[(0x0c, Some(1))],
            Self::Media(_) => &[(0xff90, Some(1))],
            Self::Mc | Self::Voip => &[(0xff07, Some(0x222))],
            Self::Quantum => &[(0xff12, None)],
            Self::QuantumStored(Stored::Vendor) => &[(0xff13, None), (0xff00, Some(1))],
            Self::QuantumStored(Stored::Desktop) => &[(1, Some(0))],
            Self::Jabra(_, Usage::First) | Self::Scape(_) => &[(0xff00, Some(1))],
            Self::Jabra(_, Usage::Fifth) => &[(0xff00, Some(5))],
            Self::Jabra(_, Usage::Any) => &[(0xff00, None)],
            Self::Epos(_) => &[(0xffff, Some(1))],
            Self::Inzone | Self::InzoneBuds => &[(0xff04, None)],
        };
        Place { interface, usages }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(sheet(Some(self.ask(port)?)))
    }
}

#[cfg(test)]
mod tests;
