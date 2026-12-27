//! Modele ROCCAT i Turtle Beach z numerami USB. Numer trafia tu tylko ze
//! źródeł z docs/review-roccat.md.

use ngine_ui::DeviceKind;

use crate::protocols::{
    air,
    extra::Product,
    keyboards,
    lights::{self, Leds},
    settings::{self, Layout},
};

pub const ROCCAT: u16 = 0x1e7d;
pub const TURTLE_BEACH: u16 = 0x10f5;

#[derive(Clone, Copy)]
pub enum Driver {
    /// Ustawienia w raporcie 06 i kolory na żywo.
    Mouse(&'static Layout, &'static Leds),
    Lights(&'static Leds),
    KoneProAir(ngine_core::protocols::reports::Place),
    /// Znamy tylko pytanie o baterię.
    Kain200,
    Kiro,
    SynMax,
    Stealth600,
    Savu,
    Ryos(Option<&'static Leds>),
    Extra(Product),
    /// Brak opisu protokołu albo źródła podają co innego.
    RecognisedOnly,
}

pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub kind: DeviceKind,
    pub name: &'static str,
    pub driver: Driver,
}

impl Model {
    pub fn find(vid: u16, pid: u16) -> Option<&'static Self> {
        MODELS
            .iter()
            .find(|model| (model.vid, model.pid) == (vid, pid))
    }

    pub fn title(&self) -> String {
        let brand = match self.vid {
            TURTLE_BEACH => "Turtle Beach",
            _ => "ROCCAT",
        };
        format!("{brand} {}", self.name)
    }

    pub fn leds(&self) -> Option<&'static Leds> {
        match self.driver {
            Driver::Mouse(_, leds) | Driver::Lights(leds) => Some(leds),
            Driver::Ryos(leds) => leds,
            _ => None,
        }
    }
}

const fn roccat(pid: u16, kind: DeviceKind, name: &'static str, driver: Driver) -> Model {
    Model {
        vid: ROCCAT,
        pid,
        kind,
        name,
        driver,
    }
}

const fn turtle_beach(pid: u16, kind: DeviceKind, name: &'static str, driver: Driver) -> Model {
    Model {
        vid: TURTLE_BEACH,
        pid,
        kind,
        name,
        driver,
    }
}

use DeviceKind::{Headset, Keyboard, Microphone, Mouse, Mousepad};
use Driver::RecognisedOnly;

#[rustfmt::skip]
pub const MODELS: &[Model] = &[
    // Myszy.
    roccat(0x2cee, Mouse, "Kova", Driver::Mouse(&settings::KOVA, &lights::ONE_COLOUR)),
    roccat(0x2cef, Mouse, "Kova", Driver::Mouse(&settings::KOVA, &lights::ONE_COLOUR)),
    roccat(0x2cf0, Mouse, "Kova", Driver::Mouse(&settings::KOVA, &lights::ONE_COLOUR)),
    roccat(0x2cf1, Mouse, "Kova AIMO", Driver::Mouse(&settings::KOVA_AIMO, &lights::ONE_COLOUR)),
    roccat(0x2cf2, Mouse, "Kova AIMO", Driver::Mouse(&settings::KOVA_AIMO, &lights::ONE_COLOUR)),
    roccat(0x2cf3, Mouse, "Kova AIMO", Driver::Mouse(&settings::KOVA_AIMO, &lights::ONE_COLOUR)),
    roccat(0x2e7c, Mouse, "Nyth", Driver::Mouse(&settings::NYTH, &lights::ONE_COLOUR)),
    roccat(0x2e7d, Mouse, "Nyth", Driver::Mouse(&settings::NYTH, &lights::ONE_COLOUR)),
    roccat(0x2e4a, Mouse, "Tyon", Driver::Mouse(&settings::TYON, &lights::ONE_COLOUR)),
    roccat(0x2e4b, Mouse, "Tyon", Driver::Mouse(&settings::TYON, &lights::ONE_COLOUR)),
    roccat(0x2e24, Mouse, "Kone EMP", Driver::Mouse(&settings::KONE_EMP, &lights::KONE_EMP)),
    roccat(0x2e27, Mouse, "Kone AIMO", Driver::Mouse(&settings::KONE_AIMO, &lights::KONE_AIMO)),
    roccat(0x2e2c, Mouse, "Kone AIMO Remastered", Driver::Mouse(&settings::KONE_REMASTERED, &lights::KONE_AIMO)),
    roccat(0x2d00, Mouse, "Kain 100 AIMO", Driver::Mouse(&settings::KAIN_100, &lights::WHEEL)),
    roccat(0x2d5c, Mouse, "Kain 120 AIMO", Driver::Mouse(&settings::KAIN_120, &lights::WHEEL_AND_LOGO)),
    roccat(0x2d5f, Mouse, "Kain 200 AIMO", Driver::Kain200),
    roccat(0x2d60, Mouse, "Kain 200 AIMO", Driver::Kain200),
    roccat(0x2c88, Mouse, "Kone Pro", Driver::Mouse(&settings::KONE_PRO, &lights::SIDES)),
    roccat(0x2c8e, Mouse, "Kone Pro Air", Driver::KoneProAir(air::RECEIVER)),
    roccat(0x2c92, Mouse, "Kone Pro Air", Driver::KoneProAir(air::CABLE)),
    roccat(0x2c8b, Mouse, "Kone XP", Driver::Mouse(&settings::KONE_XP, &lights::KONE_XP)),
    roccat(0x2de1, Mouse, "Burst Pro", Driver::Mouse(&settings::BURST_PRO, &lights::WHEEL_AND_LOGO)),
    roccat(0x2de6, Mouse, "Burst Core", Driver::Mouse(&settings::BURST_CORE, &lights::WHEEL)),
    roccat(0x2ca6, Mouse, "Burst Pro Air", Driver::Extra(Product::BurstReceiver)),
    roccat(0x2cab, Mouse, "Burst Pro Air", Driver::Extra(Product::BurstCable)),
    roccat(0x2cb2, Mouse, "Kone XP Air", Driver::Extra(Product::XpCable)),
    roccat(0x2cb6, Mouse, "Kone XP Air", Driver::Extra(Product::XpReceiver)),
    roccat(0x2cb8, Mousepad, "Kone XP Air Dock", Driver::Extra(Product::Dock)),
    roccat(0x2dd2, Mouse, "Kone Pure Ultra", Driver::Lights(&lights::PURE_ULTRA)),
    roccat(0x2dca, Mouse, "Kone Pure SE", RecognisedOnly),
    roccat(0x2dcb, Mouse, "Kone Pure SEL", RecognisedOnly),
    roccat(0x2dcd, Mouse, "Kone Pure Owl-Eye", RecognisedOnly),
    roccat(0x2cc8, Mouse, "Pure SEL", RecognisedOnly),
    roccat(0x2ccc, Mouse, "Pure Air", RecognisedOnly),
    roccat(0x3c6e, Mouse, "Pure Air", RecognisedOnly),
    roccat(0xafc9, Mouse, "Kone Air", RecognisedOnly),
    roccat(0xafca, Mouse, "Kone Air", RecognisedOnly),
    roccat(0x2e4c, Mouse, "Leadr", RecognisedOnly),
    roccat(0x2e4e, Mouse, "Leadr", RecognisedOnly),
    roccat(0x2c38, Mouse, "Kiro", Driver::Kiro),
    roccat(0x2d5a, Mouse, "Savu", Driver::Savu),
    // Klawiatury.
    roccat(0x307a, Keyboard, "Vulcan 100 AIMO", Driver::Lights(&keyboards::VULCAN)),
    roccat(0x3098, Keyboard, "Vulcan 120 AIMO", Driver::Lights(&keyboards::VULCAN)),
    roccat(0x2fee, Keyboard, "Vulcan TKL", Driver::Lights(&keyboards::VULCAN_TKL)),
    roccat(0x30f7, Keyboard, "Vulcan Pro", Driver::Lights(&keyboards::VULCAN_PRO)),
    roccat(0x311a, Keyboard, "Vulcan TKL Pro", Driver::Lights(&keyboards::VULCAN_TKL_PRO)),
    roccat(0x3167, Keyboard, "Vulcan TKL Pro", Driver::Lights(&keyboards::VULCAN_TKL_PRO)),
    roccat(0x2f4e, Keyboard, "Vulcan II", Driver::Lights(&keyboards::VULCAN_II)),
    roccat(0x2ee2, Keyboard, "Vulcan II Max", Driver::Lights(&keyboards::VULCAN_II_MAX)),
    roccat(0x2f09, Keyboard, "Vulcan II Mini", Driver::Lights(&keyboards::VULCAN_II_MINI)),
    roccat(0x314c, Keyboard, "Pyro", Driver::Lights(&keyboards::PYRO)),
    roccat(0x3124, Keyboard, "Magma", Driver::Lights(&keyboards::MAGMA)),
    roccat(0x69a0, Keyboard, "Magma Mini", Driver::Lights(&keyboards::MAGMA)),
    roccat(0x303e, Keyboard, "Horde AIMO", Driver::Lights(&lights::HORDE_AIMO)),
    roccat(0x2fda, Keyboard, "Ryos MK FX", Driver::Lights(&keyboards::RYOS_MK_FX)),
    roccat(0x305c, Keyboard, "Vulcan 80", RecognisedOnly),
    roccat(0x3aa9, Keyboard, "Vulcan II Mini Air", RecognisedOnly),
    roccat(0x6978, Keyboard, "Vulcan II Mini Air", RecognisedOnly),
    roccat(0x300c, Keyboard, "Horde", RecognisedOnly),
    roccat(0x3138, Keyboard, "Ryos MK", Driver::Ryos(None)),
    roccat(0x31ce, Keyboard, "Ryos MK Glow", Driver::Ryos(None)),
    roccat(0x3232, Keyboard, "Ryos MK Pro", Driver::Ryos(Some(&keyboards::RYOS_PRO))),
    roccat(0x3106, Keyboard, "Ryos TKL", Driver::Ryos(None)),
    roccat(0x316a, Keyboard, "Ryos TKL Pro", Driver::Ryos(Some(&keyboards::RYOS_TKL_PRO))),
    turtle_beach(0x501b, Keyboard, "Vulcan II", Driver::Lights(&keyboards::VULCAN_II)),
    turtle_beach(0x5023, Keyboard, "Vulcan II TKL", Driver::Lights(&keyboards::VULCAN_TKL)),
    turtle_beach(0x5001, Keyboard, "Vulcan II TKL Pro", Driver::Lights(&keyboards::VULCAN_II_TKL_PRO)),
    turtle_beach(0x503a, Keyboard, "Command Series KP7", RecognisedOnly),
    // Podkładki.
    roccat(0x343a, Mousepad, "Sense AIMO", Driver::Lights(&lights::SENSE_AIMO)),
    roccat(0x343b, Mousepad, "Sense AIMO XXL", Driver::Lights(&lights::SENSE_AIMO)),
    // Słuchawki.
    roccat(0x3a34, Headset, "Elo 7.1 USB", Driver::Extra(Product::EloUsb)),
    roccat(0x3a37, Headset, "Elo 7.1 Air", Driver::Extra(Product::EloAir)),
    roccat(0x3a39, Headset, "Elo 7.1 Air", RecognisedOnly),
    roccat(0x3a3b, Headset, "Syn Pro Air", Driver::Extra(Product::SynAir)),
    roccat(0x3a56, Microphone, "Torch", Driver::Extra(Product::Torch)),
    roccat(0x3a3d, Headset, "Syn Pro Air", RecognisedOnly),
    roccat(0x3a3f, Headset, "Syn Max Air", Driver::SynMax),
    roccat(0x3a41, Headset, "Syn Max Air", RecognisedOnly),
    roccat(0x39d0, Headset, "Khan AIMO", RecognisedOnly),
    turtle_beach(0x224c, Headset, "Stealth 600 Gen 3", Driver::Stealth600),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_usb_number_appears_once() {
        let numbers: HashSet<_> = MODELS.iter().map(|model| (model.vid, model.pid)).collect();
        assert_eq!(numbers.len(), MODELS.len());
    }

    #[test]
    fn another_vendor_with_the_same_number_is_not_ours() {
        assert!(Model::find(ROCCAT, 0x3098).is_some());
        assert!(Model::find(0x046d, 0x3098).is_none());
        assert!(Model::find(TURTLE_BEACH, 0x3098).is_none());
    }
}
