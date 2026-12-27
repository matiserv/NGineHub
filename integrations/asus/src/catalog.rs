//! Myszy, klawiatury i słuchawki ASUS, ROG i TUF Gaming. Nazwy i numery pochodzą
//! z Gear Link i z otwartych projektów wymienionych w docs/review-asus.md.
//!
//! Numerów, które ASUS oznacza jako niezdefiniowane, celowo tu nie ma. To między
//! innymi bootloadery, do których nic nie wolno wysłać.

mod headsets;
mod keyboards;
mod mice;

use ngine_core::protocols::reports::Place;
use ngine_ui::DeviceKind;

use crate::{parts::VID, protocols::Family};

/// Odbiorniki, za którymi stoi mysz albo klawiatura o własnym numerze.
pub const OMNI: u16 = 0x1ace;
/// Odbiornik 8K, dodawany do myszy.
pub const OMNI_8K: u16 = 0x1ad0;

pub struct Model {
    pub kind: DeviceKind,
    pub name: &'static str,
    pub cable: &'static [u16],
    /// Własny odbiornik albo wpis na liście odbiornika Omni.
    pub radio: &'static [u16],
    /// Po Bluetooth urządzenie nie pokazuje kolekcji z ustawieniami.
    pub bluetooth: &'static [u16],
    /// Numery, które podświetla OpenRGB 1.1.
    pub openrgb: &'static [u16],
    interface: Option<i32>,
    /// `None` oznacza model tylko rozpoznawany.
    pub family: Option<&'static dyn Family>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    Radio,
    Bluetooth,
}

/// Model razem z tym, co wynika z dokładnego numeru USB.
#[derive(Clone, Copy)]
pub struct Found {
    pub model: &'static Model,
    pub link: Link,
    /// OpenRGB 1.1 podświetla dokładnie ten numer.
    pub openrgb: bool,
}

impl Found {
    pub fn family(&self) -> Option<&'static dyn Family> {
        match self.link {
            Link::Bluetooth => None,
            Link::Cable | Link::Radio => self.model.family,
        }
    }
}

impl Model {
    const fn new(
        kind: DeviceKind,
        name: &'static str,
        cable: &'static [u16],
        radio: &'static [u16],
    ) -> Self {
        Self {
            kind,
            name,
            cable,
            radio,
            bluetooth: &[],
            openrgb: &[],
            interface: match kind {
                DeviceKind::Mouse => Some(0),
                DeviceKind::Keyboard => Some(1),
                _ => None,
            },
            family: None,
        }
    }

    const fn bluetooth(self, bluetooth: &'static [u16]) -> Self {
        Self { bluetooth, ..self }
    }

    const fn openrgb(self, openrgb: &'static [u16]) -> Self {
        Self { openrgb, ..self }
    }

    const fn interface(self, number: i32) -> Self {
        Self {
            interface: Some(number),
            ..self
        }
    }

    const fn with(self, family: &'static dyn Family) -> Self {
        Self {
            family: Some(family),
            ..self
        }
    }

    /// Kolekcja producenta. Zwykłej myszy ani klawiatury nie otwieramy.
    pub fn place(&self) -> Place {
        Place {
            interface: self.interface,
            usages: match self.kind {
                DeviceKind::Mouse => &[(0xff01, Some(0x01))],
                DeviceKind::Headset if self.cable.contains(&0x1965) => &[(0xff53, None)],
                _ => &[(0xff00, Some(0x01))],
            },
        }
    }

    /// Numer raportu przy bezpośrednim połączeniu.
    pub fn report(&self) -> u8 {
        const HEADSET: u8 = 0xcc;
        match self.kind {
            DeviceKind::Headset if self.radio.contains(&0x18d6) || self.radio.contains(&0x194f) => {
                0xff
            }
            DeviceKind::Mouse | DeviceKind::Keyboard => 0,
            _ => HEADSET,
        }
    }
}

pub fn all() -> impl Iterator<Item = &'static Model> {
    [mice::MODELS, keyboards::MODELS, headsets::MODELS]
        .into_iter()
        .flatten()
}

pub fn find(vid: u16, pid: u16) -> Option<Found> {
    if vid != VID {
        return None;
    }
    all().find_map(|model| {
        let has = |numbers: &[u16]| numbers.contains(&pid);
        let link = if has(model.cable) {
            Link::Cable
        } else if has(model.radio) {
            Link::Radio
        } else if has(model.bluetooth) {
            Link::Bluetooth
        } else {
            return None;
        };
        Some(Found {
            model,
            link,
            openrgb: has(model.openrgb),
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Numery bez zdefiniowanego protokołu, w tym bootloadery.
    const NEVER_OPEN: [u16; 25] = [
        0x1aaf, 0x1ab6, 0x1acf, 0x1ad1, 0x1b40, 0x1b7f, 0x1c11, 0x1c26, 0x1c30, 0x1c7e, 0x1ce9,
        0x1cf0, 0x1d46, 0x1d69, 0x1d7b, 0x1d9f, 0x1da3, 0x1ddf, 0x1de1, 0x1df4, 0x1df6, 0x1df8,
        0x1e0b, 0x1e4d, 0x1e5c,
    ];

    fn numbers(model: &Model) -> impl Iterator<Item = u16> {
        [model.cable, model.radio, model.bluetooth]
            .into_iter()
            .flatten()
            .copied()
    }

    #[test]
    fn every_number_belongs_to_one_model() {
        let mut seen = BTreeSet::new();
        for model in all() {
            assert!(numbers(model).next().is_some(), "{}", model.name);
            for pid in numbers(model) {
                assert!(seen.insert(pid), "{pid:04x} {}", model.name);
            }
            for pid in model.openrgb {
                assert!(numbers(model).any(|other| other == *pid), "{pid:04x}");
            }
        }
    }

    #[test]
    fn bootloaders_and_undefined_numbers_are_never_devices() {
        for pid in NEVER_OPEN {
            assert!(find(VID, pid).is_none(), "{pid:04x}");
            assert!(![OMNI, OMNI_8K].contains(&pid));
        }
    }

    #[test]
    fn the_exact_number_decides_about_openrgb_and_settings() {
        let cable = find(VID, 0x1aae).unwrap();
        let radio = find(VID, 0x1ab0).unwrap();
        assert_eq!(cable.model.name, radio.model.name);
        assert!(cable.openrgb && !radio.openrgb);
        assert_eq!((cable.link, radio.link), (Link::Cable, Link::Radio));

        let bluetooth = find(VID, 0x1c0f).unwrap();
        assert!(bluetooth.model.family.is_some());
        assert!(bluetooth.family().is_none());
        assert!(find(0x1234, 0x1aae).is_none());
    }

    #[test]
    fn only_the_vendor_collection_is_opened() {
        for model in all().filter(|model| model.family.is_some()) {
            for (page, _) in model.place().usages {
                assert!(*page >= 0xff00, "{}", model.name);
            }
        }
    }
}
