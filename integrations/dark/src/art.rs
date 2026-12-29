//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::keys::KEY_COMPACT75_FRAME.for_models(&[
        "KD68B / KD83A / KD87A / KD104A",
        "KD83A BFG Edition",
        "Terra Nostra",
        "Terra Nostra V2",
        "Terra Nova",
        "Terra Nova / Nostra",
        "Terra Praesentis",
    ]),
    ngine_ui::artwork::keys::KEY_COMPACT_WIDE.for_models(&[
        "ALU68A Relic",
        "ALU68A Relic ISO",
        "ALU68A Zenith",
        "ALU68A Zenith (2.4 GHz)",
        "ALU68A Zenith ISO",
        "ALU68A Zenith ISO (2.4 GHz)",
        "ALU68A Zenith Wireless",
        "ALU68A Zenith Wireless ISO",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE.for_models(&[
        "ALU104",
        "ALU104 (2.4 GHz)",
        "ALU104 Fuji V2 ISO",
        "ALU104 Fuji V2 Wireless ISO",
        "ALU104 ISO (2.4 GHz)",
        "ALU104 V2",
        "ALU104 Wireless",
    ]),
    ngine_ui::artwork::keys::KEY_MEDIATKL_SCREEN.for_models(&["ALU85A", "ALU85A (2.4 GHz)"]),
    ngine_ui::artwork::keys::KEY_SPACED96_FRAME.for_models(&["KD98A", "KD98A Sunset"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FRAME.for_models(&[
        "DP One 87",
        "DP One 87 ISO",
        "KD3B",
        "KD87A BFG Edition",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_WIDE.for_models(&[
        "ALU87 HE",
        "ALU87 HE ISO",
        "ALU87A",
        "ALU87A Onionite V2 (2.4 GHz)",
        "ALU87A Onionite V2 Wireless",
        "ALU87A Onionite Wireless",
        "ALU87A Onionite Wireless (2.4 GHz)",
        "ALU87B Gamma",
    ]),
    ngine_ui::artwork::mice::HONEYCOMB.for_models(&["ME4 One Wired", "ME4 Wireless"]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&["Novus", "Novus Onionite"]),
    ngine_ui::artwork::mice::SLIM_SPLIT.for_models(&["Nexus", "Nexus Ultra"]),
];
