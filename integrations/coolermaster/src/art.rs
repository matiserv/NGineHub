//! Passive enclosures for this integration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::desk::LED_PLATE.for_models(&[
        "ARGB Gen 2 A1",
        "ARGB Gen 2 A1 Mini",
        "ARGB Gen 2 A1 V2",
    ]),
    ngine_ui::artwork::desk::MINI_HUB.for_models(&["Small ARGB LED Controller"]),
    ngine_ui::artwork::desk::MONITOR_LOOP.for_models(&["GM27-FQS ARGB"]),
    ngine_ui::artwork::desk::MONITOR_WIDE.for_models(&["GM34-CWQ ARGB"]),
    ngine_ui::artwork::desk::PAD_WOVEN.for_models(&["MP750 Medium"]),
    ngine_ui::artwork::desk::PAD_WOVEN_LARGE.for_models(&["MP750 Large"]),
    ngine_ui::artwork::desk::PAD_WOVEN_XL.for_models(&["MP750 XL"]),
    ngine_ui::artwork::desk::REMOTE.for_models(&["ARGB LED Controller", "RGB LED Controller"]),
    ngine_ui::artwork::desk::RGB_TABLE.for_models(&["GD160 ARGB"]),
    ngine_ui::artwork::desk::TRI_FRAME.for_models(&["AMD Radeon RX 6000", "AMD Radeon RX 6900"]),
    ngine_ui::artwork::keys::KEY_FULL_BADGE.for_models(&["CK570 V2"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_METAL.for_models(&["MK850"]),
    ngine_ui::artwork::keys::KEY_FULL_FRAME
        .for_models(&["MasterKeys Pro L", "MasterKeys Pro L White"]),
    ngine_ui::artwork::keys::KEY_FULL_PLATE.for_models(&[
        "CK351",
        "CK550 / CK552",
        "CK550 V2",
        "SK650",
        "SK651 Black",
        "SK651 White",
        "SK652",
        "SK653",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_QUAD.for_models(&["MK750"]),
    ngine_ui::artwork::keys::KEY_KNOB65_WIDE.for_models(&["CK720", "CK721", "CK721 Line", "MK721"]),
    ngine_ui::artwork::keys::KEY_KNOB96_WIDE.for_models(&["MK770"]),
    ngine_ui::artwork::keys::KEY_MINI_LOW.for_models(&[
        "SK620 Black",
        "SK620 White",
        "SK622 Black",
        "SK622 White",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_BADGE.for_models(&[
        "CK530",
        "CK530 V2",
        "MK730",
        "SK630",
        "SK631 Black",
        "SK631 White",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FRAME.for_models(&["MasterKeys Pro S"]),
    ngine_ui::artwork::mice::HONEYCOMB.for_models(&["MM710", "MM711", "MM712", "MM712 / MM731"]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/mm530.svg")),
    )
    .buttons(&[
        (MouseButton::WheelUp, Place::left(0.48584, 0.14325)),
        (MouseButton::Middle, Place::left(0.48584, 0.19481)),
        (MouseButton::WheelDown, Place::left(0.48584, 0.24638)),
        (MouseButton::Dpi, Place::left(0.48584, 0.33954)),
        (MouseButton::Forward, Place::left(0.27181, 0.36471)),
        (MouseButton::Back, Place::left(0.26011, 0.52674)),
        (MouseButton::Left, Place::left(0.36622, 0.19481)),
        (MouseButton::Right, Place::right(0.60562, 0.19481)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::left(0.48584, 0.19481)),
        (LightZone::Logo, Place::left(0.51094, 0.81094)),
    ])
    .for_models(&["MM530", "MM531"]),
    ngine_ui::artwork::mice::RIGHT_TAPER.for_models(&["MM730", "MM731"]),
    ngine_ui::artwork::mice::WIDE_VENTS.for_models(&["MM720"]),
];
