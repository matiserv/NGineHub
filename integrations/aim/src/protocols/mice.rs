//! Bateria myszy, których ustawień nie obsługujemy. Każda rodzina wysyła
//! tylko pytanie o baterię. Źródła i licencje: docs/review-aim.md.

use std::time::Duration;

use super::{
    Family,
    answers::{Answer, known_level, state, sum, wait},
    sheet,
};
use ngine_core::{
    device::{Battery, Error, Identity, Settings},
    protocols::reports::{Place, Port},
    t,
};

/// Prawda w `radio` oznacza mysz za odbiornikiem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseBattery {
    /// MCHOSE na układach Realtek. Wszystkie bajty po numerze są odwrócone.
    Mchose,
    /// Nowsze MCHOSE, raport 4D.
    MchoseInfo,
    /// AJAZZ AJ179 V2.
    Aj179 { radio: bool },
    /// AULA SC580.
    Sc580,
    /// ATK i VXE na platformie BitMouse. ATK ZERO ma ściślejszy format.
    BitMouse { radio: bool, zero: bool },
    /// Układ Telink. Liczba to numer USB myszy na kablu.
    Telink { mouse: u16, radio: bool },
    /// Darmoshark na układzie Nordic.
    Nordic,
    /// Ninjutso Sora V2, a z `full` Sprime PM1.
    SoraV2 { radio: bool, full: bool },
    /// Ninjutso Ten.
    Ten,
    /// ZOWIE EC-CW. Inne polecenia `A5` restartują odbiornik.
    Zowie,
}

/// Pyta raportem cech i czyta go, aż powtórzy polecenie. Do tego czasu trzyma
/// odpowiedź na poprzednie pytanie.
fn echoed(port: &mut dyn Port, request: &[u8], pause: u64, tries: usize) -> Result<Vec<u8>, Error> {
    port.send_feature(request)?;
    for _ in 0..tries {
        port.pause(Duration::from_millis(pause));
        let reply = port.feature(request[0], request.len())?;
        if reply.starts_with(&request[..2]) && reply.len() > 12 {
            return Ok(reply);
        }
    }
    Err(Error::Asleep)
}

const MCHOSE_STATUS: u8 = 6;
/// A5 Ultra podaje numer Realteka zamiast własnego.
const MCHOSE_VENDORS: [u16; 4] = [0x5253, 0x3837, 0x41e4, 0x0bda];

/// Numer modelu podaje mysz, także za wspólnym odbiornikiem.
fn mchose_name(model: u16) -> Option<&'static str> {
    Some(match model {
        0x0031 => "MCHOSE M7 Ultra",
        0x00b0 => "MCHOSE L7 Pro",
        0x4015 => "MCHOSE L7 Pro+",
        0x4018 => "MCHOSE A7 V2 Pro",
        0x4019 => "MCHOSE A7 V2 Ultra",
        0x4021 => "MCHOSE A7 V2 Ultra+",
        0x4023 => "MCHOSE A7 V2 Pro+",
        _ => return None,
    })
}

/// Po odwróceniu: producent, model, wersja, tryb, poziom i ładowanie.
fn mchose_answer(report: &[u8]) -> Answer<(u16, Battery)> {
    let frame: &[u8; 13] = report.first_chunk()?;
    let data = frame.map(|byte| !byte);
    if data[1] != MCHOSE_STATUS {
        return None;
    }
    let vendor = u16::from_le_bytes([data[2], data[3]]);
    let model = u16::from_le_bytes([data[4], data[5]]);
    if data[2..] == [0; 11] {
        return Some(Err(Error::Asleep));
    }
    if !MCHOSE_VENDORS.contains(&vendor) {
        return Some(Err(Error::OtherModel));
    }
    Some(known_level(data[11], state(data[12])).map(|battery| (model, battery)))
}

/// Mniej więcej co drugie pytanie wraca bez odpowiedzi, a część odbiorników
/// odpowiada tylko na dłuższym raporcie. Poziom liczy się od razu, gdy dwa
/// odczyty są zgodne.
fn mchose(port: &mut dyn Port) -> Result<Settings, Error> {
    let mut failure = Error::Asleep;
    for (id, length) in [(0x11, 21), (0x12, 65)] {
        let mut request = vec![0xff; length];
        request[..2].copy_from_slice(&[id, !MCHOSE_STATUS]);
        let mut seen = None;
        for _ in 0..4 {
            if port.send_feature(&request).is_err() {
                break;
            }
            port.pause(Duration::from_millis(100));
            match mchose_answer(&port.feature(id, length)?) {
                Some(Ok(found)) if seen == Some(found) => break,
                Some(Ok(found)) => seen = Some(found),
                Some(Err(Error::Asleep)) | None => {}
                Some(Err(error)) => failure = error,
            }
        }
        if let Some((model, battery)) = seen {
            let mut settings = sheet(Some(battery));
            settings.own_name = mchose_name(model);
            settings.identity = match settings.own_name {
                Some(_) => Identity::Own(format!("mchose:{model:04x}")),
                None => Identity::Unknown,
            };
            return Ok(settings);
        }
    }
    Err(failure)
}

fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |x, byte| x ^ byte)
}

/// `4D 01 01 <długość> 00 09 .. .. <dane> <xor od trzeciego bajtu>`. Same FF
/// zamiast danych to mysz poza zasięgiem.
fn mchose_info_answer(report: &[u8]) -> Answer<Battery> {
    let header: &[u8; 8] = report.first_chunk()?;
    if header[..2] != [0x4d, 1] || header[4..6] != [0, 9] {
        return None;
    }
    let end = 8 + usize::from(header[3]);
    let data = report.get(8..end)?;
    if data == [0xff] {
        return Some(Err(Error::Asleep));
    }
    if data.len() < 14
        || report.get(end) != Some(&xor(&report[2..end]))
        || data[..2] != [0x37, 0x38]
    {
        return None;
    }
    Some(match data[10] {
        0 => Err(Error::Asleep),
        _ => known_level(data[12], state(data[11])),
    })
}

fn mchose_info(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut request = [0; 64];
    request[..9].copy_from_slice(&[0x4d, 1, 1, 0, 0, 9, 0, 0, 8]);
    let mut found = Err(Error::Asleep);
    // Pierwsze pytanie potrafi tylko obudzić łącze.
    for _ in 0..2 {
        port.send_output(&request)?;
        found = wait(port, 0x4d, Duration::from_millis(1500), mchose_info_answer);
        if found != Err(Error::Asleep) {
            break;
        }
    }
    found
}

struct Info {
    model: [u8; 4],
    power: u8,
    percent: u8,
    linked: bool,
}

/// `<polecenie> <stan> .. .. <model, 4 bajty> .. <zasilanie> <poziom>
/// <połączona> .. <suma od piątego bajtu>`. Raport nie ma numeru.
fn info_answer(command: u8, report: &[u8]) -> Answer<Info> {
    let frame: &[u8; 32] = report.first_chunk()?;
    if frame[0] != command {
        return None;
    }
    match frame[1] {
        0 if frame[31] == sum(&frame[4..31]) => Some(Ok(Info {
            model: [frame[4], frame[5], frame[6], frame[7]],
            power: frame[12],
            percent: frame[13],
            linked: frame[14] != 0,
        })),
        2 => Some(Err(Error::Asleep)),
        _ => None,
    }
}

fn info(port: &mut dyn Port, command: u8, packets: u8) -> Result<Info, Error> {
    let mut request = [0; 33];
    request[1..4].copy_from_slice(&[command, 0, packets]);
    port.send_output(&request)?;
    let patience = Duration::from_millis(400);
    wait(port, 0, patience, |report| info_answer(command, report))
}

/// Ten sam odbiornik mają myszy innych marek. Rozróżnia je model w odpowiedzi.
fn aj179(port: &mut dyn Port, radio: bool) -> Result<Settings, Error> {
    let info = info(port, 0x10, 0)?;
    if radio && !info.linked {
        return Err(Error::Asleep);
    }
    let mut settings = sheet(Some(known_level(info.percent, state(info.power))?));
    if info.model == *b"M179" {
        settings.identity = Identity::Own("M179".into());
        settings.own_name = Some("AJAZZ AJ179 V2");
    } else {
        settings.identity = Identity::Unknown;
    }
    Ok(settings)
}

/// Podczas ładowania mysz podaje 100 bez względu na poziom, więc go nie pokażemy.
fn sc580(port: &mut dyn Port) -> Result<Settings, Error> {
    let info = info(port, 0x30, 1)?;
    if !info.linked {
        return Err(Error::Asleep);
    }
    if info.power != 1 {
        return Ok(sheet(Some(known_level(info.percent, state(info.power))?)));
    }
    let mut settings = sheet(None);
    settings.charging = Some(true);
    let charging = t!("aim.charging").into();
    settings.details.push(("USB".into(), charging));
    Ok(settings)
}

fn bit_mouse_request(radio: bool, command: u8) -> [u8; 64] {
    let mut request = [0; 64];
    request[..8].copy_from_slice(&[8, 0, 0x72, 2, 0, radio.into(), command, 1]);
    request[1] = sum(&request[2..]);
    request
}

/// `08 72 <stan> .. .. <polecenie> <długość> <wartość>`.
fn bit_mouse_answer(command: u8, zero: bool, report: &[u8]) -> Answer<u8> {
    let frame: &[u8; 8] = report.first_chunk()?;
    if frame[..2] != [8, 0x72] || frame[5] != command {
        return None;
    }
    let is_fresh = match zero {
        true => frame[2] == 0 && frame[6] == 1,
        // Stan 2 to zajęty odbiornik, a FF odmowa.
        false => !matches!(frame[2], 2 | 0xff) && frame[6] > 0,
    };
    Some(match is_fresh {
        true => Ok(frame[7]),
        false => Err(Error::Asleep),
    })
}

fn bit_mouse(port: &mut dyn Port, radio: bool, zero: bool) -> Result<Battery, Error> {
    let mut value = |command| {
        port.send_output(&bit_mouse_request(radio, command))?;
        let patience = Duration::from_millis(700);
        wait(port, 8, patience, |report| {
            bit_mouse_answer(command, zero, report)
        })
    };
    let percent = value(7)?;
    let charging = value(15).ok().and_then(state);
    known_level(percent, charging)
}

/// `51 06 01 .. <producent> <model> .. .. <łącze> <poziom> <ładowanie>`.
/// W łączu bit 3 to połączona mysz, a trzy niższe mówią, czy pyta odbiornik.
fn telink(port: &mut dyn Port, mouse: u16, radio: bool) -> Result<Battery, Error> {
    let mut request = [0; 21];
    request[..2].copy_from_slice(&[0x51, 6]);
    let reply = echoed(port, &request, 50, 6)?;
    if reply[2] != 1 || reply[4..6] != [0x8a, 0x24] || reply[6..8] != mouse.to_le_bytes() {
        return Err(Error::OtherModel);
    }
    // Odbiornik podaje ostatni poziom także po odejściu myszy.
    if radio && (reply[10] & 7 != 1 || reply[10] & 8 == 0) {
        return Err(Error::Asleep);
    }
    known_level(reply[11], state(reply[12]))
}

/// Wszystkie 64 bajty dają w sumie A1. Poziom jest w siódmym bajcie, a gdy
/// stoi tam numer 15 19, w dwunastym.
fn nordic_answer(report: &[u8]) -> Answer<Battery> {
    let frame: &[u8; 64] = report.first_chunk()?;
    if frame[0] != 0x41 || frame[3] != 1 || sum(frame) != 0xa1 {
        return None;
    }
    let at = if frame[6..8] == [0x15, 0x19] { 11 } else { 6 };
    Some(known_level(frame[at], None))
}

fn nordic(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut request = [0; 65];
    request[1..5].copy_from_slice(&[0x41, 0, 0x81, 1]);
    request[64] = 0xde;
    port.send_output(&request)?;
    wait(port, 0, Duration::from_millis(600), nordic_answer)
}

/// `05 15 .. <poziom, dziesiąty> <ładowanie> <pełna> <połączona>`. Pierwsze
/// odpowiedzi po przerwie bywają puste.
fn sora_v2(port: &mut dyn Port, radio: bool, full: bool) -> Result<Battery, Error> {
    let mut request = [0; 32];
    request[..5].copy_from_slice(&[5, 0x15, 0, 0, 1]);
    for _ in 0..4 {
        let reply = echoed(port, &request, 60, 1)?;
        let (percent, charging, is_full) = (reply[9], reply[10] != 0, reply[11] != 0);
        if radio && reply[12] == 0 {
            continue;
        }
        if full && is_full {
            return known_level(100, Some(false));
        }
        if percent > 0 {
            return known_level(percent, Some(charging));
        }
    }
    Err(Error::Asleep)
}

/// `06 <polecenie> .. <wartość, dziewiąty bajt>`: 12 to poziom, 11 ładowanie.
fn ten(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut value = |command| {
        let mut request = [0; 16];
        request[..5].copy_from_slice(&[6, command, 0, 0, 1]);
        echoed(port, &request, 30, 3).map(|reply| reply[8])
    };
    let percent = value(0x12)?;
    known_level(percent, value(0x11).ok().and_then(state))
}

/// `<napięcie w mV> <poziom> EC`. Odpowiedź nie powtarza pytania, więc
/// napięcie musi pasować do ogniwa. Zero oznacza brak myszy.
fn zowie_answer(report: &[u8]) -> Answer<Battery> {
    let &[low, high, percent, 0xec, ..] = report else {
        return None;
    };
    match u16::from_le_bytes([low, high]) {
        0 => Some(Err(Error::Asleep)),
        3000..=4500 => Some(known_level(percent, None)),
        _ => None,
    }
}

fn zowie(port: &mut dyn Port) -> Result<Battery, Error> {
    let mut request = [0; 65];
    request[1..3].copy_from_slice(&[0xa5, 3]);
    port.send_output(&request)?;
    wait(port, 0, Duration::from_millis(1000), zowie_answer)
}

impl Family for MouseBattery {
    fn place(&self) -> Place {
        let interface = match self {
            Self::Aj179 { .. } => Some(2),
            Self::Nordic => Some(3),
            _ => None,
        };
        let usages: &'static [(u16, Option<u16>)] = match self {
            Self::Mchose | Self::MchoseInfo | Self::Ten => &[(0xff01, Some(1))],
            // Źródła podają sam interfejs.
            Self::Aj179 { .. } => &[],
            Self::Sc580 => &[(0xff02, Some(0))],
            Self::BitMouse { .. } => &[(0xff05, Some(1))],
            Self::Telink { .. } => &[(0x8c, Some(1))],
            Self::Nordic => &[(0xff0a, Some(1))],
            Self::SoraV2 { .. } => &[(0xffa0, Some(1))],
            Self::Zowie => &[(0x00ff, None), (0xff00, None)],
        };
        Place { interface, usages }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let battery = match *self {
            Self::Mchose => return mchose(port),
            Self::Aj179 { radio } => return aj179(port, radio),
            Self::Sc580 => return sc580(port),
            Self::MchoseInfo => mchose_info(port),
            Self::BitMouse { radio, zero } => bit_mouse(port, radio, zero),
            Self::Telink { mouse, radio } => telink(port, mouse, radio),
            Self::Nordic => nordic(port),
            Self::SoraV2 { radio, full } => sora_v2(port, radio, full),
            Self::Ten => ten(port),
            Self::Zowie => zowie(port),
        };
        Ok(sheet(Some(battery?)))
    }
}

#[cfg(test)]
mod tests;
