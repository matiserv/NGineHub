//! Klawiatury Dark Project i sposób ich rozpoznawania.
//! Źródła i ograniczenia są w docs/review-dark.md.

use ngine_core::protocols::sonix::{Layout, Link, Model};

use crate::protocols::bfg::Board;

/// Starsze klawiatury, każda grupa z własnym protokołem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// ALU87 z trzema profilami, przez kabel.
    Gsky {
        wireless: bool,
    },
    Receiver,
    DpOne {
        iso: bool,
    },
    /// `live`: znamy numery diod, więc klawiatura przyjmuje kolory z programu.
    Kd98 {
        live: bool,
    },
    /// Tylko kolory z programu, bo ustawień klawiatura nie pozwala odczytać.
    Kd3b,
    Witmod,
    /// ALU87B z przełącznikami magnetycznymi.
    Gamma,
    /// QMK z VIA, z osobną matrycą dla każdego układu.
    Bfg(Board),
    /// Terra Nova i Terra Nostra z fabrycznym oprogramowaniem.
    Terra,
}

pub struct Older {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    /// Nazwa produktu USB. `None`, gdy sam numer USB należy do Dark Project
    /// albo model sprawdza dopiero protokół.
    pub usb_name: Option<&'static str>,
    pub kind: Kind,
}

impl Older {
    pub fn find(vid: u16, pid: u16, usb_name: &str) -> Option<&'static Self> {
        OLDER.iter().find(|model| {
            model.vid == vid
                && model.pid == pid
                && model.usb_name.is_none_or(|expected| expected == usb_name)
        })
    }
}

const fn older(
    (vid, pid): (u16, u16),
    name: &'static str,
    usb_name: Option<&'static str>,
    kind: Kind,
) -> Older {
    Older {
        vid,
        pid,
        name,
        usb_name,
        kind,
    }
}

pub static OLDER: &[Older] = &[
    older(
        (0x342d, 0xe40f),
        "ALU87A",
        None,
        Kind::Gsky { wireless: false },
    ),
    older(
        (0x342d, 0xe410),
        "ALU87A Onionite Wireless",
        None,
        Kind::Gsky { wireless: true },
    ),
    older(
        (0x342d, 0xe411),
        "ALU87A Onionite Wireless (2.4 GHz)",
        None,
        Kind::Receiver,
    ),
    older(
        (0x1a2c, 0x1513),
        "DP One 87 ISO",
        Some("USB Keyboard"),
        Kind::DpOne { iso: true },
    ),
    older(
        (0x1a2c, 0x1514),
        "DP One 87",
        Some("USB Keyboard"),
        Kind::DpOne { iso: false },
    ),
    older(
        (0x05ac, 0x024f),
        "KD98A",
        Some("KD98"),
        Kind::Kd98 { live: true },
    ),
    older(
        (0x05ac, 0x0250),
        "KD98A",
        Some("KD98"),
        Kind::Kd98 { live: true },
    ),
    older(
        (0x05ac, 0x024f),
        "KD98A Sunset",
        Some("SUNS_ANSI_EN"),
        Kind::Kd98 { live: false },
    ),
    older(
        (0x05ac, 0x0250),
        "KD98A Sunset",
        Some("SUNS_ANSI_EN"),
        Kind::Kd98 { live: false },
    ),
    older(
        (0x0416, 0xc345),
        "KD68B / KD83A / KD87A / KD104A",
        None,
        Kind::Witmod,
    ),
    older(
        (0x342d, 0xe392),
        "KD83A BFG Edition",
        None,
        Kind::Bfg(Board::Kd83),
    ),
    older(
        (0x342d, 0xe393),
        "KD87A BFG Edition",
        None,
        Kind::Bfg(Board::Kd87),
    ),
    older(
        (0x0c45, 0x8006),
        "Terra Nova",
        Some("Terra Nova"),
        Kind::Terra,
    ),
    older((0xfefe, 0x003d), "Terra Nostra", None, Kind::Terra),
    older((0x1ca4, 0x0101), "ALU87B Gamma", None, Kind::Gamma),
    older(
        (0x195d, 0x2061),
        "KD3B",
        Some("Turing Gaming Keyboard"),
        Kind::Kd3b,
    ),
];

/// Tak opisuje swoje klawiatury konfigurator: makra mają wszystkie.
const KEYBOARD: Model = Model {
    macros: true,
    ..Model::KEYBOARD
};
const ALU104: Model = Model {
    name: "ALU104",
    vid: 0x05ac,
    pid: 0x024f,
    layout: Layout::FULL,
    ..KEYBOARD
};
const ALU104_WIRELESS: Model = Model {
    name: "ALU104 Wireless",
    pid: 0x80cc,
    layout: Layout::FULL.calculator_at(96),
    key_delay: true,
    ..KEYBOARD
};
const ALU68A: Model = Model {
    name: "ALU68A Zenith",
    layout: Layout::PERCENT_65_HOME,
    ..KEYBOARD
};
/// Magnetyczny Relic, o 0,1 mm głębszy niż ALU87 HE.
const RELIC: Model = Model {
    name: "ALU68A Relic",
    pid: 0x05ac,
    layout: Layout::PERCENT_65_HOME,
    key_functions: true,
    magnetic: Some(330),
    ..KEYBOARD
};
const ALU87_HE: Model = Model {
    name: "ALU87 HE",
    pid: 0x80ac,
    layout: Layout::TKL,
    key_functions: true,
    magnetic: Some(320),
    ..KEYBOARD
};

/// Nowsze klawiatury z konfiguratorem app.darkproject.eu.
pub static SONIX: &[Model] = &[
    Model {
        usb_names: &["ALU104 Onionite Black"],
        ..ALU104
    },
    Model {
        layout: Layout::FULL.calculator_at(96),
        usb_names: &[
            "ALU104 Onionite BL",
            "ALU104 Onionite WH",
            "ALU104 Onionite White",
        ],
        ..ALU104
    },
    Model {
        name: "ALU104 V2",
        usb_names: &[
            "ALU104 FUJI ANSI V2",
            "ALU104 Onionite V2 Black",
            "ALU104 Onionite V2 White",
        ],
        key_delay: true,
        ..ALU104
    },
    Model {
        name: "ALU104 Fuji V2 ISO",
        usb_names: &["ALU104 FUJI ISO V2"],
        layout: Layout::FULL_ISO,
        key_delay: true,
        ..ALU104
    },
    Model {
        usb_names: &[
            "ALU104 FUJI ANSI V2 WL",
            "ALU104 Onionite V2 WL Black",
            "ALU104 Onionite V2 WL White",
            "ALU104 Onionite WL Black",
            "ALU104 Onionite WL White",
            "Alumix 104 Arita WL",
        ],
        ..ALU104_WIRELESS
    },
    Model {
        name: "ALU104 Fuji V2 Wireless ISO",
        usb_names: &["ALU104 FUJI ISO V2 WL"],
        layout: Layout::FULL_ISO,
        ..ALU104_WIRELESS
    },
    Model {
        name: "ALU104 (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &[
            "ALU104 FUJI ANSI V2 2.4G",
            "ALU104 Onionite BL 2.4G",
            "ALU104 Onionite WH 2.4G",
            "ALU104 Onionite WL 2.4G",
            "Alumix 104 Yotei WL 2.4G",
        ],
        link: Link::Receiver,
        ..ALU104_WIRELESS
    },
    Model {
        name: "ALU104 ISO (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &["ALU104 FUJI ISO V2 2.4G"],
        layout: Layout::FULL_ISO,
        link: Link::Receiver,
        ..ALU104_WIRELESS
    },
    Model {
        vid: 0x05ac,
        pid: 0x0256,
        usb_names: &["ALU68A Zenith"],
        ..ALU68A
    },
    Model {
        name: "ALU68A Zenith ISO",
        vid: 0x05ac,
        pid: 0x0256,
        usb_names: &["ALU68A Zenith ISO"],
        layout: Layout::PERCENT_65_HOME_ISO,
        key_delay: true,
        ..ALU68A
    },
    Model {
        name: "ALU68A Zenith ISO",
        pid: 0x8006,
        usb_names: &["ALU68A Zenith"],
        layout: Layout::PERCENT_65_HOME_ISO,
        ..ALU68A
    },
    Model {
        name: "ALU68A Zenith Wireless",
        pid: 0x80d5,
        usb_names: &["ALU68A Zenith WL"],
        key_delay: true,
        ..ALU68A
    },
    Model {
        name: "ALU68A Zenith Wireless ISO",
        vid: 0x05ac,
        pid: 0x0257,
        usb_names: &["ALU68A Zenith WL ISO"],
        layout: Layout::PERCENT_65_HOME_ISO,
        key_delay: true,
        ..ALU68A
    },
    Model {
        name: "ALU68A Zenith (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &["ALU68A Zenith WL 2.4G"],
        link: Link::Receiver,
        key_delay: true,
        ..ALU68A
    },
    Model {
        name: "ALU68A Zenith ISO (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &["ALU68A Zenith WL 2.4G ISO"],
        layout: Layout::PERCENT_65_HOME_ISO,
        link: Link::Receiver,
        key_delay: true,
        ..ALU68A
    },
    Model {
        usb_names: &["ALU68A Relic"],
        ..RELIC
    },
    Model {
        // Ta wersja ma Insert w miejscu Home.
        usb_names: &["Relic"],
        layout: Layout::PERCENT_65_COMPACT,
        ..RELIC
    },
    Model {
        name: "ALU68A Relic ISO",
        usb_names: &["ALU68A Relic ISO"],
        layout: Layout::PERCENT_65_HOME_ISO,
        ..RELIC
    },
    Model {
        name: "Terra Nostra V2",
        pid: 0x8007,
        usb_names: &["Terra Nostra V2"],
        layout: Layout::KEYS_81,
        key_delay: true,
        key_functions: true,
        ..KEYBOARD
    },
    Model {
        name: "Terra Praesentis",
        pid: 0x80f1,
        usb_names: &["Terra Praesentis Black", "Terra Praesentis White"],
        layout: Layout::KEYS_81,
        key_functions: true,
        magnetic: Some(330),
        ..KEYBOARD
    },
    Model {
        name: "ALU85A",
        pid: 0x800a,
        usb_names: &["ALU85A"],
        layout: Layout::KEYS_85,
        light_levels: 6,
        ..KEYBOARD
    },
    Model {
        name: "ALU85A (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &["ALU85A 2.4G"],
        layout: Layout::KEYS_85,
        link: Link::Receiver,
        light_levels: 6,
        ..KEYBOARD
    },
    Model {
        usb_names: &[
            "ALU87A Fuji",
            "ALU87A Fuji V2 HE",
            "ALU87A Onionite HE Black",
            "ALU87A Onionite HE White",
            "ALU87A Onionite V2 HE Black",
            "ALU87A Onionite V2 HE White",
            "ALU87A PGA",
            "ALU87A Sankai HE",
            "ALU87B Bushido",
            "ALU87B Bushido V2 HE",
            "ALU87B Bushido V2 HE UA",
        ],
        ..ALU87_HE
    },
    Model {
        name: "ALU87 HE ISO",
        usb_names: &[
            "ALU87A Sankai HE ISO",
            "ALU87A Sankai HE ISO FR",
            "ALU87B Bushido V2 HE ISO",
            "ALU87B Bushido V2 HE ISO FR",
        ],
        layout: Layout::TKL_ISO,
        ..ALU87_HE
    },
    Model {
        name: "ALU87A Onionite V2 Wireless",
        pid: 0x810a,
        usb_names: &["DPKB_ONIONITE_87_ANSI_BL_WL"],
        layout: Layout::TKL,
        key_delay: true,
        ..KEYBOARD
    },
    Model {
        name: "ALU87A Onionite V2 (2.4 GHz)",
        pid: 0xfefa,
        usb_names: &["ONIONITE87_BL_2.4G"],
        layout: Layout::TKL,
        link: Link::Receiver,
        key_delay: true,
        ..KEYBOARD
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_usb_name_leads_to_exactly_one_model() {
        let mut seen = HashSet::new();
        for model in SONIX {
            assert!(!model.name.is_empty() && !model.usb_names.is_empty());
            for name in model.usb_names {
                assert!(seen.insert((model.vid, model.pid, *name)), "{name}");
                assert!(Older::find(model.vid, model.pid, name).is_none(), "{name}");
            }
        }
    }

    #[test]
    fn numbers_shared_with_other_brands_need_an_exact_name() {
        for model in OLDER {
            let shared = matches!(model.vid, 0x05ac | 0x0c45 | 0x195d | 0x1a2c);
            assert_eq!(shared, model.usb_name.is_some(), "{}", model.name);
        }
        assert!(Older::find(0x05ac, 0x0250, "Apple Keyboard").is_none());
        assert!(Model::find(SONIX, 0x05ac, 0x024f, "NK68 Pro Black ANSI").is_none());
    }
}
