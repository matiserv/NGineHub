//! Które raporty HID należą wyłącznie do producenta. Czyta opis zgodnie
//! z „Device Class Definition for HID 1.11", rozdział 6.2.2.
//!
//! To nie jest pobłażliwy parser jądra. Opis z czymkolwiek, czego tu nie
//! rozumiemy, nie daje zgody na żaden raport.

use std::collections::BTreeMap;

/// Tyle podaje najwyżej jądro. Dłuższy opis byłby urwany.
pub const LONGEST: usize = 16 << 10;
/// Największy raport, jaki przyjmuje jądro, w bitach.
const LARGEST: u32 = 16 << 13;
const DEEPEST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Input,
    Output,
    Feature,
}

#[derive(Clone, Copy, Debug)]
struct Report {
    bits: u32,
    /// Każde pole ma stronę producenta.
    fields: bool,
    /// Tak samo każda kolekcja, w której leży.
    collections: bool,
}

#[derive(Debug)]
pub struct Reports {
    list: BTreeMap<(Kind, u8), Report>,
    numbered: bool,
}

/// Co wolno zatrzymać z wejścia jednego interfejsu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Inputs {
    #[default]
    LengthOnly,
    /// Jedyny raport interfejsu, bez numeru, o tej długości.
    Single(usize),
    /// Numer raportu i długość razem z nim.
    Numbered(Vec<(u8, usize)>),
}

impl Inputs {
    /// `length` to długość z urządzenia. Kilka raportów w jednym transferze,
    /// urwany albo dłuższy raport nie pasuje do opisu.
    pub fn allow(&self, data: &[u8], length: usize) -> bool {
        data.len() == length
            && match self {
                Self::LengthOnly => false,
                Self::Single(expected) => length == *expected,
                Self::Numbered(list) => {
                    data.first().is_some_and(|&id| list.contains(&(id, length)))
                }
            }
    }
}

impl Reports {
    /// `boot`: interfejs klawiatury albo myszy rozruchowej. Może przejść na
    /// prosty format, którego opis nie wymienia.
    pub fn inputs(&self, boot: bool) -> Inputs {
        let inputs = || {
            self.list
                .iter()
                .filter(|((kind, _), _)| *kind == Kind::Input)
        };
        if boot || inputs().next().is_none() {
            return Inputs::LengthOnly;
        }
        let length = |report: &Report| report.bits.div_ceil(8) as usize;
        if !self.numbered {
            // Bez numerów jest tylko jeden raport wejściowy, o numerze zero.
            return match inputs().next() {
                Some((_, report)) if report.fields && report.collections && report.bits > 0 => {
                    Inputs::Single(length(report))
                }
                _ => Inputs::LengthOnly,
            };
        }
        if inputs().any(|(&(_, id), _)| id == 0) {
            return Inputs::LengthOnly;
        }
        // Numer użyty też dla zwykłego wyjścia albo ustawienia budzi
        // wątpliwość, więc patrzymy na wszystkie rodzaje raportów.
        let clean = |id: u8| {
            let same = self.list.iter().filter(|((_, other), _)| *other == id);
            same.fold(true, |clean, (_, report)| {
                clean && report.fields && report.collections
            })
        };
        let list: Vec<_> = inputs()
            .filter(|((_, id), report)| report.bits > 0 && clean(*id))
            .map(|((_, id), report)| (*id, 1 + length(report)))
            .collect();
        match list.is_empty() {
            true => Inputs::LengthOnly,
            false => Inputs::Numbered(list),
        }
    }

    /// Raport ustawień przychodzi wyłącznie w odpowiedzi na pytanie, więc
    /// kolekcja nie ma znaczenia. Razer trzyma cały protokół w kolekcji myszy.
    pub fn is_vendor_feature(&self, id: u8) -> bool {
        self.list
            .get(&(Kind::Feature, id))
            .is_some_and(|report| report.fields && report.bits > 0)
    }

    /// `None`, gdy opis jest urwany, sprzeczny albo ma nieznany element.
    pub fn parse(descriptor: &[u8]) -> Option<Self> {
        if descriptor.is_empty() || descriptor.len() > LONGEST {
            return None;
        }
        let mut parser = Parser::default();
        let mut rest = descriptor;
        while let Some((&prefix, tail)) = rest.split_first() {
            // Długi element (0xFE) nie ma żadnego zdefiniowanego znaczenia.
            // Dla parsera to nieznany element ogólny.
            let size = [0, 1, 2, 4][usize::from(prefix & 3)];
            let (data, tail) = tail.split_at_checked(size)?;
            let mut value = [0; 4];
            value[..size].copy_from_slice(data);
            parser.item(prefix >> 2, u32::from_le_bytes(value), size)?;
            rest = tail;
        }
        parser.finish()
    }
}

#[derive(Clone, Copy, Default)]
struct Global {
    /// Zero to strona nieustawiona, więc nie jest stroną producenta.
    page: u16,
    size: u32,
    count: u32,
    id: u8,
}

/// Funkcja podana przed polem albo kolekcją.
#[derive(Clone, Copy)]
struct Usage {
    /// Strona obowiązująca przy funkcji albo zapisana w niej samej.
    page: u16,
    /// Krótka funkcja. Jądro łączy ją ze stroną dopiero przy polu, a starsze
    /// parsery od razu. Zgadzamy się tylko, gdy obie są producenta.
    short: bool,
}

#[derive(Default)]
struct Parser {
    global: Global,
    saved: Vec<Global>,
    usages: Vec<Usage>,
    /// Dla każdej otwartej kolekcji: czy należy do producenta.
    collections: Vec<bool>,
    list: BTreeMap<(Kind, u8), Report>,
    numbered: bool,
}

fn is_vendor(page: u16) -> bool {
    page >= 0xff00
}

impl Parser {
    /// `code` to rodzaj i numer elementu bez dwóch bitów długości.
    fn item(&mut self, code: u8, value: u32, size: usize) -> Option<()> {
        const MAIN: u8 = 0;
        const GLOBAL: u8 = 1;
        const LOCAL: u8 = 2;
        let (kind, tag) = (code & 3, code >> 2);
        match (kind, tag) {
            (MAIN, 0x8) => self.field(Kind::Input, value)?,
            (MAIN, 0x9) => self.field(Kind::Output, value)?,
            (MAIN, 0xb) => self.field(Kind::Feature, value)?,
            (MAIN, 0xa) => {
                if self.collections.len() == DEEPEST {
                    return None;
                }
                let vendor = self.is_own(false).unwrap_or_default();
                self.collections.push(vendor);
                self.usages.clear();
            }
            (MAIN, 0xc) => {
                self.collections.pop()?;
                self.usages.clear();
            }
            // Kanał uwierzytelniający nie dostaje uprawnień do treści.
            (GLOBAL, 0x0) => {
                self.global.page = u16::try_from(value).ok().filter(|&page| page != 0xf1d0)?
            }
            // Zakresy i jednostki nie wpływają na numer ani długość.
            (GLOBAL, 0x1..=0x6) => {}
            (GLOBAL, 0x7) => self.global.size = value,
            (GLOBAL, 0x8) => {
                self.global.id = u8::try_from(value).ok().filter(|&id| id != 0)?;
                self.numbered = true;
            }
            (GLOBAL, 0x9) => self.global.count = value,
            (GLOBAL, 0xa) if size == 0 && self.saved.len() < DEEPEST => {
                self.saved.push(self.global);
            }
            (GLOBAL, 0xb) if size == 0 => self.global = self.saved.pop()?,
            (LOCAL, 0x0..=0x2) => {
                let short = size < 4;
                let page = match short {
                    true => self.global.page,
                    false => (value >> 16) as u16,
                };
                if page == 0xf1d0 {
                    return None;
                }
                self.usages.push(Usage { page, short });
            }
            // Opisy i teksty pól oraz ograniczniki funkcji zamiennych.
            (LOCAL, 0x3..=0x5 | 0x7..=0xa) => {}
            _ => return None,
        }
        Some(())
    }

    /// Czy pole albo kolekcja jest producenta. `None`: samo wypełnienie bez
    /// znaczenia.
    fn is_own(&self, constant: bool) -> Option<bool> {
        let here = is_vendor(self.global.page);
        if self.usages.is_empty() {
            return (!constant).then_some(here);
        }
        let own = |usage: &Usage| is_vendor(usage.page) && (!usage.short || here);
        Some(self.usages.iter().all(own))
    }

    fn field(&mut self, kind: Kind, flags: u32) -> Option<()> {
        const CONSTANT: u32 = 1;
        if self.collections.is_empty() {
            return None;
        }
        let own = self.is_own(flags & CONSTANT != 0).unwrap_or(true);
        let inside = self.collections.iter().all(|&vendor| vendor);
        let bits = self.global.size.checked_mul(self.global.count)?;
        let report = self.list.entry((kind, self.global.id)).or_insert(Report {
            bits: 0,
            fields: true,
            collections: true,
        });
        report.bits = report
            .bits
            .checked_add(bits)
            .filter(|&all| all <= LARGEST)?;
        report.fields &= own;
        report.collections &= inside;
        self.usages.clear();
        Some(())
    }

    fn finish(self) -> Option<Reports> {
        (self.collections.is_empty() && self.saved.is_empty()).then_some(Reports {
            list: self.list,
            numbered: self.numbered,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Mysz, klawisze i multimedia obok HID++ na jednym endpoincie, jak
    /// w przewodowych myszach Logitech.
    pub const MIXED: &[u8] = &[
        0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19,
        0x01, 0x29, 0x10, 0x15, 0x00, 0x25, 0x01, 0x95, 0x10, 0x75, 0x01, 0x81, 0x02, 0x05, 0x01,
        0x09, 0x30, 0x09, 0x31, 0x16, 0x01, 0x80, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x02, 0x81,
        0x06, 0xc0, 0xc0, //
        0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 0x02, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15,
        0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x19, 0x00, 0x29, 0xa4, 0x26, 0xa4,
        0x00, 0x75, 0x08, 0x95, 0x06, 0x81, 0x00, 0xc0, //
        0x05, 0x0c, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x03, 0x19, 0x01, 0x2a, 0xff, 0x02, 0x26, 0xff,
        0x02, 0x75, 0x10, 0x95, 0x02, 0x81, 0x00, 0xc0, //
        0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x10, 0x75, 0x08, 0x95, 0x06, 0x15, 0x00,
        0x26, 0xff, 0x00, 0x09, 0x01, 0x81, 0x00, 0x09, 0x01, 0x91, 0x00, 0xc0, //
        0x06, 0x00, 0xff, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x11, 0x75, 0x08, 0x95, 0x13, 0x15, 0x00,
        0x26, 0xff, 0x00, 0x09, 0x02, 0x81, 0x00, 0x09, 0x02, 0x91, 0x00, 0xc0,
    ];

    /// Kanał VIA: jeden raport bez numeru.
    pub const SINGLE: &[u8] = &[
        0x06, 0x60, 0xff, 0x09, 0x61, 0xa1, 0x01, 0x09, 0x62, 0x15, 0x00, 0x26, 0xff, 0x00, 0x95,
        0x20, 0x75, 0x08, 0x81, 0x02, 0x09, 0x63, 0x95, 0x20, 0x91, 0x02, 0xc0,
    ];

    pub const BOOT_KEYBOARD: &[u8] = &[
        0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25,
        0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x06,
        0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00, 0xc0,
    ];

    /// Raport ustawień producenta w kolekcji myszy, jak w urządzeniach Razer.
    pub const VENDOR_FEATURE_IN_MOUSE: &[u8] = &[
        0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29,
        0x05, 0x15, 0x00, 0x25, 0x01, 0x95, 0x08, 0x75, 0x01, 0x81, 0x02, 0x05, 0x01, 0x09, 0x30,
        0x09, 0x31, 0x75, 0x10, 0x95, 0x02, 0x81, 0x06, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x02, 0x15,
        0x00, 0x25, 0x01, 0x75, 0x08, 0x95, 0x5a, 0xb1, 0x01, 0xc0,
    ];

    fn inputs(descriptor: &[u8]) -> Inputs {
        Reports::parse(descriptor).unwrap().inputs(false)
    }

    /// Kolekcja producenta z raportem o danym numerze i zawartości.
    fn vendor(id: u8, inside: &[u8]) -> Vec<u8> {
        let mut data = vec![0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, id];
        data.extend([0x75, 0x08, 0x95, 0x03]);
        data.extend(inside);
        data.push(0xc0);
        data
    }

    #[test]
    fn only_vendor_numbers_pass_on_an_endpoint_shared_with_mouse_and_keys() {
        let rule = inputs(MIXED);
        assert_eq!(rule, Inputs::Numbered(vec![(0x10, 7), (0x11, 20)]));
        let report = |id: u8, length: usize| {
            let mut data = vec![0; length];
            data[0] = id;
            data
        };
        assert!(rule.allow(&report(0x10, 7), 7) && rule.allow(&report(0x11, 20), 20));
        for (id, length) in [(1, 7), (2, 8), (3, 5), (0, 7), (0x12, 20)] {
            assert!(!rule.allow(&report(id, length), length), "{id:02x}");
        }
    }

    #[test]
    fn a_transfer_that_does_not_match_its_report_is_refused() {
        let rule = inputs(MIXED);
        let two = [[0x10, 0, 0, 0, 0, 0, 0], [0x02, 0, 0, 4, 0, 0, 0]].concat();
        assert!(!rule.allow(&two, two.len()));
        assert!(!rule.allow(&[0x10; 6], 6) && !rule.allow(&[0x10; 8], 8));
        // Jądro zatrzymało mniej, niż przyszło.
        assert!(!rule.allow(&[0x10; 7], 20));
        assert!(!rule.allow(&[], 0));
    }

    #[test]
    fn a_single_unnumbered_report_passes_only_when_it_is_all_vendor() {
        let rule = inputs(SINGLE);
        assert_eq!(rule, Inputs::Single(32));
        assert!(rule.allow(&[7; 32], 32) && !rule.allow(&[7; 33], 33));
        assert_eq!(inputs(BOOT_KEYBOARD), Inputs::LengthOnly);
        // Klawisz dopisany do kolekcji producenta.
        let mut mixed = SINGLE[..SINGLE.len() - 1].to_vec();
        mixed.extend([0x05, 0x07, 0x09, 0x04, 0x95, 0x01, 0x81, 0x02, 0xc0]);
        assert_eq!(inputs(&mixed), Inputs::LengthOnly);
        // Wypełnienie bez funkcji nic nie znaczy, a z funkcją już tak.
        let mut padded = SINGLE[..SINGLE.len() - 1].to_vec();
        padded.extend([0x05, 0x07, 0x95, 0x01, 0x81, 0x03, 0xc0]);
        assert_eq!(inputs(&padded), Inputs::Single(33));
        let mut named = SINGLE[..SINGLE.len() - 1].to_vec();
        named.extend([0x05, 0x07, 0x09, 0x04, 0x95, 0x01, 0x81, 0x03, 0xc0]);
        assert_eq!(inputs(&named), Inputs::LengthOnly);
    }

    #[test]
    fn one_unnumbered_report_beside_numbered_ones_closes_the_endpoint() {
        let own = vendor(5, &[0x09, 0x01, 0x81, 0x02]);
        assert_eq!(inputs(&own), Inputs::Numbered(vec![(5, 4)]));
        for both in [
            [SINGLE, &own].concat(),
            // `Pop` przywraca stan sprzed nadania numeru.
            [&[0xa4], &own[..], &[0xb4], SINGLE].concat(),
        ] {
            assert_eq!(inputs(&both), Inputs::LengthOnly);
        }
    }

    #[test]
    fn a_number_shared_with_a_standard_collection_is_refused() {
        let own = vendor(5, &[0x09, 0x01, 0x81, 0x02]);
        let other = vendor(6, &[0x09, 0x01, 0x81, 0x02]);
        for kind in [0x81, 0x91, 0xb1] {
            let standard = [
                0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 5, 0x05, 0x07, 0x09, 0x04, 0x75, 8, 0x95,
                1, kind, 2, 0xc0,
            ];
            let rule = inputs(&[&own[..], &other, &standard].concat());
            assert_eq!(rule, Inputs::Numbered(vec![(6, 4)]));
        }
        // Pole producenta w kolekcji myszy.
        let hidden = [
            0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x85, 7, 0x06, 0, 0xff, 0x09, 1, 0x75, 8, 0x95, 1,
            0x81, 2, 0xc0,
        ];
        assert_eq!(inputs(&hidden), Inputs::LengthOnly);
        // Zwykła kolekcja wewnątrz kolekcji producenta.
        let nested = vendor(
            8,
            &[
                0x05, 0x01, 0x09, 0x06, 0xa1, 0x02, 0x06, 0, 0xff, 0x09, 1, 0x81, 2, 0xc0,
            ],
        );
        assert_eq!(inputs(&nested), Inputs::LengthOnly);
    }

    #[test]
    fn long_usages_carry_their_own_page() {
        let keyboard = vendor(5, &[0x0b, 0x04, 0x00, 0x07, 0x00, 0x81, 0x02]);
        assert_eq!(inputs(&keyboard), Inputs::LengthOnly);
        let range = vendor(5, &[0x1b, 0, 0, 7, 0, 0x2b, 0xff, 0, 7, 0, 0x81, 0x00]);
        assert_eq!(inputs(&range), Inputs::LengthOnly);
        // Funkcja producenta mimo zwykłej strony ogólnej.
        let own = vendor(5, &[0x05, 0x07, 0x0b, 0x04, 0x00, 0x00, 0xff, 0x81, 0x02]);
        assert_eq!(inputs(&own), Inputs::Numbered(vec![(5, 4)]));
        let mixed = vendor(5, &[0x0b, 4, 0, 0, 0xff, 0x0b, 4, 0, 7, 0, 0x81, 0x02]);
        assert_eq!(inputs(&mixed), Inputs::LengthOnly);
    }

    #[test]
    fn a_page_that_changes_between_the_usage_and_the_field_is_doubtful() {
        for inside in [
            &[0x09, 0x04, 0x05, 0x07, 0x81, 0x02][..],
            &[0x05, 0x07, 0x09, 0x04, 0x06, 0x00, 0xff, 0x81, 0x02],
        ] {
            assert_eq!(inputs(&vendor(5, inside)), Inputs::LengthOnly);
        }
    }

    #[test]
    fn push_and_pop_restore_the_page_and_the_number() {
        // Strona klawiatury wraca po `Pop`.
        let sneaky = vendor(
            5,
            &[
                0x05, 0x07, 0xa4, 0x06, 0, 0xff, 0x09, 1, 0x81, 2, 0xb4, 0x09, 4, 0x81, 2,
            ],
        );
        assert_eq!(inputs(&sneaky), Inputs::LengthOnly);
        // Numer wraca razem ze stroną: drugie pole należy do raportu 5.
        let number = vendor(
            5,
            &[0xa4, 0x85, 6, 0x09, 1, 0x81, 2, 0xb4, 0x09, 1, 0x81, 2],
        );
        assert_eq!(inputs(&number), Inputs::Numbered(vec![(5, 4), (6, 4)]));
        assert!(Reports::parse(&vendor(5, &[0xb4])).is_none());
        assert!(Reports::parse(&vendor(5, &[0xa4])).is_none());
    }

    #[test]
    fn every_cut_of_a_descriptor_is_refused_or_loses_nothing_private() {
        for whole in [MIXED, SINGLE, BOOT_KEYBOARD, VENDOR_FEATURE_IN_MOUSE] {
            for end in 0..whole.len() {
                let Some(reports) = Reports::parse(&whole[..end]) else {
                    continue;
                };
                // Cięcie między kolekcjami jest nie do odróżnienia od całości.
                // Nie może jednak pozwolić na coś, czego całość zabrania.
                let full = inputs(whole);
                match (reports.inputs(false), full) {
                    (Inputs::LengthOnly, _) => {}
                    (Inputs::Numbered(part), Inputs::Numbered(full)) => {
                        assert!(part.iter().all(|report| full.contains(report)));
                    }
                    other => panic!("{other:?}"),
                }
            }
        }
    }

    #[test]
    fn unknown_or_impossible_items_are_refused() {
        for bad in [
            &[][..],
            &[0xfe, 2, 0x10, 0, 0],
            &[0x00],
            &[0xc0],
            &[0x81, 0x02],
            &[0xc4, 1],
            &[0x85, 0, 0xc0],
            &[0x07, 0, 0, 1, 0],
        ] {
            assert!(Reports::parse(bad).is_none(), "{bad:02x?}");
        }
        assert!(Reports::parse(&vendor(5, &[0x85, 0, 0x81, 2])).is_none());
        assert!(Reports::parse(&vendor(5, &[0x86, 0, 1, 0x81, 2])).is_none());
        let huge = vendor(5, &[0x77, 255, 255, 255, 255, 0x97, 2, 0, 0, 0, 0x81, 2]);
        assert!(Reports::parse(&huge).is_none());
        let deep = [&[0xa1, 1].repeat(70)[..], &[0xc0].repeat(70)].concat();
        assert!(Reports::parse(&deep).is_none());
        assert!(Reports::parse(&vec![0x05; LONGEST + 1]).is_none());
    }

    #[test]
    fn a_boot_interface_never_keeps_input_even_with_a_vendor_number() {
        let reports = Reports::parse(MIXED).unwrap();
        assert_eq!(reports.inputs(true), Inputs::LengthOnly);
        let reports = Reports::parse(SINGLE).unwrap();
        assert_eq!(reports.inputs(true), Inputs::LengthOnly);
    }

    #[test]
    fn a_vendor_feature_counts_even_inside_the_mouse_collection() {
        let reports = Reports::parse(VENDOR_FEATURE_IN_MOUSE).unwrap();
        assert!(reports.is_vendor_feature(0) && !reports.is_vendor_feature(1));
        assert_eq!(reports.inputs(false), Inputs::LengthOnly);
        let standard = [
            0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x09, 0x04, 0x75, 8, 0x95, 1, 0xb1, 2, 0x06, 0,
            0xff, 0x09, 1, 0xb1, 2, 0xc0,
        ];
        let reports = Reports::parse(&standard).unwrap();
        assert!(!reports.is_vendor_feature(0));
        assert!(!Reports::parse(MIXED).unwrap().is_vendor_feature(0x10));
    }
}
