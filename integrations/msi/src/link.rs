//! Ramki `0D B0`. Tak samo rozmawiają mysz VERSA PRO WIRELESS, jej stacja
//! i klawiatura STRIKE PRO WIRELESS. Opis: docs/protocols/msi-versa.md.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Error},
    protocols::reports::{HidPort, Place, Port},
};

/// Numer USB stacji, w której siedzi odbiornik myszy.
pub const DOCK: u16 = 0x1188;

fn place(pid: u16) -> Place {
    match pid {
        DOCK => Place {
            interface: Some(2),
            usages: &[(0xff00, Some(0x01))],
        },
        _ => Place {
            interface: Some(1),
            usages: &[(0x00ff, Some(0x01))],
        },
    }
}

/// Pełna lista wysyłanych poleceń. MSI Center zna też przywracanie ustawień
/// fabrycznych i aktualizację oprogramowania. Celowo ich tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Bez niego zmiany znikają po wyłączeniu myszy.
    Store,
    Profile,
    Battery,
    Stage,
    Dpi,
    Button,
    Rate,
    Snapping,
    LiftOff,
    MotionSync,
    LightSleep,
    Gear,
    /// Odpina makro od przycisku, zanim dostanie on zwykłą funkcję.
    Macro,
    /// Efekt całego urządzenia. Znika po wyłączeniu, dopóki nie pójdzie
    /// `StoreLight`. Myszy nie wolno o niego pytać: MSI Center tego nie robi,
    /// a mysz po takim pytaniu przestaje odpowiadać.
    Light,
    /// Wybiera strefę dla następnego `ZoneLight`.
    Zone,
    ZoneLight,
    StoreLight,
}

impl Command {
    fn code(self) -> [u8; 2] {
        match self {
            Self::Store | Self::StoreLight => [0, 0x02],
            Self::Profile => [0, 0x04],
            Self::Battery => [0, 0x05],
            Self::Stage => [0, 0x06],
            Self::Dpi => [0, 0x07],
            Self::Button => [0, 0x08],
            Self::Rate => [0, 0x09],
            Self::Snapping => [0, 0x0a],
            Self::LiftOff => [0, 0x0b],
            Self::MotionSync => [0, 0x0c],
            Self::LightSleep => [0, 0x0d],
            Self::Gear => [0, 0x0e],
            Self::Macro => [2, 0x02],
            Self::Light => [1, 0x02],
            Self::Zone => [1, 0x03],
            Self::ZoneLight => [1, 0x04],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Read = 1,
    Write = 2,
}

/// Długość danych, a zaraz za nią same dane.
const LENGTH: usize = 7;
const DATA: usize = 8;
const FRAME: usize = 64;

/// Odpowiedź przychodzi zwykle do 20 ms, a zgubiona już nie przyjdzie. Mysz,
/// która właśnie oszczędza energię, potrzebowała na nagraniu 0,7 s, więc
/// z każdą próbą czekamy dłużej, zamiast zasypywać ją powtórzeniami.
const WAITS: [Duration; 4] = [
    Duration::from_millis(60),
    Duration::from_millis(120),
    Duration::from_millis(240),
    Duration::from_millis(480),
];
/// Nieruszana mysz odpowiada po kilkunastu milisekundach. Polecenie wysłane
/// zaraz potem co siódmy raz zostaje bez odpowiedzi, więc zachowujemy odstęp.
/// W ruchu mysz odpowiada od razu i go nie potrzebuje.
const PROMPT: Duration = Duration::from_millis(8);
const SPACING: Duration = Duration::from_millis(20);
/// Nieruszana mysz przyjmuje przez radio jedno polecenie na 14 ms, a gęstsze
/// przepadają: co 10 ms doszły trzy na cztery, a co 7 ms połowa.
const SLOT: Duration = Duration::from_millis(15);
/// Tyle obcych raportów pomijamy, czekając na odpowiedź.
const STRAY_REPORTS: usize = 16;

fn header(kind: Kind, command: Command) -> [u8; LENGTH] {
    let [group, code] = command.code();
    [0x0d, 0xb0, kind as u8, 0, 0, group, code]
}

fn found<'a>(reply: &'a [u8], header: &[u8]) -> Option<&'a [u8]> {
    let length = usize::from(*reply.get(LENGTH)?);
    let data = reply.get(DATA..DATA + length)?;
    reply.starts_with(header).then_some(data)
}

/// `declared` to długość wpisana w ramkę. W poleceniach świateł nie zgadza się
/// ona z liczbą danych i tak samo wysyła ją MSI Center.
fn request(header: [u8; LENGTH], declared: u8, data: &[u8]) -> [u8; FRAME + 1] {
    // Pierwszy bajt to numer raportu, którego te urządzenia nie używają.
    let mut request = [0; FRAME + 1];
    let frame = &mut request[1..];
    frame[..LENGTH].copy_from_slice(&header);
    frame[LENGTH] = declared;
    frame[DATA..DATA + data.len()].copy_from_slice(data);
    request
}

/// Wyrzuca spóźnione odpowiedzi, żeby nie potwierdziły następnego polecenia.
/// Oddaje, czy jakieś były.
pub fn forget(port: &mut dyn Port) -> Result<bool, Error> {
    /// Tyle raportów mieści kolejka systemu.
    const QUEUED: usize = 64;
    let mut is_heard = false;
    for _ in 0..QUEUED {
        if port.input(0, Duration::ZERO)?.is_none() {
            break;
        }
        is_heard = true;
    }
    Ok(is_heard)
}

fn exchange(
    port: &mut dyn Port,
    header: [u8; LENGTH],
    declared: u8,
    data: &[u8],
    answers: impl Fn(&[u8]) -> bool,
) -> Result<Vec<u8>, Error> {
    let request = request(header, declared, data);
    for wait in WAITS {
        let start = Instant::now();
        port.send_output(&request)?;
        for _ in 0..STRAY_REPORTS {
            let Some(reply) = port.input(0, wait)? else {
                break;
            };
            if let Some(found) = found(&reply, &header)
                && answers(found)
            {
                let took = start.elapsed();
                if took > PROMPT {
                    port.pause(SPACING.saturating_sub(took));
                }
                return Ok(found.to_vec());
            }
        }
    }
    Err(Error::Asleep)
}

/// Odpowiedź powtarza dane pytania, np. numer przycisku. Mysz czasem odsyła
/// jeszcze raz poprzednią, dlatego je porównujemy.
fn talked(
    port: &mut dyn Port,
    kind: Kind,
    command: Command,
    data: &[u8],
) -> Result<Vec<u8>, Error> {
    let length = data.len() as u8;
    exchange(port, header(kind, command), length, data, |found| {
        found.starts_with(data)
    })
}

pub fn ask(port: &mut dyn Port, command: Command, data: &[u8]) -> Result<Vec<u8>, Error> {
    talked(port, Kind::Read, command, data)
}

pub fn send(port: &mut dyn Port, command: Command, data: &[u8]) -> Result<(), Error> {
    talked(port, Kind::Write, command, data).map(|_| ())
}

/// Światła. Zależnie od polecenia urządzenie odsyła całość, sam numer efektu
/// albo zerową długość.
pub fn shine(
    port: &mut dyn Port,
    command: Command,
    declared: u8,
    data: &[u8],
) -> Result<(), Error> {
    let header = header(Kind::Write, command);
    exchange(port, header, declared, data, |found| is_echo(found, data)).map(|_| ())
}

fn is_echo(found: &[u8], data: &[u8]) -> bool {
    found.starts_with(data) || data.starts_with(found)
}

/// Światła w ruchu. Zgubionego polecenia nie powtarzamy, bo następna klatka
/// i tak przyniesie nowszy kolor. Zajmuje najwyżej jedną szczelinę radia.
/// Oddaje, czy urządzenie w tym czasie cokolwiek powiedziało.
pub fn stream(
    port: &mut dyn Port,
    command: Command,
    declared: u8,
    data: &[u8],
) -> Result<bool, Error> {
    let header = header(Kind::Write, command);
    let mut is_heard = forget(port)?;
    let start = Instant::now();
    port.send_output(&request(header, declared, data))?;
    while let Some(reply) = port.input(0, SLOT.saturating_sub(start.elapsed()))? {
        is_heard = true;
        // Mysz w ruchu odpowiada od razu i od razu przyjmie następne.
        let is_done = found(&reply, &header).is_some_and(|found| is_echo(found, data));
        if is_done && start.elapsed() <= PROMPT {
            return Ok(true);
        }
    }
    port.pause(SLOT.saturating_sub(start.elapsed()));
    Ok(is_heard)
}

/// Zero pojawia się na chwilę przy włączaniu, więc nie jest odczytem.
pub fn battery(port: &mut dyn Port) -> Result<Option<Battery>, Error> {
    let reply = ask(port, Command::Battery, &[])?;
    let &[percent, state, ..] = reply.as_slice() else {
        return Err(Error::UnexpectedReply);
    };
    Ok((1..=100).contains(&percent).then_some(Battery {
        percent,
        charging: match state {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        },
    }))
}

/// Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach. Każde
/// urządzenie ma własną kolej, żeby śpiąca mysz nie zatrzymywała stacji.
pub fn in_turn<T>(id: &str, action: impl FnOnce() -> T) -> T {
    static TURNS: LazyLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);
    let turn = TURNS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(id.to_ascii_lowercase())
        .or_default()
        .clone();
    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    action()
}

pub fn open(usb: &UsbInstance) -> Result<HidPort, Error> {
    place(usb.pid).open(usb)
}

pub fn talk<T>(
    usb: &UsbInstance,
    action: impl FnOnce(&mut dyn Port) -> Result<T, Error>,
) -> Result<T, Error> {
    // Otwieranie trwa do pół sekundy, więc animacja na nie nie czeka.
    let mut port = open(usb)?;
    in_turn(&usb.id, || {
        forget(&mut port)?;
        action(&mut port)
    })
}
