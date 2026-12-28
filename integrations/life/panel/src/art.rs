//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyBank, KeyLayout, Keys, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Wheel,
        &["G29"],
        (716., 680.),
        Picture::Svg(include_str!("../art/g29.svg")),
    ),
    Artwork::new(
        DeviceKind::Mouse,
        &["G300"],
        (590., 1000.),
        Picture::Svg(include_str!("../art/g300.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.30926, 0.212)),
        (MouseButton::Right, Place::right(0.6963, 0.212)),
        (MouseButton::WheelUp, Place::right(0.5, 0.186)),
        (MouseButton::WheelDown, Place::right(0.5, 0.286)),
        (MouseButton::Middle, Place::left(0.5, 0.236)),
        (MouseButton::Dpi, Place::right(0.5, 0.36)),
    ])
    .zones(&[
        (LightZone::Left, Place::left(0.24815, 0.512)),
        (LightZone::Right, Place::right(0.75185, 0.512)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G402"],
        (557., 1000.),
        Picture::Svg(include_str!("../art/g402.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.37407, 0.216)),
        (MouseButton::Right, Place::right(0.76111, 0.216)),
        (MouseButton::WheelUp, Place::right(0.56481, 0.19)),
        (MouseButton::WheelDown, Place::right(0.56481, 0.29)),
        (MouseButton::Middle, Place::left(0.56481, 0.24)),
        (MouseButton::Forward, Place::left(0.16296, 0.424)),
        (MouseButton::Back, Place::left(0.16296, 0.538)),
        (MouseButton::Sniper, Place::left(0.12963, 0.607)),
    ])
    .zones(&[
        (LightZone::Extra(1), Place::left(0.25926, 0.498)),
        (LightZone::Logo, Place::right(0.56481, 0.752)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G502 X PLUS"],
        (600., 1000.),
        Picture::Svg(include_str!("../art/g502x.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.37778, 0.239)),
        (MouseButton::Right, Place::right(0.76481, 0.239)),
        (MouseButton::WheelUp, Place::right(0.56852, 0.213)),
        (MouseButton::WheelDown, Place::right(0.56852, 0.313)),
        (MouseButton::Middle, Place::left(0.56852, 0.263)),
        (MouseButton::TiltLeft, Place::left(0.46481, 0.263)),
        (MouseButton::TiltRight, Place::right(0.67222, 0.263)),
        (MouseButton::Dpi, Place::right(0.56852, 0.387)),
        (MouseButton::Forward, Place::left(0.16481, 0.424)),
        (MouseButton::Back, Place::left(0.16481, 0.538)),
        (MouseButton::Sniper, Place::left(0.12963, 0.607)),
    ])
    .zones(&[
        (LightZone::Extra(1), Place::left(0.2537, 0.594)),
        (LightZone::Extra(2), Place::left(0.34259, 0.572)),
        (LightZone::Extra(3), Place::left(0.43148, 0.55)),
        (LightZone::Extra(4), Place::right(0.52037, 0.537)),
        (LightZone::Extra(5), Place::right(0.60926, 0.526)),
        (LightZone::Extra(6), Place::right(0.69815, 0.515)),
        (LightZone::Extra(7), Place::right(0.78704, 0.523)),
        (LightZone::Extra(8), Place::right(0.87593, 0.535)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G502 X", "G502 X LIGHTSPEED"],
        (600., 1000.),
        Picture::Svg(include_str!("../art/g502x-plain.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.37778, 0.239)),
        (MouseButton::Right, Place::right(0.76481, 0.239)),
        (MouseButton::WheelUp, Place::right(0.56852, 0.213)),
        (MouseButton::WheelDown, Place::right(0.56852, 0.313)),
        (MouseButton::Middle, Place::right(0.56852, 0.263)),
        (MouseButton::TiltLeft, Place::left(0.46481, 0.263)),
        (MouseButton::TiltRight, Place::right(0.67222, 0.263)),
        (MouseButton::Dpi, Place::right(0.56852, 0.387)),
        (MouseButton::Forward, Place::left(0.16481, 0.424)),
        (MouseButton::Back, Place::left(0.16481, 0.538)),
        (MouseButton::Sniper, Place::left(0.12963, 0.607)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5, 0.714))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G600"],
        (678., 1000.),
        Picture::Svg(include_str!("../art/g600.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.28761, 0.204)),
        (MouseButton::Right, Place::right(0.62094, 0.215)),
        (MouseButton::Middle, Place::right(0.4764, 0.218)),
        (MouseButton::TiltLeft, Place::left(0.39233, 0.219)),
        (MouseButton::TiltRight, Place::right(0.559, 0.219)),
        (MouseButton::WheelUp, Place::right(0.4764, 0.171)),
        (MouseButton::WheelDown, Place::right(0.4764, 0.267)),
        (MouseButton::Extra(6), Place::right(0.83481, 0.289)),
        (MouseButton::Extra(7), Place::right(0.4823, 0.334)),
        (MouseButton::Extra(8), Place::right(0.4882, 0.386)),
        (
            MouseButton::Side {
                panel: 12,
                number: 1,
            },
            Place::left(0.13127, 0.398),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 2,
            },
            Place::left(0.19912, 0.396),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 3,
            },
            Place::left(0.26696, 0.386),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 4,
            },
            Place::left(0.12242, 0.489),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 5,
            },
            Place::left(0.19027, 0.483),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 6,
            },
            Place::left(0.25811, 0.477),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 7,
            },
            Place::left(0.12684, 0.585),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 8,
            },
            Place::left(0.19469, 0.579),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 9,
            },
            Place::left(0.26254, 0.573),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 10,
            },
            Place::left(0.14159, 0.675),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 11,
            },
            Place::left(0.20944, 0.669),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 12,
            },
            Place::left(0.27729, 0.663),
        ),
    ])
    .zones(&[(LightZone::Left, Place::left(0.19322, 0.514))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G705"],
        (645., 1000.),
        Picture::Svg(include_str!("../art/g705.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.34259, 0.217)),
        (MouseButton::Right, Place::right(0.72963, 0.217)),
        (MouseButton::WheelUp, Place::right(0.53333, 0.191)),
        (MouseButton::WheelDown, Place::right(0.53333, 0.291)),
        (MouseButton::Middle, Place::left(0.53333, 0.241)),
        (MouseButton::Dpi, Place::right(0.53333, 0.365)),
        (MouseButton::Forward, Place::left(0.12778, 0.345)),
        (MouseButton::Back, Place::left(0.12778, 0.459)),
    ])
    .zones(&[
        (LightZone::Left, Place::left(0.18704, 0.591)),
        (LightZone::Right, Place::right(0.86111, 0.594)),
        (LightZone::Middle, Place::left(0.52222, 0.641)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G Pro Wireless"],
        (516., 1000.),
        Picture::Svg(include_str!("../art/gpw.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.30926, 0.194)),
        (MouseButton::Right, Place::right(0.6963, 0.194)),
        (MouseButton::WheelUp, Place::right(0.5, 0.168)),
        (MouseButton::WheelDown, Place::right(0.5, 0.268)),
        (MouseButton::Middle, Place::left(0.5, 0.218)),
        (MouseButton::Forward, Place::left(0.1, 0.345)),
        (MouseButton::Back, Place::left(0.1, 0.459)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5, 0.714))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G102/G203 LIGHTSYNC", "G203", "G PRO", "G PRO HERO"],
        (548., 1000.),
        Picture::Svg(include_str!("../art/egg.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.30926, 0.218)),
        (MouseButton::Right, Place::right(0.6963, 0.218)),
        (MouseButton::WheelUp, Place::right(0.5, 0.192)),
        (MouseButton::WheelDown, Place::right(0.5, 0.292)),
        (MouseButton::Middle, Place::left(0.5, 0.242)),
        (MouseButton::Dpi, Place::right(0.5, 0.366)),
        (MouseButton::Forward, Place::left(0.07407, 0.345)),
        (MouseButton::Back, Place::left(0.07407, 0.459)),
    ])
    .zones(&[
        (LightZone::Left, Place::left(0.15, 0.58)),
        (LightZone::Right, Place::right(0.86111, 0.594)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G302", "G303"],
        (542., 1000.),
        Picture::Svg(include_str!("../art/kite.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.30926, 0.211)),
        (MouseButton::Right, Place::right(0.6963, 0.211)),
        (MouseButton::WheelUp, Place::right(0.5, 0.185)),
        (MouseButton::WheelDown, Place::right(0.5, 0.285)),
        (MouseButton::Middle, Place::left(0.5, 0.235)),
        (MouseButton::Dpi, Place::right(0.5, 0.359)),
        (MouseButton::Forward, Place::left(0.07963, 0.345)),
        (MouseButton::Back, Place::left(0.07963, 0.459)),
    ])
    .zones(&[
        (LightZone::Left, Place::left(0.15, 0.58)),
        (LightZone::Right, Place::right(0.86111, 0.594)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G403 Prodigy", "G403 HERO"],
        (551., 1000.),
        Picture::Svg(include_str!("../art/g403-wired.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.34074, 0.214)),
        (MouseButton::Right, Place::right(0.72778, 0.214)),
        (MouseButton::WheelUp, Place::right(0.53148, 0.188)),
        (MouseButton::WheelDown, Place::right(0.53148, 0.288)),
        (MouseButton::Middle, Place::right(0.53148, 0.238)),
        (MouseButton::Dpi, Place::right(0.53148, 0.396)),
        (MouseButton::Forward, Place::left(0.12593, 0.345)),
        (MouseButton::Back, Place::left(0.12593, 0.459)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.53148, 0.238)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G403 Wireless", "G703", "G703 HERO"],
        (551., 1000.),
        Picture::Svg(include_str!("../art/g403.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.34074, 0.214)),
        (MouseButton::Right, Place::right(0.72778, 0.214)),
        (MouseButton::WheelUp, Place::right(0.53148, 0.188)),
        (MouseButton::WheelDown, Place::right(0.53148, 0.288)),
        (MouseButton::Middle, Place::right(0.53148, 0.238)),
        (MouseButton::Dpi, Place::right(0.53148, 0.396)),
        (MouseButton::Forward, Place::left(0.12593, 0.345)),
        (MouseButton::Back, Place::left(0.12593, 0.459)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.53148, 0.238)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G502 LIGHTSPEED"],
        (540., 1000.),
        Picture::Svg(include_str!("../art/g502.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.37222, 0.247)),
        (MouseButton::Right, Place::right(0.77037, 0.248)),
        (MouseButton::Middle, Place::left(0.57593, 0.289)),
        (MouseButton::WheelUp, Place::right(0.57593, 0.245)),
        (MouseButton::WheelDown, Place::right(0.57593, 0.339)),
        (MouseButton::TiltLeft, Place::left(0.4463, 0.294)),
        (MouseButton::TiltRight, Place::right(0.70741, 0.294)),
        (MouseButton::Extra(8), Place::left(0.20926, 0.258)),
        (MouseButton::Extra(7), Place::left(0.2037, 0.355)),
        (MouseButton::Extra(9), Place::right(0.58333, 0.498)),
        (MouseButton::Dpi, Place::right(0.58333, 0.498)),
        (MouseButton::Back, Place::left(0.17963, 0.629)),
        (MouseButton::Forward, Place::left(0.14444, 0.479)),
        (MouseButton::Sniper, Place::left(0.07407, 0.564)),
    ])
    .zones(&[
        (LightZone::Logo, Place::left(0.4037, 0.688)),
        (LightZone::Extra(1), Place::left(0.19815, 0.531)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G502 HERO", "G502", "G502 Proteus Spectrum"],
        (540., 1000.),
        Picture::Svg(include_str!("../art/g502-hero.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.37222, 0.247)),
        (MouseButton::Right, Place::right(0.77037, 0.248)),
        (MouseButton::Middle, Place::left(0.57593, 0.289)),
        (MouseButton::WheelUp, Place::right(0.57593, 0.245)),
        (MouseButton::WheelDown, Place::right(0.57593, 0.339)),
        (MouseButton::TiltLeft, Place::left(0.4463, 0.294)),
        (MouseButton::TiltRight, Place::right(0.70741, 0.294)),
        (MouseButton::Extra(8), Place::left(0.20926, 0.258)),
        (MouseButton::Extra(7), Place::left(0.2037, 0.355)),
        (MouseButton::Extra(9), Place::right(0.58333, 0.498)),
        (MouseButton::Dpi, Place::right(0.58333, 0.498)),
        (MouseButton::Back, Place::left(0.17963, 0.629)),
        (MouseButton::Forward, Place::left(0.14444, 0.479)),
        (MouseButton::Sniper, Place::left(0.07407, 0.564)),
    ])
    .zones(&[
        (LightZone::Logo, Place::left(0.4037, 0.688)),
        (LightZone::Extra(1), Place::left(0.19815, 0.531)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G900", "G903", "G903 HERO"],
        (522., 1000.),
        Picture::Svg(include_str!("../art/g900.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.30926, 0.205)),
        (MouseButton::Right, Place::right(0.6963, 0.205)),
        (MouseButton::WheelUp, Place::right(0.5, 0.179)),
        (MouseButton::WheelDown, Place::right(0.5, 0.279)),
        (MouseButton::Middle, Place::left(0.5, 0.229)),
        (MouseButton::TiltLeft, Place::left(0.3963, 0.229)),
        (MouseButton::TiltRight, Place::right(0.6037, 0.229)),
        (MouseButton::Dpi, Place::right(0.5, 0.353)),
        (MouseButton::Forward, Place::left(0.14074, 0.345)),
        (MouseButton::Back, Place::left(0.14074, 0.459)),
    ])
    .zones(&[
        (LightZone::Extra(1), Place::right(0.5, 0.576)),
        (LightZone::Logo, Place::right(0.5, 0.714)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G9", "G9x", "G9x MW3 Edition"],
        (663., 1000.),
        Picture::Svg(include_str!("../art/g9.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.41481, 0.225)),
        (MouseButton::Right, Place::right(0.80185, 0.225)),
        (MouseButton::WheelUp, Place::right(0.60556, 0.199)),
        (MouseButton::WheelDown, Place::right(0.60556, 0.299)),
        (MouseButton::Middle, Place::left(0.60556, 0.249)),
        (MouseButton::TiltLeft, Place::left(0.50185, 0.249)),
        (MouseButton::TiltRight, Place::right(0.70926, 0.249)),
        (MouseButton::Dpi, Place::left(0.40185, 0.385)),
        (MouseButton::Forward, Place::left(0.14259, 0.345)),
        (MouseButton::Back, Place::left(0.14259, 0.459)),
    ])
    .zones(&[(LightZone::Extra(1), Place::left(0.41852, 0.446))]),
    Artwork::new(
        DeviceKind::Keyboard,
        &["G PRO"],
        (902., 342.),
        Picture::Svg(include_str!("../art/pro-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.09942,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["G915"],
        (1164., 365.),
        Picture::Keyboard {
            shell: include_str!("../art/g915.svg"),
            bank: KeyBank {
                x: 0.01375,
                y: 0.29863,
                width: 0.0378,
                height: 0.11781,
                step: 0.13151,
                labels: &["G1", "G2", "G3", "G4", "G5"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.06443,
        y: 0.16712,
        width: 0.92784,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["G815"],
        (1164., 365.),
        Picture::Keyboard {
            shell: include_str!("../art/g815-g915.svg"),
            bank: KeyBank {
                x: 0.01375,
                y: 0.29863,
                width: 0.0378,
                height: 0.11781,
                step: 0.13151,
                labels: &["G1", "G2", "G3", "G4", "G5"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.06443,
        y: 0.16712,
        width: 0.92784,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    ngine_ui::artwork::audio::AUDIO_ANGLED_PAIR.for_models(&["G560"]),
    ngine_ui::artwork::audio::AUDIO_COMPACT_OVAL.for_models(&["G325 LIGHTSPEED"]),
    ngine_ui::artwork::audio::AUDIO_GIMBAL_DISC.for_models(&["G PRO"]),
    ngine_ui::artwork::audio::AUDIO_HINGED_SQUARE
        .for_models(&["G35", "G430", "G431", "G432", "G433", "G533", "G930"]),
    ngine_ui::artwork::audio::AUDIO_NECK_LOOP.for_models(&["G330"]),
    ngine_ui::artwork::audio::AUDIO_PISTON_SQUARE.for_models(&["ASTRO A50 Gen 5"]),
    ngine_ui::artwork::audio::AUDIO_STRAP_SQUARE.for_models(&[
        "ASTRO A20 X LIGHTSPEED",
        "ASTRO A20 X USB",
        "G522 LIGHTSPEED",
        "G535",
        "G733",
    ]),
    ngine_ui::artwork::audio::AUDIO_STUDIO_BADGE.for_models(&[
        "G PRO X",
        "G PRO X 2",
        "G PRO X 2 LIGHTSPEED",
        "G PRO X 3 LIGHTSPEED",
        "G PRO X Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_WING_SQUARE.for_models(&["G633", "G635", "G933", "G935"]),
    ngine_ui::artwork::desk::WHEEL_DARK.for_models(&["G923"]),
    ngine_ui::artwork::desk::WHEEL_DIAL.for_models(&["Driving Force GT"]),
    ngine_ui::artwork::desk::WHEEL_PAIR.for_models(&["G25"]),
    ngine_ui::artwork::desk::WHEEL_SIX.for_models(&["G27"]),
    ngine_ui::artwork::keys::KEY_COMPACT75_PAD_RAIL_WIDE.for_models(&["K400", "K400 Plus"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_MEDIA_PRO.for_models(&[
        "G11",
        "G710+",
        "G910 Orion Spark",
        "G910 Orion Spectrum",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_DISPLAY_MEDIA_BANK
        .for_models(&["G15", "G15 v2", "G19", "G510"]),
    ngine_ui::artwork::keys::KEY_FULL_LOW_FLAT.for_models(&["MX Keys"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_FLAT.for_models(&["G213 Prodigy", "G610", "G810"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_GLINE_BANK_LOW_RADIO
        .for_models(&["G915 X", "G915 X LIGHTSPEED"]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE.for_models(&[
        "G316",
        "G316 X",
        "G413",
        "G512 SE",
        "G512/G513",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE_MEDIA_BANK.for_models(&["G105", "G110"]),
    ngine_ui::artwork::keys::KEY_HAND.for_models(&["G13"]),
    ngine_ui::artwork::keys::KEY_MINI_WIDE.for_models(&["PRO X 60"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FLAT_LOW.for_models(&[
        "G515 LIGHTSPEED TKL",
        "G515 Rapid TKL",
        "G515 TKL",
        "G517 LIGHTSPEED TKL",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_MEDIA_FLAT.for_models(&[
        "G713",
        "G715",
        "PRO X TKL",
        "PRO X TKL Rapid",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_MEDIA_GLINE_LOW_RADIO
        .for_models(&["G915 TKL", "G915 X LIGHTSPEED TKL"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&["G410"]),
    ngine_ui::artwork::mice::DIAMOND_BACK.for_models(&["G303 Shroud Edition"]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["M500s"]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&["PRO X 2 DEX"]),
    ngine_ui::artwork::mice::ROUND_BACK.for_models(&[
        "PRO 2 LIGHTSPEED",
        "PRO X 2 SUPERSTRIKE",
        "PRO X SUPERLIGHT",
        "PRO X SUPERLIGHT 2",
        "PRO X SUPERLIGHT 2c",
    ]),
    ngine_ui::artwork::mice::ROUND_SWITCH.for_models(&["G100s", "G3"]),
    ngine_ui::artwork::mice::SIDE_BANK.for_models(&["G700", "G700s"]),
    ngine_ui::artwork::mice::SMALL_OVAL.for_models(&["G304 X LIGHTSPEED", "G305 X SUPERLIGHT"]),
    ngine_ui::artwork::mice::WAVE_GRIP
        .for_models(&["G400", "G400s", "G5", "G500", "G500s", "MX518"]),
];
