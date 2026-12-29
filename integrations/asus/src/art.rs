//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Mouse,
        &[
            "ROG Chakram",
            "ROG Chakram Core",
            "ROG Chakram II",
            "ROG Chakram X",
        ],
        (640., 640.),
        Picture::Svg(include_str!("../art/chakram.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.51713, 0.22004)),
        (MouseButton::Middle, Place::right(0.51713, 0.2716)),
        (MouseButton::WheelDown, Place::right(0.51713, 0.32317)),
        (MouseButton::Extra(1), Place::left(0.28807, 0.25305)),
        (MouseButton::Extra(2), Place::left(0.30213, 0.25305)),
        (MouseButton::Extra(3), Place::left(0.2894, 0.39294)),
        (MouseButton::Extra(4), Place::left(0.30346, 0.39294)),
        (MouseButton::Left, Place::left(0.3937, 0.2716)),
        (MouseButton::Right, Place::right(0.63386, 0.2716)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.51713, 0.2716)),
        (LightZone::Top, Place::right(0.65702, 0.10031)),
        (LightZone::Logo, Place::right(0.50856, 0.83974)),
    ]),
    ngine_ui::artwork::audio::AUDIO_CABLED_EARBUDS.for_models(&["ROG Cetra RGB"]),
    ngine_ui::artwork::audio::AUDIO_D_CUP.for_models(&[
        "ROG Delta II",
        "ROG Delta II KJP",
        "ROG Delta II PBZ",
        "ROG Delta II X",
        "ROG Delta S",
    ]),
    ngine_ui::artwork::audio::AUDIO_HOOK_EARBUDS.for_models(&["ROG Cetra Open Wireless"]),
    ngine_ui::artwork::audio::AUDIO_MINI_ADAPTER.for_models(&["ROG Clavis"]),
    ngine_ui::artwork::audio::AUDIO_OPEN_BACK.for_models(&["ROG Kithara"]),
    ngine_ui::artwork::audio::AUDIO_PELTA_OVAL.for_models(&["ROG Pelta", "ROG Pelta Core"]),
    ngine_ui::artwork::audio::AUDIO_POCKET_CASE
        .for_models(&["ROG Cetra True Wireless II OLED Case"]),
    ngine_ui::artwork::audio::AUDIO_STEM_EARBUDS.for_models(&[
        "ROG Cetra True Wireless II OLED",
        "ROG Cetra True Wireless SpeedNova",
    ]),
    ngine_ui::artwork::audio::AUDIO_WEDGE_SHELL
        .for_models(&["ROG Strix Go 2.4", "ROG Strix Go 2.4 Electro Punk"]),
    ngine_ui::artwork::audio::AUDIO_WING_BAR.for_models(&["ROG Gjallar"]),
    ngine_ui::artwork::keys::KEY_COMPACT75_STRIP.for_models(&["ROG Falchion Ace 75 HE"]),
    ngine_ui::artwork::keys::KEY_COMPACT_EDGE.for_models(&[
        "ROG Falchion",
        "ROG Falchion Ace",
        "ROG Falchion Ace HE Wireless",
        "ROG Falchion Ace HFX",
        "ROG Falchion Ace HFX ZywOo Edition",
    ]),
    ngine_ui::artwork::keys::KEY_COMPACT_STRIP.for_models(&["ROG Falchion RX Low Profile"]),
    ngine_ui::artwork::keys::KEY_FULL_BADGE.for_models(&[
        "Sagaris GK1100",
        "TUF Gaming K4 Magnetic",
        "TUF Gaming K4 Mechanical / Deluxe",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_DOCKED.for_models(&["ROG Claymore", "ROG Claymore II"]),
    ngine_ui::artwork::keys::KEY_FULL_FLARE.for_models(&[
        "ROG Strix Flare",
        "ROG Strix Flare Call of Duty Edition",
        "ROG Strix Flare PNK LTD",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_MATRIX
        .for_models(&["ROG Strix Flare II", "ROG Strix Flare II Animate"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_TOP.for_models(&["TUF Gaming K5"]),
    ngine_ui::artwork::keys::KEY_FULL_PLATE.for_models(&[
        "ROG Strix Scope",
        "ROG Strix Scope NX Wireless Deluxe",
        "ROG Strix Scope RX",
        "ROG Strix Scope RX EVA Edition",
        "ROG Strix Scope RX EVA-02 Edition",
        "TUF Gaming K3",
        "TUF Gaming K7",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_ROLL_BADGE
        .for_models(&["ROG Strix Scope II", "ROG Strix Scope II RX"]),
    ngine_ui::artwork::keys::KEY_FULL_SLIM.for_models(&["ProArt Keyboard KD300"]),
    ngine_ui::artwork::keys::KEY_FULL_TOP_DIAL.for_models(&["TUF Gaming K1"]),
    ngine_ui::artwork::keys::KEY_KNOB75_LOW
        .for_models(&["TX75 Analog Gaming Keyboard", "TX75 Core Gaming Keyboard"]),
    ngine_ui::artwork::keys::KEY_SCREEN75_SIDE.for_models(&[
        "ROG Azoth",
        "ROG Azoth Extreme",
        "ROG Azoth Extreme Edition 20",
        "ROG Azoth Extreme Special Edition",
        "ROG Azoth II",
        "ROG Azoth X",
    ]),
    ngine_ui::artwork::keys::KEY_SCREEN96_BADGE.for_models(&[
        "TUF Gaming K3 Gen II",
        "TUF Gaming K3 Gen II Miku Edition",
        "TX98",
    ]),
    ngine_ui::artwork::keys::KEY_SCREEN96_ROLL.for_models(&[
        "ROG Strix Morph 96 Wireless",
        "ROG Strix Morph 96 Wireless PBZ",
        "ROG Strix Morph 96 X Wireless",
        "ROG Strix Scope II 96 RX Wireless",
        "ROG Strix Scope II 96 Wireless",
    ]),
    ngine_ui::artwork::keys::KEY_SCREEN96_SIDE.for_models(&["ROG Azoth 96 HE"]),
    ngine_ui::artwork::keys::KEY_SPLIT75_WHEEL.for_models(&["ROG Falcata"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_BADGE.for_models(&[
        "ROG Strix Scope RX TKL Wireless Deluxe",
        "ROG Strix Scope TKL",
        "ROG Strix Scope TKL PNK LTD",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_STRIP.for_models(&["ROG Falchion Ace TKL HE Wireless"]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/strix-evolve.svg")),
    )
    .buttons(&[
        (MouseButton::Left, Place::left(0.39, 0.18)),
        (MouseButton::Right, Place::right(0.61, 0.18)),
        (MouseButton::WheelUp, Place::right(0.5, 0.13)),
        (MouseButton::Middle, Place::right(0.5, 0.17)),
        (MouseButton::WheelDown, Place::right(0.5, 0.21)),
        (MouseButton::Dpi, Place::right(0.5, 0.27)),
        (MouseButton::Forward, Place::left(0.29, 0.35)),
        (MouseButton::Back, Place::left(0.28, 0.47)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.5, 0.17)),
        (LightZone::Logo, Place::right(0.586, 0.694)),
    ])
    .for_models(&["ROG Strix Evolve"]),
    ngine_ui::artwork::mice::BALANCED_RAILS.for_models(&["ROG Pugio", "ROG Pugio II"]),
    ngine_ui::artwork::mice::BALANCED_VEE.for_models(&[
        "ROG Strix Impact",
        "ROG Strix Impact II",
        "ROG Strix Impact II Electro Punk",
        "ROG Strix Impact II Moonlight White",
        "ROG Strix Impact II Wireless",
        "ROG Strix Impact III",
        "ROG Strix Impact III Wireless",
        "TUF Gaming M4 Wireless",
        "TUF Gaming M5",
    ]),
    ngine_ui::artwork::mice::FLARED_SWITCH.for_models(&[
        "ROG Strix Carry",
        "TUF Gaming M3",
        "TUF Gaming M3 Gen II",
    ]),
    ngine_ui::artwork::mice::LONG_GRIP.for_models(&["ROG GX860 Buzzard"]),
    ngine_ui::artwork::mice::POLYGON_WING.for_models(&[
        "ROG Spatha",
        "ROG Spatha X",
        "ROG Spatha X 65K",
    ]),
    ngine_ui::artwork::mice::RIGHT_GLOW.for_models(&[
        "ROG Gladius II",
        "ROG Gladius II Core",
        "ROG Gladius II Origin",
        "ROG Gladius II Origin COD",
        "ROG Gladius II Origin PNK LTD",
        "ROG Gladius II Wireless",
        "ROG Gladius II Wireless / Strix Impact II GUNDAM",
    ]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&[
        "ROG Keris",
        "ROG Keris II Ace",
        "ROG Keris II Origin",
        "ROG Keris II Origin KJP",
        "ROG Keris Wireless",
        "ROG Keris Wireless AimPoint",
        "ROG Keris Wireless EVA Edition",
    ]),
    ngine_ui::artwork::mice::RIGHT_TAPER
        .for_models(&["ROG Gladius IV Ace", "ROG Gladius IV Ace Max"]),
    ngine_ui::artwork::mice::RIGHT_VEE.for_models(&[
        "ROG Gladius III",
        "ROG Gladius III Core",
        "ROG Gladius III Wireless",
        "ROG Gladius III Wireless AimPoint",
        "ROG Gladius III Wireless AimPoint EVA-02 Edition",
    ]),
    ngine_ui::artwork::mice::ROUND_BACK.for_models(&[
        "ROG Harpe Ace Aim Lab Edition",
        "ROG Harpe Ace Extreme",
        "ROG Harpe Ace Mini",
    ]),
    ngine_ui::artwork::mice::SLIM_SPLIT.for_models(&[
        "ROG Harpe II Ace",
        "ROG Harpe II Ace Mini",
        "ROG Harpe II Ace Mini Demon1 Edition",
        "ROG Harpe II Ace PBZ",
        "ROG Harpe II Extreme Edition 20",
        "ROG Harpe Mini Core",
        "TUF Gaming Mini Miku Edition",
        "TX Gaming Mouse",
        "TX Gaming Mouse Mini",
    ]),
    ngine_ui::artwork::mice::THUMB_REST.for_models(&["Mouse MD200", "ProArt Mouse MD301"]),
    ngine_ui::artwork::mice::TRIANGLE_VENTS.for_models(&["TUF Gaming M4 Air"]),
];
