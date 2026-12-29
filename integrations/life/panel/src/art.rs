//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyBank, KeyLayout, Keys, Picture, Place},
};

const fn g502_x(name: &'static [&'static str], shell: &'static str) -> Artwork {
    const BUTTONS: &[(MouseButton, Place)] = &[
        (MouseButton::WheelUp, Place::right(0.54357, 0.21384)),
        (MouseButton::Middle, Place::right(0.54357, 0.2654)),
        (MouseButton::WheelDown, Place::right(0.54357, 0.31696)),
        (MouseButton::Dpi, Place::right(0.54357, 0.389)),
        (MouseButton::TiltLeft, Place::right(0.51388, 0.2654)),
        (MouseButton::TiltRight, Place::right(0.57326, 0.2654)),
        (MouseButton::Forward, Place::left(0.30226, 0.48995)),
        (MouseButton::Back, Place::left(0.31567, 0.60389)),
        (MouseButton::Sniper, Place::left(0.2654, 0.59049)),
        (MouseButton::Extra(8), Place::left(0.347, 0.18)),
        (MouseButton::Extra(7), Place::left(0.325, 0.315)),
        (MouseButton::Extra(9), Place::right(0.54357, 0.462)),
        (MouseButton::Left, Place::left(0.41198, 0.2654)),
        (MouseButton::Right, Place::right(0.6607, 0.2654)),
    ];
    const ZONES: &[(LightZone, Place)] = &[(LightZone::Logo, Place::left(0.41286, 0.60389))];
    Artwork::new(DeviceKind::Mouse, name, (640., 640.), Picture::Svg(shell))
        .catalogue()
        .buttons(BUTTONS)
        .zones(ZONES)
}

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
        (640., 640.),
        Picture::Svg(include_str!("../art/g300.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.50128, 0.17043)),
        (MouseButton::Middle, Place::right(0.50128, 0.22199)),
        (MouseButton::WheelDown, Place::right(0.50128, 0.27355)),
        (MouseButton::Dpi, Place::right(0.50128, 0.35779)),
        (MouseButton::Left, Place::left(0.36148, 0.22199)),
        (MouseButton::Right, Place::right(0.6398, 0.22199)),
    ])
    .zones(&[
        (LightZone::Right, Place::right(0.68064, 0.63452)),
        (LightZone::Left, Place::left(0.31936, 0.63452)),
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
    g502_x(&["G502 X PLUS"], include_str!("../art/g502x.svg")).zones(&[
        (LightZone::Extra(1), Place::left(0.33913, 0.68768)),
        (LightZone::Extra(2), Place::left(0.376, 0.71784)),
        (LightZone::Extra(3), Place::left(0.41286, 0.74466)),
        (LightZone::Extra(4), Place::left(0.47654, 0.75471)),
        (LightZone::Extra(5), Place::right(0.54692, 0.75806)),
        (LightZone::Extra(6), Place::right(0.62065, 0.75806)),
        (LightZone::Extra(7), Place::right(0.68768, 0.71784)),
        (LightZone::Extra(8), Place::right(0.7279, 0.66422)),
        (LightZone::Logo, Place::left(0.41286, 0.60389)),
    ]),
    g502_x(&["G502 X"], include_str!("../art/g502x-wired.svg")),
    g502_x(
        &["G502 X LIGHTSPEED"],
        include_str!("../art/g502x-plain.svg"),
    ),
    Artwork::new(
        DeviceKind::Mouse,
        &["G600"],
        (640., 640.),
        Picture::Svg(include_str!("../art/g600.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::left(0.48282, 0.16636)),
        (MouseButton::Middle, Place::left(0.48282, 0.21792)),
        (MouseButton::WheelDown, Place::left(0.48282, 0.26948)),
        (
            MouseButton::Side {
                panel: 12,
                number: 1,
            },
            Place::left(0.21271, 0.38402),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 2,
            },
            Place::left(0.23848, 0.38402),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 3,
            },
            Place::left(0.26712, 0.38402),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 4,
            },
            Place::left(0.20512, 0.46134),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 5,
            },
            Place::left(0.2309, 0.46134),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 6,
            },
            Place::left(0.25953, 0.46134),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 7,
            },
            Place::left(0.20901, 0.53866),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 8,
            },
            Place::left(0.23478, 0.53866),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 9,
            },
            Place::left(0.26342, 0.53866),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 10,
            },
            Place::left(0.21925, 0.61598),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 11,
            },
            Place::left(0.24502, 0.61598),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 12,
            },
            Place::left(0.27366, 0.61598),
        ),
        (MouseButton::Extra(6), Place::right(0.7291, 0.36683)),
        (MouseButton::Extra(7), Place::left(0.48282, 0.34965)),
        (MouseButton::Extra(8), Place::left(0.48282, 0.41552)),
        (MouseButton::TiltLeft, Place::left(0.45313, 0.21792)),
        (MouseButton::TiltRight, Place::right(0.5125, 0.21792)),
        (MouseButton::Left, Place::left(0.35961, 0.21792)),
        (MouseButton::Right, Place::right(0.63381, 0.21792)),
    ])
    .zones(&[(LightZone::Left, Place::left(0.22794, 0.49857))]),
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
        (MouseButton::Forward, Place::left(0.15, 0.31)),
        (MouseButton::Back, Place::left(0.125, 0.40)),
    ])
    .zones(&[
        (LightZone::Left, Place::left(0.14, 0.61)),
        (LightZone::Right, Place::right(0.86, 0.61)),
        (LightZone::Middle, Place::left(0.5, 0.91)),
        (LightZone::Logo, Place::right(0.5, 0.7)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G Pro Wireless"],
        (640., 640.),
        Picture::Svg(include_str!("../art/gpw.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.5, 0.1679)),
        (MouseButton::Middle, Place::right(0.5, 0.21947)),
        (MouseButton::WheelDown, Place::right(0.5, 0.27103)),
        (MouseButton::Forward, Place::left(0.27857, 0.38501)),
        (MouseButton::Back, Place::left(0.28377, 0.51264)),
        (MouseButton::Left, Place::left(0.37685, 0.21947)),
        (MouseButton::Right, Place::right(0.62315, 0.21947)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5, 0.73504))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["G102/G203 LIGHTSYNC", "G203", "G PRO", "G PRO HERO"],
        (640., 640.),
        Picture::Svg(include_str!("../art/egg.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.5, 0.12071)),
        (MouseButton::Middle, Place::right(0.5, 0.17227)),
        (MouseButton::WheelDown, Place::right(0.5, 0.22383)),
        (MouseButton::Dpi, Place::right(0.5, 0.36217)),
        (MouseButton::Forward, Place::left(0.24396, 0.4173)),
        (MouseButton::Back, Place::left(0.24481, 0.57045)),
        (MouseButton::Left, Place::left(0.36932, 0.17227)),
        (MouseButton::Right, Place::right(0.63068, 0.17227)),
    ])
    .zones(&[
        (LightZone::Left, Place::left(0.25412, 0.6147)),
        (LightZone::Right, Place::right(0.74588, 0.6147)),
        (LightZone::Logo, Place::right(0.5, 0.83386)),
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
        (640., 640.),
        Picture::Svg(include_str!("../art/g900.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.5, 0.16751)),
        (MouseButton::Middle, Place::right(0.5, 0.21907)),
        (MouseButton::WheelDown, Place::right(0.5, 0.27064)),
        (MouseButton::Dpi, Place::right(0.5, 0.35269)),
        (MouseButton::TiltLeft, Place::left(0.47031, 0.21907)),
        (MouseButton::TiltRight, Place::right(0.52969, 0.21907)),
        (MouseButton::Forward, Place::left(0.27564, 0.46917)),
        (MouseButton::Back, Place::left(0.2934, 0.57194)),
        (MouseButton::Left, Place::left(0.37966, 0.21907)),
        (MouseButton::Right, Place::right(0.62034, 0.21907)),
    ])
    .zones(&[
        (LightZone::Extra(1), Place::right(0.50343, 0.4863)),
        (LightZone::Logo, Place::right(0.5, 0.75009)),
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
        &["G815"],
        (1174., 364.),
        Picture::Keyboard {
            shell: include_str!("../art/g815-g915.svg"),
            bank: KeyBank {
                x: 0.01789,
                y: 0.2967,
                width: 0.03663,
                height: 0.11538,
                step: 0.13187,
                labels: &["G1", "G2", "G3", "G4", "G5"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.06814,
        y: 0.16484,
        width: 0.91993,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["G915", "G915 X", "G915 X LIGHTSPEED"],
        (1174., 364.),
        Picture::Keyboard {
            shell: include_str!("../art/g915.svg"),
            bank: KeyBank {
                x: 0.01789,
                y: 0.2967,
                width: 0.03663,
                height: 0.11538,
                step: 0.13187,
                labels: &["G1", "G2", "G3", "G4", "G5"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.06814,
        y: 0.16484,
        width: 0.91993,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["G915 TKL", "G915 X LIGHTSPEED TKL"],
        (902., 361.),
        Picture::Svg(include_str!("../art/g915-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.16066,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["G PRO"],
        (904., 356.),
        Picture::Svg(include_str!("../art/pro-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01549,
        y: 0.13483,
        width: 0.96903,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    ngine_ui::artwork::keys::KEY_COUCH_PAD.for_models(&["K400"]),
    ngine_ui::artwork::keys::KEY_COUCH_PAD_PLUS.for_models(&["K400 Plus"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_ARC.for_models(&["G910 Orion Spark"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_LINE.for_models(&["G910 Orion Spectrum"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_WAVE.for_models(&["G710+"]),
    ngine_ui::artwork::keys::KEY_FULL_CURVE_BANK.for_models(&["G105"]),
    ngine_ui::artwork::keys::KEY_FULL_CURVE_PAIR.for_models(&["G110"]),
    ngine_ui::artwork::keys::KEY_FULL_CURVE_WIDE.for_models(&["G11"]),
    ngine_ui::artwork::keys::KEY_FULL_LCD_BANK.for_models(&["G15 v2"]),
    ngine_ui::artwork::keys::KEY_FULL_LCD_COLOUR.for_models(&["G19"]),
    ngine_ui::artwork::keys::KEY_FULL_LCD_FLUSH.for_models(&["G510"]),
    ngine_ui::artwork::keys::KEY_FULL_LCD_WIDE.for_models(&["G15"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_ROUND.for_models(&["G610", "G810"]),
    ngine_ui::artwork::keys::KEY_FULL_PALM.for_models(&["G213 Prodigy"]),
    ngine_ui::artwork::keys::KEY_FULL_PLATE.for_models(&["G413", "G512 SE", "G512/G513"]),
    ngine_ui::artwork::keys::KEY_FULL_SLIM.for_models(&["MX Keys"]),
    ngine_ui::artwork::keys::KEY_MINI_WIDE.for_models(&["PRO X 60"]),
    ngine_ui::artwork::keys::KEY_PAD_GAMEBOARD.for_models(&["G13"]),
    ngine_ui::artwork::keys::KEY_SCREEN96_TOUCH.for_models(&["G316", "G316 X"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_MEDIA_SOFT.for_models(&["G713", "G715"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_NOTCH.for_models(&["G410"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_SLIM_RAIL.for_models(&[
        "G515 LIGHTSPEED TKL",
        "G515 Rapid TKL",
        "G515 TKL",
        "G517 LIGHTSPEED TKL",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_SLIM_ROLL.for_models(&["PRO X TKL", "PRO X TKL Rapid"]),
    ngine_ui::artwork::audio::AUDIO_CURVED_WING.for_models(&["G533"]),
    ngine_ui::artwork::audio::AUDIO_FABRIC_OVAL.for_models(&["G325 LIGHTSPEED"]),
    ngine_ui::artwork::audio::AUDIO_FABRIC_OVAL_BOOM.for_models(&["G433"]),
    ngine_ui::artwork::audio::AUDIO_STRAP_BOW.for_models(&[
        "ASTRO A20 X LIGHTSPEED",
        "ASTRO A20 X USB",
        "G522 LIGHTSPEED",
    ]),
    ngine_ui::artwork::audio::AUDIO_TRIPLE_PAD.for_models(&["G35", "G930"]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/g500.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.53509, 0.17896)),
        (MouseButton::Middle, Place::right(0.53509, 0.23052)),
        (MouseButton::WheelDown, Place::right(0.53509, 0.28208)),
        (MouseButton::Dpi, Place::right(0.53509, 0.37842)),
        (MouseButton::Forward, Place::left(0.29444, 0.39597)),
        (MouseButton::Back, Place::left(0.31199, 0.51128)),
        (MouseButton::TiltLeft, Place::right(0.50541, 0.23052)),
        (MouseButton::TiltRight, Place::right(0.56478, 0.23052)),
        (MouseButton::Left, Place::left(0.40664, 0.23052)),
        (MouseButton::Right, Place::right(0.65881, 0.23052)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.53509, 0.23052)),
        (LightZone::Logo, Place::right(0.51755, 0.76446)),
    ])
    // Studio has no confirmed LED positions for these models.
    .for_models(&["G5", "G500", "G500s", "M500s"]),
    ngine_ui::artwork::audio::AUDIO_ANGLED_PAIR.for_models(&["G560"]),
    ngine_ui::artwork::audio::AUDIO_HINGED_SQUARE.for_models(&["G430", "G431", "G432"]),
    ngine_ui::artwork::audio::AUDIO_NECK_LOOP.for_models(&["G330"]),
    ngine_ui::artwork::audio::AUDIO_PISTON_SQUARE.for_models(&["ASTRO A50 Gen 5"]),
    ngine_ui::artwork::audio::AUDIO_STRAP_FLIP.for_models(&["G535"]),
    ngine_ui::artwork::audio::AUDIO_STRAP_SQUARE.for_models(&["G733"]),
    ngine_ui::artwork::audio::AUDIO_STUDIO_BADGE.for_models(&[
        "G PRO",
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
    ngine_ui::artwork::mice::DIAMOND_BACK.for_models(&["G303 Shroud Edition"]),
    ngine_ui::artwork::mice::NOTCH_VEE.for_models(&["G304 X LIGHTSPEED", "G305 X SUPERLIGHT"]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&["PRO X 2 DEX"]),
    ngine_ui::artwork::mice::ROUND_BACK.for_models(&[
        "PRO 2 LIGHTSPEED",
        "PRO X 2 SUPERSTRIKE",
        "PRO X SUPERLIGHT",
        "PRO X SUPERLIGHT 2",
        "PRO X SUPERLIGHT 2c",
    ]),
    ngine_ui::artwork::mice::ROUND_SWITCH.for_models(&["G100s", "G3"]),
    ngine_ui::artwork::mice::SIDE_BANK.for_models(&["G700"]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/g700s.svg")),
    )
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.51423, 0.17805)),
        (MouseButton::Middle, Place::right(0.51423, 0.22962)),
        (MouseButton::WheelDown, Place::right(0.51423, 0.28118)),
        (MouseButton::Dpi, Place::right(0.51423, 0.38615)),
        (MouseButton::TiltLeft, Place::left(0.48454, 0.22962)),
        (MouseButton::TiltRight, Place::right(0.54392, 0.22962)),
        (MouseButton::Forward, Place::left(0.25571, 0.44545)),
        (MouseButton::Back, Place::left(0.29128, 0.57115)),
        (MouseButton::Left, Place::left(0.37755, 0.22962)),
        (MouseButton::Right, Place::right(0.63267, 0.22962)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.51423, 0.22962)),
        (LightZone::Logo, Place::right(0.5375, 0.789)),
    ])
    .for_models(&["G700s"]),
    ngine_ui::artwork::mice::WAVE_GRIP.for_models(&["G400", "G400s", "MX518"]),
];
