//! Passive enclosures for this integration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::audio::AUDIO_FLIP_OVAL.for_models(&["Turtle Beach Stealth 600 Gen 3"]),
    ngine_ui::artwork::audio::AUDIO_HONEY_WINDOW
        .for_models(&["ROCCAT Syn Max Air", "ROCCAT Syn Pro Air"]),
    ngine_ui::artwork::audio::AUDIO_MIXER_BASE.for_models(&["ROCCAT Torch"]),
    ngine_ui::artwork::audio::AUDIO_SOLID_ARM.for_models(&["ROCCAT Khan AIMO"]),
    ngine_ui::artwork::audio::AUDIO_TWIN_BOW_OVAL
        .for_models(&["ROCCAT Elo 7.1 Air", "ROCCAT Elo 7.1 USB"]),
    ngine_ui::artwork::desk::PAD_DOCK.for_models(&["ROCCAT Kone XP Air Dock"]),
    ngine_ui::artwork::desk::PAD_SOFT.for_models(&["ROCCAT Sense AIMO"]),
    ngine_ui::artwork::desk::PAD_SOFT_XL.for_models(&["ROCCAT Sense AIMO XXL"]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW
        .for_models(&["ROCCAT Vulcan II Mini", "ROCCAT Vulcan II Mini Air"]),
    ngine_ui::artwork::keys::KEY_FULL_BAND.for_models(&["ROCCAT Magma"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_MIXER.for_models(&["ROCCAT Horde", "ROCCAT Horde AIMO"]),
    ngine_ui::artwork::keys::KEY_FULL_KNOB_PLATE.for_models(&[
        "ROCCAT Pyro",
        "ROCCAT Vulcan 100 AIMO",
        "ROCCAT Vulcan 120 AIMO",
        "ROCCAT Vulcan II",
        "ROCCAT Vulcan II Max",
        "ROCCAT Vulcan Pro",
        "Turtle Beach Vulcan II",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_PLATE_BADGE.for_models(&["ROCCAT Vulcan 80"]),
    ngine_ui::artwork::keys::KEY_FULL_WINGS_BANK.for_models(&[
        "ROCCAT Ryos MK",
        "ROCCAT Ryos MK FX",
        "ROCCAT Ryos MK Glow",
        "ROCCAT Ryos MK Pro",
    ]),
    ngine_ui::artwork::keys::KEY_MEDIATKL_KNOB_PLATE.for_models(&[
        "ROCCAT Vulcan TKL",
        "ROCCAT Vulcan TKL Pro",
        "Turtle Beach Vulcan II TKL",
        "Turtle Beach Vulcan II TKL Pro",
    ]),
    ngine_ui::artwork::keys::KEY_MINI_BAND.for_models(&["ROCCAT Magma Mini"]),
    ngine_ui::artwork::keys::KEY_PAD_COMMAND.for_models(&["Turtle Beach Command Series KP7"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_WINGS_BANK
        .for_models(&["ROCCAT Ryos TKL", "ROCCAT Ryos TKL Pro"]),
    ngine_ui::artwork::mice::ANGLED_RAILS.for_models(&[
        "ROCCAT Kone AIMO",
        "ROCCAT Kone AIMO Remastered",
        "ROCCAT Kone EMP",
        "ROCCAT Kone XP",
        "ROCCAT Kone XP Air",
    ]),
    ngine_ui::artwork::mice::BALANCED_SWITCH.for_models(&["ROCCAT Kova", "ROCCAT Kova AIMO"]),
    ngine_ui::artwork::mice::CENTRE_PLATE.for_models(&[
        "ROCCAT Burst Core",
        "ROCCAT Burst Pro",
        "ROCCAT Burst Pro Air",
    ]),
    ngine_ui::artwork::mice::COMPACT_GRIP.for_models(&[
        "ROCCAT Kain 100 AIMO",
        "ROCCAT Kain 120 AIMO",
        "ROCCAT Kain 200 AIMO",
    ]),
    ngine_ui::artwork::mice::LOW_SWITCH.for_models(&["ROCCAT Kiro"]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["ROCCAT Savu"]),
    ngine_ui::artwork::mice::RIGHT_SLEEK.for_models(&[
        "ROCCAT Kone Pure Owl-Eye",
        "ROCCAT Kone Pure SE",
        "ROCCAT Kone Pure SEL",
        "ROCCAT Kone Pure Ultra",
        "ROCCAT Pure SEL",
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/pure-air.svg")),
    )
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.49799, 0.15083)),
        (MouseButton::Middle, Place::right(0.49799, 0.20239)),
        (MouseButton::WheelDown, Place::right(0.49799, 0.25395)),
        (MouseButton::Forward, Place::left(0.27403, 0.35924)),
        (MouseButton::Back, Place::left(0.26158, 0.49598)),
        (MouseButton::Left, Place::left(0.36851, 0.20239)),
        (MouseButton::Right, Place::right(0.62887, 0.20239)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.49799, 0.20239)),
        (LightZone::Logo, Place::right(0.49219, 0.87656)),
    ])
    .for_models(&["ROCCAT Pure Air"]),
    ngine_ui::artwork::mice::RIGHT_TAPER.for_models(&[
        "ROCCAT Kone Air",
        "ROCCAT Kone Pro",
        "ROCCAT Kone Pro Air",
    ]),
    ngine_ui::artwork::mice::SIDE_KEYPAD_SLIM.for_models(&["ROCCAT Nyth"]),
    ngine_ui::artwork::mice::SPLIT_WINGS.for_models(&["ROCCAT Leadr", "ROCCAT Tyon"]),
];
