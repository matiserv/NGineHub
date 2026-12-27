//! Czyj jest punkt końcowy, którego opis konfiguracji nie wymienia. Windows nie
//! mówi tego nikomu, kto nie zapyta urządzenia, a my nie pytamy.
//!
//! Zostaje dowód przez wykluczenie: raport zawsze pasuje do opisu swojego
//! interfejsu, więc interfejs, do którego nie pasuje, nie jest właścicielem. Gdy
//! zostanie jeden, wiadomo, czyj to punkt. Dopóki zostaje więcej, treść
//! przepada i nigdy nie wraca. Interfejsów o takich samych raportach nie
//! odróżni więc żadne nagranie.
//!
//! Dowód wymaga, żeby znać wszystkich możliwych właścicieli. Jeden nieznany
//! wyklucza cały pomysł, a raport, który nie pasuje do nikogo, kończy go na
//! dobre.
//!
//! Kolejność punktów, ich numery i ruch na sąsiednich niczego nie przesądzają.
//! Dwa punkty jednego kierunku nie mogą jednak dostać tego samego interfejsu:
//! systemowe sterowniki HID używają po jednym na kierunek, więc to sprzeczność.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use super::descriptors::Interface;
use crate::privacy;

const SOUND: u8 = 1;
/// Stan urządzenia dźwiękowego: 2 bajty w UAC 1, a 6 w UAC 2 i 3. Reszta dźwięku
/// i MIDI nie używa punktów przerwaniowych w domyślnym ustawieniu.
const LONGEST_STATUS: usize = 8;
/// Raport klawiatury i jej diod w trybie BIOS, zawsze bez numeru.
const BOOT_KEYS: usize = 8;
const BOOT_LIGHTS: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Way {
    Output,
    Input,
    Feature,
}

/// Rozmiar jednego raportu w kolekcji najwyższego poziomu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Size {
    pub collection: usize,
    pub way: Way,
    /// Zero, gdy raport nie ma numeru.
    pub id: u8,
    /// Same pola, bez numeru.
    pub bits: u32,
}

/// Raporty z opisu HID. `None`, gdy opis jest uszkodzony albo niejasny.
pub(crate) fn sizes(descriptor: &[u8]) -> Option<Vec<Size>> {
    let mut found = BTreeMap::<(usize, Way, u8), u32>::new();
    // Rozmiar pola, ich liczba i numer raportu, które zapamiętuje Push.
    let mut now = [0u32; 3];
    let mut saved = Vec::new();
    let (mut collection, mut depth) = (0, 0u32);
    let mut rest = descriptor;
    while let Some((&prefix, data)) = rest.split_first() {
        if prefix == 0xfe {
            rest = data.get(2 + usize::from(*data.first()?)..)?;
            continue;
        }
        let size = [0, 1, 2, 4][usize::from(prefix & 3)];
        let (value, next) = data.split_at_checked(size)?;
        rest = next;
        let number = value.iter().rev().fold(0, |n, &b| n << 8 | u32::from(b));
        let way = match prefix & 0xfc {
            0x74 => {
                now[0] = number;
                continue;
            }
            0x94 => {
                now[1] = number;
                continue;
            }
            0x84 => {
                now[2] = number;
                continue;
            }
            0xa4 if saved.len() < 64 => {
                saved.push(now);
                continue;
            }
            0xb4 => {
                now = saved.pop()?;
                continue;
            }
            0xa0 => {
                collection += usize::from(depth == 0);
                depth += 1;
                continue;
            }
            0xc0 => {
                depth = depth.checked_sub(1)?;
                continue;
            }
            0x90 => Way::Output,
            0x80 => Way::Input,
            0xb0 => Way::Feature,
            _ => continue,
        };
        if depth == 0 {
            return None;
        }
        let id = u8::try_from(now[2]).ok()?;
        let bits = found.entry((collection, way, id)).or_default();
        *bits = bits.checked_add(now[0].checked_mul(now[1])?)?;
    }
    let size = |((collection, way, id), bits)| Size {
        collection,
        way,
        id,
        bits,
    };
    (depth == 0).then(|| found.into_iter().map(size).collect())
}

/// Wszystko, co interfejs HID może wysłać i przyjąć przez punkt końcowy: numer
/// raportu i jego długość na kablu.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reports {
    lengths: BTreeMap<(Way, u8), RangeInclusive<usize>>,
    is_numbered: bool,
}

impl Reports {
    /// `None`, gdy nie wiadomo, jak odróżnić jego raporty.
    fn of(descriptor: &[u8]) -> Option<Self> {
        privacy::collections(descriptor)?;
        let sizes = sizes(descriptor)?;
        let is_numbered = sizes.iter().any(|one| one.id != 0);
        if is_numbered && sizes.iter().any(|one| one.id == 0) {
            return None;
        }
        let length = |one: &Size| one.bits.div_ceil(8) as usize + usize::from(is_numbered);
        let mut lengths = BTreeMap::new();
        for one in &sizes {
            // Opis odtworzony przez Windows nie ma stałych bajtów z końca
            // raportu, więc prawdziwa długość bywa większa. Nigdy nie
            // przekracza najdłuższego raportu kolekcji, bo ten jest dokładny:
            // pilnuje tego `usb_capture`. Oryginał może na tym tylko stracić.
            let same = sizes
                .iter()
                .filter(|other| (other.collection, other.way) == (one.collection, one.way));
            let range = length(one)..=same.map(length).max()?;
            // Raport podzielony między kolekcje.
            if lengths.insert((one.way, one.id), range).is_some() {
                return None;
            }
        }
        Some(Self {
            lengths,
            is_numbered,
        })
    }

    fn has(&self, way: Way, data: &[u8]) -> bool {
        let id = match (self.is_numbered, data) {
            (true, [id, ..]) => *id,
            (true, []) => return false,
            (false, _) => 0,
        };
        let known = self.lengths.get(&(way, id));
        known.is_some_and(|lengths| lengths.contains(&data.len()))
    }
}

#[derive(Clone, Debug)]
enum Source {
    Hid(Reports, /* klawiatura w trybie BIOS */ bool),
    Sound,
}

/// Interfejs, który może mieć punkt końcowy spoza opisu.
#[derive(Clone, Debug)]
struct Candidate {
    number: u8,
    source: Source,
}

impl Candidate {
    fn may_own(&self, way: Way, data: &[u8]) -> bool {
        match &self.source {
            Source::Hid(reports, is_boot) => {
                let boot = match way {
                    Way::Input => BOOT_KEYS,
                    _ => BOOT_LIGHTS,
                };
                reports.has(way, data) || (*is_boot && data.len() == boot)
            }
            Source::Sound => way == Way::Input && data.len() <= LONGEST_STATUS,
        }
    }

    fn is_hid(&self) -> bool {
        matches!(self.source, Source::Hid(..))
    }
}

/// Punkty końcowe jednego kierunku.
#[derive(Default)]
struct Side {
    /// `None`, gdy nie znamy wszystkich możliwych właścicieli.
    candidates: Option<Vec<Candidate>>,
    /// Interfejsy HID bez punktu w tym kierunku, także te bez opisu.
    hid: Vec<u8>,
    /// Kto jeszcze może mieć ten punkt: bity to miejsca w `candidates`.
    /// Historia tylko zawęża.
    left: BTreeMap<u8, u32>,
    /// Coś nie pasowało do nikogo, więc opisy nie mówią prawdy.
    is_broken: bool,
}

impl Side {
    /// `candidates`, o ile wolno nim jeszcze cokolwiek dowodzić.
    fn known(&self) -> Option<&[Candidate]> {
        self.candidates.as_deref().filter(|_| !self.is_broken)
    }

    fn only(&self, left: u32) -> Option<&Candidate> {
        let at = left.trailing_zeros() as usize;
        (left.count_ones() == 1).then(|| self.known()?.get(at))?
    }

    /// Zawęża i zwraca tych, którzy zostali. `None`, gdy nie wolno zgadywać.
    fn narrow(&mut self, way: Way, endpoint: u8, data: Option<&[u8]>) -> Option<u32> {
        let candidates = self.known()?;
        let all = candidates.iter().enumerate();
        let fits = all.filter(|(_, one)| data.is_none_or(|data| one.may_own(way, data)));
        let fits = fits.fold(0, |mask, (at, _)| mask | 1 << at);
        let left = self.left.get(&endpoint).unwrap_or(&u32::MAX) & fits;
        let is_taken = self.only(left).is_some_and(Candidate::is_hid)
            && (self.left.iter()).any(|(other, mask)| *other != endpoint && *mask == left);
        self.is_broken = left == 0 || is_taken;
        self.left.insert(endpoint, left);
        (!self.is_broken).then_some(left)
    }
}

#[derive(Default)]
pub(super) struct Endpoints {
    interfaces: Vec<Interface>,
    /// Czy opis konfiguracji wymienia wszystkie interfejsy.
    is_complete: bool,
    /// Numer konfiguracji.
    value: Option<u8>,
    /// Nagranie opisuje kilka konfiguracji i nie wiadomo, która jest czynna.
    has_other: bool,
    /// `None`, gdy opis raportów jest, ale nie da się na nim polegać.
    reports: BTreeMap<u8, Option<Reports>>,
    /// Do urządzenia i do komputera.
    sides: [Side; 2],
    /// Punkty, których właściciel wyszedł z wykluczenia.
    matched: BTreeMap<u8, u8>,
}

/// Czyj jest pakiet z punktu, którego nie ma w opisie.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Owner {
    /// Został jeden. Podaje go `Endpoints::owner`.
    Sure,
    /// Treść ma przepaść. To mogło należeć do każdego z tych interfejsów HID.
    Unsure(Vec<u8>),
}

fn side(endpoint: u8) -> (usize, Way) {
    match endpoint & 0x80 {
        0 => (0, Way::Output),
        _ => (1, Way::Input),
    }
}

impl Endpoints {
    /// Opis konfiguracji z nagrania i interfejsy, które z niego wynikają.
    pub fn configure(&mut self, data: &[u8], interfaces: &[Interface]) {
        let (count, value) = (data.get(4), data.get(5).copied());
        self.has_other |= self.value.is_some() && self.value != value;
        self.value = value;
        self.is_complete = count.is_some_and(|n| usize::from(*n) == interfaces.len());
        self.interfaces = interfaces.to_vec();
        self.prepare();
    }

    /// Opis raportów z nagrania. `is_whole`, gdy na pewno jest cały.
    pub fn describe(&mut self, number: u8, descriptor: &[u8], is_whole: bool) {
        let reports = Reports::of(descriptor).filter(|_| is_whole);
        self.reports.insert(number, reports);
        self.prepare();
    }

    /// Raporty nie muszą już pasować do opisu, np. w trybie BIOS.
    pub fn give_up(&mut self) {
        for side in &mut self.sides {
            side.is_broken = true;
        }
    }

    /// Nowe opisy zaczynają wykluczanie od początku, ale sprzeczność zostaje.
    fn prepare(&mut self) {
        for (at, side) in self.sides.iter_mut().enumerate() {
            let has_own = |one: &&Interface| {
                let mut own = one.endpoints.iter();
                match one.is_hid() {
                    true => own.any(|end| usize::from(end >> 7) == at),
                    // Opis, który wymienia choć jeden, wymienia wszystkie.
                    false => own.next().is_some(),
                }
            };
            let open: Vec<_> = self.interfaces.iter().filter(|one| !has_own(one)).collect();
            let hid = open.iter().filter(|one| one.is_hid());
            side.hid = hid.map(|one| one.number).collect();
            side.left.clear();
            let candidate = |one: &&Interface| {
                let source = if one.is_hid() {
                    let reports = self.reports.get(&one.number)?.clone()?;
                    Source::Hid(reports, one.is_boot_keyboard)
                } else if one.class == SOUND {
                    Source::Sound
                } else {
                    return None;
                };
                Some(Candidate {
                    number: one.number,
                    source,
                })
            };
            let all: Option<Vec<_>> = open.iter().map(candidate).collect();
            let is_known = self.is_complete && !self.has_other;
            let fits = |all: &Vec<_>| is_known && all.len() <= u32::BITS as usize;
            side.candidates = all.filter(fits);
        }
    }

    /// Pakiet z punktu przerwaniowego, którego opis nie wymienia. `data` to
    /// `None`, gdy nagranie nie ma całej treści.
    pub fn see(&mut self, endpoint: u8, data: Option<&[u8]>) -> Owner {
        let (at, way) = side(endpoint);
        let side = &mut self.sides[at];
        let data = data.filter(|data| !data.is_empty());
        let Some(left) = side.narrow(way, endpoint, data) else {
            return Owner::Unsure(side.hid.clone());
        };
        if let Some(only) = side.only(left) {
            self.matched.insert(endpoint, only.number);
            return Owner::Sure;
        }
        let candidates = side.known().unwrap_or_default().iter().enumerate();
        let possible = candidates.filter(|(at, one)| left & 1 << at != 0 && one.is_hid());
        Owner::Unsure(possible.map(|(_, one)| one.number).collect())
    }

    /// Interfejs, który jako jedyny pasuje do wszystkiego, co przyszło.
    pub fn owner(&self, endpoint: u8) -> Option<u8> {
        let side = &self.sides[side(endpoint).0];
        let left = *side.left.get(&endpoint)?;
        side.only(left).map(|one| one.number)
    }

    /// Punkty, które mają wiersze pod tym interfejsem dzięki wykluczeniu.
    pub fn matched(&self, number: u8) -> impl Iterator<Item = u8> {
        let all = self.matched.iter();
        all.filter(move |(_, owner)| **owner == number)
            .map(|(endpoint, _)| *endpoint)
    }
}

#[cfg(test)]
mod tests;
