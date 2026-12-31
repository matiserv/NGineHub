//! Rysunki modeli HyperX.

use ngine_core::device::LightZone;
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Part, Picture, Place},
};

/// QuadCast 2 i QuadCast 2 S mają tę samą obudowę. Starsze modele inną.
pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Microphone,
        &["QuadCast 2"],
        (430., 1010.),
        Picture::Svg(include_str!("../art/quadcast-2.svg")),
    )
    .parts(&[
        (Part::Mute, Place::left(0.5, 0.013)),
        (Part::Microphone, Place::right(0.5, 0.2)),
        // Jedno pokrętło zmienia wzmocnienie i charakterystykę.
        (Part::Gain, Place::left(0.444, 0.674)),
        (Part::Pattern, Place::right(0.556, 0.674)),
    ])
    .zones(&[
        (LightZone::Top, Place::left(0.5, 0.139)),
        (LightZone::Bottom, Place::left(0.5, 0.31)),
    ]),
    ngine_ui::artwork::audio::AUDIO_ANGLED_YOKE.for_models(&[
        "Cloud III",
        "Cloud III (2026)",
        "Cloud III S Wireless",
        "Cloud III Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_COMPACT_YOKE.for_models(&["SoloCast"]),
    ngine_ui::artwork::audio::AUDIO_CROSS_YOKE.for_models(&[
        "Cloud II Core Wireless",
        "Cloud II Wireless",
        "Cloud II Wireless DTS",
    ]),
    ngine_ui::artwork::audio::AUDIO_GIMBAL_DISC.for_models(&["HyperX Słuchawki HyperX"]),
    ngine_ui::artwork::audio::AUDIO_HINGED_OVAL.for_models(&["Cloud Mix 2"]),
    ngine_ui::artwork::audio::AUDIO_LOW_SHOCK.for_models(&["DuoCast"]),
    ngine_ui::artwork::audio::AUDIO_SHOCK_LATTICE.for_models(&["QuadCast S"]),
    ngine_ui::artwork::audio::AUDIO_SLOTTED_YOKE.for_models(&[
        "Cloud Alpha 2 Wireless",
        "Cloud Alpha S",
        "Cloud Alpha Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_SPLIT_SHELL.for_models(&[
        "Cloud Flight 2",
        "Cloud Flight S",
        "Cloud Flight Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_STEM_EARBUDS
        .for_models(&["Cloud MIX Buds", "Cloud Mix Buds 2"]),
    ngine_ui::artwork::audio::AUDIO_SWING_BOOM.for_models(&[
        "Cloud Core Wireless",
        "Cloud Stinger 2 Wireless",
        "Cloud Stinger Core 7.1",
        "Cloud Stinger Core Wireless",
        "Cloud Stinger S",
    ]),
    ngine_ui::artwork::desk::PAD_FRAME.for_models(&["FURY Ultra"]),
    ngine_ui::artwork::desk::PAD_HUB_XL.for_models(&["Pulsefire Mat RGB"]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW.for_models(&["Alloy Origins 65", "Origins 2 65"]),
    ngine_ui::artwork::keys::KEY_FULL_BADGE.for_models(&[
        "Alloy FPS RGB",
        "Alloy MKW100",
        "Alloy Origins",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_KNOB.for_models(&["Alloy Rise"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_LIGHT.for_models(&["Alloy Elite 2", "Alloy Elite RGB"]),
    ngine_ui::artwork::keys::KEY_KNOB75_WIDE
        .for_models(&["Alloy Rise 75", "Alloy Rise 75 Wireless"]),
    ngine_ui::artwork::keys::KEY_MINI_WIDE.for_models(&["Alloy Origins 60"]),
    ngine_ui::artwork::keys::KEY_SPACED96_SIDE.for_models(&["Eve 1800"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_BADGE.for_models(&["Alloy Origins Core"]),
    ngine_ui::artwork::mice::FLARED_RIDGE.for_models(&["Pulsefire FPS Pro"]),
    ngine_ui::artwork::mice::FRONT_VEE.for_models(&["Pulsefire Saga", "Pulsefire Saga Pro"]),
    ngine_ui::artwork::mice::HONEYCOMB.for_models(&["Pulsefire Haste", "Pulsefire Haste Wireless"]),
    ngine_ui::artwork::mice::LOW_SWITCH.for_models(&[
        "Pulsefire Haste 2",
        "Pulsefire Haste 2 Core Wireless",
        "Pulsefire Haste 2 Mini Wireless",
        "Pulsefire Haste 2 Pro",
        "Pulsefire Haste 2 S Wireless",
        "Pulsefire Haste 2 Wireless",
    ]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["Pulsefire Core"]),
    ngine_ui::artwork::mice::OVAL_RAILS.for_models(&["Pulsefire Surge"]),
    ngine_ui::artwork::mice::PLATE_SPLIT.for_models(&["Pulsefire Fuse Wireless"]),
    ngine_ui::artwork::mice::RIGHT_PLATE.for_models(&["Pulsefire Dart", "Pulsefire Raid"]),
];
