//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::keys::KEY_COMPACT_LOW_SIDES.for_models(&[
        "Nubi NK68 CNC",
        "Nubi NK68 HE",
        "Nubi NK68 HE ISO",
        "Nubi NK68 Pro",
        "Nubi NK68 Pro (2.4 GHz)",
        "Nubi NK68 Pro ISO",
        "Nubi NK68 Pro ISO (2.4 GHz)",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB75_LOW_KNOB.for_models(&[
        "Nubi NK84",
        "Nubi NK84 HE",
        "Nubi NK84 HE ISO",
        "Nubi NK84 ISO",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB75_WIDE_KNOB.for_models(&["AJAZZ AK820"]),
    ngine_ui::artwork::keys::KEY_SCREEN75_WIDE_DISPLAY75.for_models(&["AJAZZ AK820 Pro"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_WIDE_SCREW.for_models(&["Nubi NK87", "Nubi NK87 HE"]),
];
