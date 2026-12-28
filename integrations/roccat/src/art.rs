//! Passive enclosures for this integration.
use ngine_ui::artwork::Artwork;

pub const ALL: &[Artwork] = &[
    ngine_ui::artwork::audio::AUDIO_DUAL_WIRE
        .for_models(&["ROCCAT Elo 7.1 Air", "ROCCAT Elo 7.1 USB"]),
    ngine_ui::artwork::audio::AUDIO_GIMBAL_DISC.for_models(&["ROCCAT Khan AIMO"]),
    ngine_ui::artwork::audio::AUDIO_MIXER_BASE.for_models(&["ROCCAT Torch"]),
    ngine_ui::artwork::audio::AUDIO_SWING_BOOM.for_models(&["Turtle Beach Stealth 600 Gen 3"]),
    ngine_ui::artwork::audio::AUDIO_WING_SQUARE
        .for_models(&["ROCCAT Syn Max Air", "ROCCAT Syn Pro Air"]),
    ngine_ui::artwork::desk::PAD_DOCK.for_models(&["ROCCAT Kone XP Air Dock"]),
    ngine_ui::artwork::desk::PAD_SOFT.for_models(&["ROCCAT Sense AIMO"]),
    ngine_ui::artwork::desk::PAD_SOFT_XL.for_models(&["ROCCAT Sense AIMO XXL"]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW_SIDES
        .for_models(&["ROCCAT Vulcan II Mini", "ROCCAT Vulcan II Mini Air"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_MEDIA_PRO.for_models(&[
        "ROCCAT Horde",
        "ROCCAT Horde AIMO",
        "ROCCAT Ryos MK",
        "ROCCAT Ryos MK FX",
        "ROCCAT Ryos MK Glow",
        "ROCCAT Ryos MK Pro",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_CHIN.for_models(&["ROCCAT Magma"]),
    ngine_ui::artwork::keys::KEY_FULL_INLINE_KNOB_FLAT.for_models(&[
        "ROCCAT Pyro",
        "ROCCAT Vulcan 100 AIMO",
        "ROCCAT Vulcan 120 AIMO",
        "ROCCAT Vulcan 80",
        "ROCCAT Vulcan II",
        "ROCCAT Vulcan II Max",
        "ROCCAT Vulcan Pro",
        "Turtle Beach Vulcan II",
    ]),
    ngine_ui::artwork::keys::KEY_HAND.for_models(&["Turtle Beach Command Series KP7"]),
    ngine_ui::artwork::keys::KEY_MEDIATKL_INLINE_KNOB_FLAT
        .for_models(&["ROCCAT Vulcan TKL", "ROCCAT Vulcan TKL Pro"]),
    ngine_ui::artwork::keys::KEY_MEDIATKL_INLINE_ROLL_FLAT.for_models(&[
        "Turtle Beach Vulcan II TKL",
        "Turtle Beach Vulcan II TKL Pro",
    ]),
    ngine_ui::artwork::keys::KEY_MINI_WIDE.for_models(&["ROCCAT Magma Mini"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL
        .for_models(&["ROCCAT Ryos TKL", "ROCCAT Ryos TKL Pro"]),
    ngine_ui::artwork::mice::ANGLED_RAILS.for_models(&[
        "ROCCAT Kone AIMO",
        "ROCCAT Kone AIMO Remastered",
        "ROCCAT Kone EMP",
        "ROCCAT Kone XP",
        "ROCCAT Kone XP Air",
    ]),
    ngine_ui::artwork::mice::BALANCED_SWITCH.for_models(&["ROCCAT Kova", "ROCCAT Kova AIMO"]),
    ngine_ui::artwork::mice::COMPACT_GRIP.for_models(&[
        "ROCCAT Kain 100 AIMO",
        "ROCCAT Kain 120 AIMO",
        "ROCCAT Kain 200 AIMO",
    ]),
    ngine_ui::artwork::mice::LOW_SWITCH.for_models(&[
        "ROCCAT Burst Core",
        "ROCCAT Burst Pro",
        "ROCCAT Burst Pro Air",
        "ROCCAT Kiro",
    ]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["ROCCAT Savu"]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&[
        "ROCCAT Kone Air",
        "ROCCAT Kone Pro",
        "ROCCAT Kone Pro Air",
        "ROCCAT Kone Pure Owl-Eye",
        "ROCCAT Kone Pure SE",
        "ROCCAT Kone Pure SEL",
        "ROCCAT Kone Pure Ultra",
        "ROCCAT Pure Air",
        "ROCCAT Pure SEL",
    ]),
    ngine_ui::artwork::mice::SIDE_KEYPAD.for_models(&["ROCCAT Nyth"]),
    ngine_ui::artwork::mice::SPLIT_WINGS.for_models(&["ROCCAT Leadr", "ROCCAT Tyon"]),
];
