//! Opisy USB: czyj jest pakiet i do którego interfejsu należy. Opis raportów
//! HID czyta `privacy::descriptor`.

use super::frames::Order;

const HID: u8 = 3;
const VENDOR: u8 = 0xff;
/// Tyle nie ma żadne urządzenie, a każdy interfejs kosztuje przy każdej zmianie
/// opisu.
const MAX_INTERFACES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    pub model: (u16, u16),
    pub release: u16,
    /// Numer tekstu z numerem seryjnym. Zero, gdy go nie ma.
    pub serial: u8,
    pub configurations: u8,
}

pub(super) fn identity(data: &[u8]) -> Option<Identity> {
    if data.len() < 18 || data[..2] != [18, 1] {
        return None;
    }
    let number = |at| Order::Little.u16(data, at);
    Some(Identity {
        model: (number(8)?, number(10)?),
        release: number(12)?,
        serial: data[16],
        configurations: data[17],
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Interface {
    pub number: u8,
    pub alternate: u8,
    pub report_length: Option<usize>,
    pub class: u8,
    /// Klawiatura, której raport nie ma numeru i zawiera wpisywany tekst.
    pub is_boot_keyboard: bool,
    pub is_boot_mouse: bool,
    pub endpoints: Vec<u8>,
}

impl Interface {
    pub fn is_hid(&self) -> bool {
        self.class == HID
    }

    /// Pendrive, karta sieciowa i dźwięk tego samego urządzenia to nie rozmowa
    /// o ustawieniach.
    pub fn may_be_kept(&self) -> bool {
        matches!(self.class, HID | VENDOR)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Configuration {
    pub header: [u8; 9],
    pub interfaces: Vec<Interface>,
}

/// Zachowaj osobno ustawienia alternatywne. Odczyt nie uaktywnia konfiguracji.
pub(super) fn configuration(data: &[u8]) -> Option<Configuration> {
    let whole = usize::from(Order::Little.u16(data, 2)?);
    if data[..2] != [9, 2] || data.len() != whole || whole < 9 || data[5] == 0 {
        return None;
    }
    let mut found: Vec<Interface> = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let [length, kind, ..] = *rest else {
            return None;
        };
        let (item, next) = rest.split_at_checked(length.into())?;
        match (kind, item) {
            (_, [] | [_]) => return None,
            (4, &[_, _, number, alternate, _, class, subclass, protocol, ..]) => {
                if found.len() == MAX_INTERFACES
                    || found
                        .iter()
                        .any(|one| (one.number, one.alternate) == (number, alternate))
                {
                    return None;
                }
                found.push(Interface {
                    number,
                    alternate,
                    report_length: None,
                    class,
                    is_boot_keyboard: (class, subclass, protocol) == (HID, 1, 1),
                    is_boot_mouse: (class, subclass, protocol) == (HID, 1, 2),
                    endpoints: Vec::new(),
                });
            }
            (5, &[_, _, endpoint, ..]) => {
                let endpoints = &mut found.last_mut()?.endpoints;
                if endpoints.len() >= 30 || endpoints.contains(&endpoint) {
                    return None;
                }
                endpoints.push(endpoint);
            }
            (0x21, _) if found.last().is_some_and(Interface::is_hid) => {
                let one = found.last_mut()?;
                let count = usize::from(*item.get(5)?);
                let items = item.get(6..6 + 3 * count)?;
                for descriptor in items
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|item| item[0] == 0x22)
                {
                    let length = usize::from(Order::Little.u16(descriptor, 1)?);
                    if one.report_length.replace(length).is_some() {
                        return None;
                    }
                }
            }
            (4 | 5, _) => return None,
            _ => {}
        }
        rest = next;
    }
    Some(Configuration {
        header: data[..9].try_into().ok()?,
        interfaces: found,
    })
}
