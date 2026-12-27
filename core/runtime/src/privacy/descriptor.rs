//! Opis raportów HID: które numery należą tylko do producenta, a w których mogą
//! stać klawisze, przyciski albo ruch.
//!
//! Zasada doboru raportów jest z PeriHub (MIT,
//! `usb_record/perihub-LICENSE.txt`): zostają numery zadeklarowane wyłącznie
//! w kolekcjach producenta.

use std::collections::BTreeSet;

use super::{Inputs, Spot};

/// Od tej strony HID zaczynają się kolekcje producenta.
const VENDOR_PAGES: u32 = 0xff00;
/// Kody klawiszy.
const KEYS_PAGE: u32 = 0x07;
/// Prawdziwe urządzenia mają ich kilka. Opis z większą liczbą służyłby tylko
/// temu, żeby każdy pakiet liczyć od nowa.
const MAX_COLLECTIONS: usize = 128;

/// Kolekcja najwyższego poziomu i numery jej raportów.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Collection {
    /// Strona HID i funkcja.
    usage: (u16, u16),
    is_vendor: bool,
    reports: BTreeSet<u8>,
    /// Output i Feature nie dowodzą, że taki sam numer jest wejściem.
    inputs: BTreeSet<u8>,
    pub(crate) security_key: bool,
    /// Raporty wejściowe, w których stoją klawisze, przyciski albo ruch.
    of_user: BTreeSet<u8>,
    /// Te z nich, w których są kody klawiszy.
    of_keys: BTreeSet<u8>,
}

impl Collection {
    /// Kolekcja, którą opisał system.
    #[cfg(windows)]
    pub fn new(
        usage: (u16, u16),
        reports: BTreeSet<u8>,
        inputs: impl Iterator<Item = (u8, u16)> + Clone,
    ) -> Self {
        let pages = |is_wanted: fn(u32) -> bool| {
            let fields = inputs.clone();
            let wanted = fields.filter(move |(_, page)| is_wanted(u32::from(*page)));
            wanted.map(|(id, _)| id).collect()
        };
        Self {
            usage,
            is_vendor: u32::from(usage.0) >= VENDOR_PAGES,
            reports,
            inputs: pages(|_| true),
            security_key: usage.0 == 0xf1d0,
            of_user: pages(|page| page < VENDOR_PAGES),
            of_keys: pages(|page| page == KEYS_PAGE),
        }
    }
}

/// Klawiatura, blok numeryczny albo sama strona klawiszy.
fn is_keyboard((page, usage): (u16, u16)) -> bool {
    u32::from(page) == KEYS_PAGE || (page == 0x01 && matches!(usage, 0x06 | 0x07))
}

/// Numery raportów, które należą do klawiatury, w obie strony. Zero, gdy raporty
/// nie mają numeru.
fn keys(collections: &[Collection]) -> BTreeSet<u8> {
    let of_keys = collections.iter().map(|one| match is_keyboard(one.usage) {
        true => &one.reports,
        false => &one.of_keys,
    });
    of_keys.flatten().copied().collect()
}

/// `None`, gdy opis jest pusty, ucięty, ma niezamknięte kolekcje albo zbyt dużo.
pub(crate) fn collections(descriptor: &[u8]) -> Option<Vec<Collection>> {
    let mut found: Vec<Collection> = Vec::new();
    // Strona i numer raportu, które zapamiętują Push i Pop.
    let (mut page, mut id) = (0u32, 0u8);
    let mut saved = Vec::new();
    // Najniższa strona wśród funkcji bieżącego pola. Gdy coś jest niejasne,
    // kolekcja nie jest producenta.
    let mut lowest: Option<u32> = None;
    let mut has_keys = false;
    let mut security_key = false;
    let mut usage = None;
    let mut depth = 0u32;
    let mut rest = descriptor;
    while let Some((&prefix, data)) = rest.split_first() {
        if prefix == 0xfe {
            // Długi element: rozmiar jest w następnym bajcie.
            let size = usize::from(*data.first()?);
            rest = data.get(2 + size..)?;
            continue;
        }
        let size = [0, 1, 2, 4][usize::from(prefix & 3)];
        let (value, next) = data.split_at_checked(size)?;
        rest = next;
        let number = value.iter().rev().fold(0, |n, &b| n << 8 | u32::from(b));
        let lower = |lowest: Option<u32>, page| Some(lowest.map_or(page, |old| old.min(page)));
        match prefix & 0xfc {
            // Input, Output, Feature
            kind @ (0x80 | 0x90 | 0xb0) => {
                if let Some(top) = found.last_mut().filter(|_| depth > 0) {
                    top.reports.insert(id);
                    let is_padding = number & 1 != 0;
                    if kind == 0x80 && !is_padding {
                        top.inputs.insert(id);
                    }
                    let is_vendor = lower(lowest, page) >= Some(VENDOR_PAGES);
                    if kind == 0x80 && !is_padding && !is_vendor {
                        top.of_user.insert(id);
                    }
                    if kind == 0x80 && !is_padding && (has_keys || page == KEYS_PAGE) {
                        top.of_keys.insert(id);
                    }
                }
                (lowest, usage, has_keys) = (None, None, false);
            }
            0xa0 => {
                if depth == 0 {
                    if found.len() == MAX_COLLECTIONS {
                        return None;
                    }
                    found.push(Collection {
                        usage: usage.unwrap_or((page as u16, 0)),
                        is_vendor: lower(lowest, page) >= Some(VENDOR_PAGES),
                        reports: BTreeSet::new(),
                        inputs: BTreeSet::new(),
                        security_key: false,
                        of_user: BTreeSet::new(),
                        of_keys: BTreeSet::new(),
                    });
                }
                depth += 1;
                (lowest, usage, has_keys) = (None, None, false);
            }
            0xc0 => {
                depth = depth.checked_sub(1)?;
                (lowest, usage, has_keys) = (None, None, false);
            }
            0x04 => {
                page = u16::try_from(number).ok()?.into();
                security_key |= page == 0xf1d0;
            }
            0x84 => id = u8::try_from(number).ok().filter(|&id| id != 0)?,
            0xa4 if saved.len() < 64 => saved.push((page, id)),
            0xa4 => return None,
            0xb4 => (page, id) = saved.pop()?,
            // Usage i jego zakres. Cztery bajty podają także stronę.
            kind @ (0x08 | 0x18 | 0x28) => {
                let page = if size == 4 { number >> 16 } else { page };
                security_key |= page == 0xf1d0;
                lowest = lower(lowest, page);
                has_keys |= page == KEYS_PAGE;
                if kind == 0x08 {
                    usage = Some((page as u16, number as u16));
                }
            }
            _ => {}
        }
    }
    if depth != 0 || !saved.is_empty() || found.is_empty() {
        return None;
    }
    // Nawet jedna funkcja FIDO wyklucza cały wspólny kanał.
    for collection in &mut found {
        collection.security_key = security_key;
    }
    Some(found)
}

/// Które raporty wejściowe mogą być odpowiedzią na polecenie.
fn inputs(collections: &[Collection]) -> Inputs {
    let mut private: BTreeSet<u8> = BTreeSet::new();
    for one in collections {
        private.extend(if one.is_vendor {
            &one.of_user
        } else {
            &one.reports
        });
    }
    let all = collections.iter().flat_map(|one| &one.inputs);
    let known: BTreeSet<u8> = all.copied().filter(|id| !private.contains(id)).collect();
    if !are_numbered(collections) {
        let is_vendor = collections.iter().all(|one| one.is_vendor);
        return if is_vendor && private.is_empty() && !known.is_empty() {
            Inputs::Vendor
        } else {
            Inputs::User
        };
    }
    // Raport bez numeru obok numerowanych: nic nie odróżnia klawisza od
    // odpowiedzi.
    if private.contains(&0) || known.contains(&0) || known.is_empty() {
        Inputs::User
    } else {
        Inputs::Numbers(known)
    }
}

/// Miejsce o tych kolekcjach. Bez opisu wszystko, co przyjdzie, jest wejściem.
pub(crate) fn spot(interface: Option<u8>, collections: Option<&[Collection]>) -> Spot {
    Spot {
        interface,
        usages: collections
            .map(|all| all.iter().map(|one| one.usage).collect())
            .unwrap_or_default(),
        inputs: collections.map_or(Inputs::Unknown, inputs),
        keys: collections.map(keys),
    }
}

/// Czy raporty interfejsu zaczynają się od numeru.
pub(crate) fn are_numbered(collections: &[Collection]) -> bool {
    let mut reports = collections.iter().flat_map(|one| &one.reports);
    reports.any(|&id| id != 0)
}
