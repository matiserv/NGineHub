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
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Interface {
    pub number: u8,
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

/// Interfejsy z pełnego opisu konfiguracji. `None`, gdy to tylko jego początek.
pub(super) fn interfaces(data: &[u8]) -> Option<Vec<Interface>> {
    let whole = usize::from(Order::Little.u16(data, 2)?);
    if data[..2] != [9, 2] || data.len() < whole {
        return None;
    }
    let mut found: Vec<Interface> = Vec::new();
    let mut current = None;
    let mut rest = data;
    while let [length, kind, ..] = *rest {
        let Some((item, next)) = rest.split_at_checked(length.into()) else {
            break;
        };
        match (kind, item) {
            (_, []) => break,
            (4, &[_, _, number, _, _, class, subclass, protocol, ..]) => {
                let known = found.iter().position(|one| one.number == number);
                if known.is_none() && found.len() == MAX_INTERFACES {
                    return None;
                }
                current = Some(known.unwrap_or_else(|| {
                    found.push(Interface {
                        number,
                        class,
                        is_boot_keyboard: (class, subclass, protocol) == (HID, 1, 1),
                        is_boot_mouse: (class, subclass, protocol) == (HID, 1, 2),
                        endpoints: Vec::new(),
                    });
                    found.len() - 1
                }));
            }
            (5, &[_, _, endpoint, ..]) => {
                if let Some(at) = current {
                    found[at].endpoints.push(endpoint);
                }
            }
            _ => {}
        }
        rest = next;
    }
    Some(found)
}
