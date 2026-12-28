//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::desk::MINI_HUB
        .for_models(&["ARGB Gen 2 A1 Mini", "Small ARGB LED Controller"]),
    ngine_ui::artwork::desk::MONITOR.for_models(&["GM27-FQS ARGB"]),
    ngine_ui::artwork::desk::MONITOR_WIDE.for_models(&["GM34-CWQ ARGB"]),
    ngine_ui::artwork::desk::PAD_WOVEN.for_models(&["MP750 Medium"]),
    ngine_ui::artwork::desk::PAD_WOVEN_LARGE.for_models(&["MP750 Large"]),
    ngine_ui::artwork::desk::PAD_WOVEN_XL.for_models(&["MP750 XL"]),
    ngine_ui::artwork::desk::REMOTE.for_models(&["ARGB LED Controller", "RGB LED Controller"]),
    ngine_ui::artwork::desk::RGB_HUB.for_models(&["ARGB Gen 2 A1", "ARGB Gen 2 A1 V2"]),
    ngine_ui::artwork::desk::RGB_TABLE.for_models(&["GD160 ARGB"]),
    ngine_ui::artwork::desk::TRI_FRAME.for_models(&["AMD Radeon RX 6000", "AMD Radeon RX 6900"]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW_SIDES.for_models(&[
        "CK720",
        "CK721",
        "CK721 Line",
        "MK721",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_MEDIA_PRO.for_models(&["MK850"]),
    ngine_ui::artwork::keys::KEY_FULL_FLAT_RAIL.for_models(&[
        "CK351",
        "CK550 / CK552",
        "CK550 V2",
        "CK570 V2",
        "MasterKeys Pro L",
        "MasterKeys Pro L White",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_INLINE_QUAD_FLAT.for_models(&["MK750"]),
    ngine_ui::artwork::keys::KEY_FULL_LOW_FLAT.for_models(&[
        "SK650",
        "SK651 Black",
        "SK651 White",
        "SK652",
        "SK653",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB96_WIDE_KNOB.for_models(&["MK770"]),
    ngine_ui::artwork::keys::KEY_MINI_LOW_FLAT.for_models(&[
        "SK620 Black",
        "SK620 White",
        "SK622 Black",
        "SK622 White",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FLAT_LOW.for_models(&[
        "SK630",
        "SK631 Black",
        "SK631 White",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&[
        "CK530",
        "CK530 V2",
        "MK730",
        "MasterKeys Pro S",
    ]),
    ngine_ui::artwork::mice::HONEYCOMB.for_models(&["MM711", "MM712"]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["MM530", "MM531"]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&["MM730"]),
    ngine_ui::artwork::mice::WIDE_VENTS.for_models(&["MM720"]),
];
