//! Klawiatury Nubi z konfiguratorem web.nubi.gg.
//! Źródła i ograniczenia są w docs/review-nubi.md.

use ngine_core::protocols::sonix::{Layout, Link, Model};

pub static MODELS: &[Model] = &[
    Model {
        name: "NK68 Pro",
        vid: 0x05ac,
        pid: 0x024f,
        usb_names: &[
            "NK68 Pro Black ANSI",
            "NK68 Pro White ANSI",
            "NK68-Pro-WL-BL",
            "NK68-Pro-WL-WH",
        ],
        ..Model::KEYBOARD
    },
    Model {
        name: "NK68 Pro",
        vid: 0x05ac,
        pid: 0x0256,
        usb_names: &["NK68-Pro-WL-BL", "NK68-Pro-WL-WH"],
        ..Model::KEYBOARD
    },
    Model {
        name: "NK68 Pro ISO",
        pid: 0x80af,
        usb_names: &["NK68 Pro Black ISO", "NK68 Pro White ISO"],
        layout: Layout::PERCENT_65_ISO,
        ..Model::KEYBOARD
    },
    Model {
        name: "NK68 Pro (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &["NK68 2.4G", "NK68 Pro 2.4G ANSI"],
        link: Link::Receiver,
        ..Model::KEYBOARD
    },
    Model {
        name: "NK68 Pro ISO (2.4 GHz)",
        pid: 0xfefe,
        usb_names: &["NK68 Pro 2.4G ISO"],
        layout: Layout::PERCENT_65_ISO,
        link: Link::Receiver,
        ..Model::KEYBOARD
    },
    Model {
        name: "NK68 HE",
        pid: 0x80c9,
        usb_names: &[
            "NK68 HE Black ANSI",
            "NK68 HE White ANSI",
            "NK68 HE ICE ANSI",
            "NK68-HE-BL",
            "NK68-HE-WH",
            "NK68-HE-ICE",
        ],
        magnetic: Some(320),
        ..Model::KEYBOARD
    },
    Model {
        name: "NK68 HE ISO",
        pid: 0x80c9,
        usb_names: &["NK68 HE Black ISO", "NK68 HE White ISO"],
        layout: Layout::PERCENT_65_ISO,
        magnetic: Some(320),
        ..Model::KEYBOARD
    },
    Model {
        name: "NK84",
        pid: 0x8009,
        usb_names: &["NK84 Black ANSI", "NK84 White ANSI"],
        layout: Layout::PERCENT_75,
        ..Model::KEYBOARD
    },
    Model {
        name: "NK84 ISO",
        pid: 0x800a,
        usb_names: &["NK84 Black ISO", "NK84 White ISO"],
        layout: Layout::PERCENT_75_ISO,
        ..Model::KEYBOARD
    },
    Model {
        name: "NK84 HE",
        pid: 0x80d6,
        usb_names: &["NK84 HE Black ANSI", "NK84 HE White ANSI"],
        layout: Layout::PERCENT_75,
        magnetic: Some(320),
        ..Model::KEYBOARD
    },
    Model {
        name: "NK84 HE ISO",
        pid: 0x80d6,
        usb_names: &["NK84 HE Black ISO", "NK84 HE White ISO"],
        layout: Layout::PERCENT_75_ISO,
        magnetic: Some(320),
        ..Model::KEYBOARD
    },
    Model {
        name: "NK87",
        pid: 0x8016,
        usb_names: &["NK87-BL", "NK87-WH", "NK87-ICE"],
        layout: Layout::TKL,
        white_only: true,
        ..Model::KEYBOARD
    },
    Model {
        name: "NK87 HE",
        pid: 0x80d7,
        usb_names: &["NK87 HE BL ANSI", "NK87 HE WH ANSI"],
        layout: Layout::TKL,
        magnetic: Some(320),
        ..Model::KEYBOARD
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_usb_name_leads_to_exactly_one_model() {
        let mut seen = HashSet::new();
        for model in MODELS {
            assert!(!model.name.is_empty() && !model.usb_names.is_empty());
            for name in model.usb_names {
                assert!(seen.insert((model.vid, model.pid, name)), "{name}");
            }
        }
    }

    #[test]
    fn another_brand_with_the_same_usb_number_is_ignored() {
        // Ten identyfikator ma też prawdziwa klawiatura Apple.
        assert!(Model::find(MODELS, 0x05ac, 0x024f, "Apple Keyboard").is_none());
        assert!(Model::find(MODELS, 0x05ac, 0x024f, "nk68-pro-wl-bl").is_none());
        let model = Model::find(MODELS, 0x05ac, 0x024f, "NK68-Pro-WL-BL");
        assert_eq!(model.map(|model| model.name), Some("NK68 Pro"));
    }
}
