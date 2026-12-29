//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyBank, KeyLayout, Keys, Picture, Place},
};

const SWORD: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &["NIGHTSWORD RGB"],
    (432., 652.),
    Picture::Svg(include_str!("../art/sword.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39, 0.21472)),
    (MouseButton::Right, Place::right(0.735, 0.21472)),
    (MouseButton::WheelUp, Place::right(0.5625, 0.21319)),
    (MouseButton::Middle, Place::right(0.5625, 0.26227)),
    (MouseButton::WheelDown, Place::right(0.5625, 0.31135)),
    (MouseButton::Extra(4), Place::right(0.5625, 0.3773)),
    (MouseButton::Extra(5), Place::right(0.5625, 0.44939)),
    (MouseButton::Forward, Place::left(0.22, 0.40798)),
    (MouseButton::Back, Place::left(0.2075, 0.51227)),
    (MouseButton::Sniper, Place::left(0.185, 0.62117)),
    (MouseButton::Dpi, Place::left(0.28, 0.24387)),
    (MouseButton::Extra(7), Place::left(0.2475, 0.33436)),
])
.zones(&[
    (LightZone::Logo, Place::right(0.5225, 0.82209)),
    (LightZone::Wheel, Place::right(0.5625, 0.26227)),
    (LightZone::Top, Place::right(0.5625, 0.09663)),
    (LightZone::Bottom, Place::right(0.5575, 0.93252)),
]);

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["K55 RGB"],
        (24.75, 9.15),
        Picture::Keyboard {
            shell: include_str!("k55.svg"),
            bank: KeyBank {
                x: 0.38 / 24.75,
                y: 1.18 / 9.15,
                width: 0.95 / 24.75,
                height: 0.9 / 9.15,
                step: 1. / 9.15,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.33,
            },
        },
    )
    .keys(Keys {
        x: 1.9 / 24.75,
        y: 1.18 / 9.15,
        width: 22.5 / 24.75,
        columns: 22.5,
    }),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K100 RGB"],
        (1186., 382.),
        Picture::Keyboard {
            shell: include_str!("../art/k100.svg"),
            bank: KeyBank {
                x: 0.02277,
                y: 0.19372,
                width: 0.03626,
                height: 0.10995,
                step: 0.12565,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.07251,
        y: 0.19372,
        width: 0.91062,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K100 AIR Wireless"],
        (1100., 357.),
        Picture::Svg(include_str!("../art/k100-air.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.00909,
        y: 0.15686,
        width: 0.98182,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K55 RGB PRO", "K55 RGB PRO XT", "K57 RGB Wireless"],
        (1182., 366.),
        Picture::Keyboard {
            shell: include_str!("../art/k55-k57.svg"),
            bank: KeyBank {
                x: 0.02115,
                y: 0.15847,
                width: 0.03638,
                height: 0.11475,
                step: 0.13115,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.07107,
        y: 0.15847,
        width: 0.91371,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K60 RGB PRO", "K60 RGB PRO SE"],
        (1104., 318.),
        Picture::Svg(include_str!("../art/k60.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01087,
        y: 0.03774,
        width: 0.97826,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K60 RGB PRO Low Profile"],
        (1100., 310.),
        Picture::Svg(include_str!("../art/k60-low.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.00909,
        y: 0.03226,
        width: 0.98182,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K60 PRO TKL RGB"],
        (898., 318.),
        Picture::Svg(include_str!("../art/k60-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01225,
        y: 0.03774,
        width: 0.9755,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 LUX RGB", "K65 RGB", "K65 RGB RAPIDFIRE"],
        (904., 361.),
        Picture::Svg(include_str!("../art/k65.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01549,
        y: 0.15512,
        width: 0.96903,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &[
            "CLIPPER PRO MINI 60",
            "K65 RGB MINI",
            "K70 PRO MINI Wireless",
        ],
        (742., 266.),
        Picture::Svg(include_str!("../art/k65-k70-mini.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01482,
        y: 0.04135,
        width: 0.97035,
        columns: 15.,
    })
    .layout(KeyLayout::Mini),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 PLUS Wireless"],
        (820., 320.),
        Picture::Svg(include_str!("../art/k65-plus.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01707,
        y: 0.04375,
        width: 0.96585,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 PRO MINI"],
        (788., 264.),
        Picture::Svg(include_str!("../art/k65-pro-mini.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01269,
        y: 0.03788,
        width: 0.97462,
        columns: 16.,
    })
    .layout(KeyLayout::Compact),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K70 CORE RGB"],
        (1104., 318.),
        Picture::Svg(include_str!("../art/k70-core.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01087,
        y: 0.04088,
        width: 0.97826,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &[
            "K70 CORE RGB TKL",
            "K70 CORE RGB TKL Wireless",
            "K70 PRO TKL",
        ],
        (900., 318.),
        Picture::Svg(include_str!("../art/k70-core-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01333,
        y: 0.04088,
        width: 0.97333,
        columns: 18.25,
    })
    .layout(KeyLayout::MediaTkl),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K70 RGB MK.2 Low Profile"],
        (1100., 362.),
        Picture::Svg(include_str!("../art/k70-mk2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.00909,
        y: 0.17127,
        width: 0.98182,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K70 RGB TKL", "K70 RGB TKL CHAMPION SERIES"],
        (904., 372.),
        Picture::Svg(include_str!("../art/k70-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01549,
        y: 0.17742,
        width: 0.96903,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &[
            "K95 RGB PLATINUM",
            "K95 RGB PLATINUM SE",
            "K95 RGB PLATINUM XT",
        ],
        (1182., 377.),
        Picture::Keyboard {
            shell: include_str!("../art/k95.svg"),
            bank: KeyBank {
                x: 0.02115,
                y: 0.18568,
                width: 0.03638,
                height: 0.11141,
                step: 0.12732,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.07107,
        y: 0.18568,
        width: 0.91371,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K95 RGB"],
        (1270., 365.),
        Picture::Svg(include_str!("../art/k95-classic.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.13858,
        y: 0.16438,
        width: 0.85039,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["MAKR 75"],
        (828., 332.),
        Picture::Svg(include_str!("../art/makr-75.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02174,
        y: 0.06024,
        width: 0.95652,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["STRAFE", "STRAFE RGB"],
        (1120., 344.),
        Picture::Svg(include_str!("../art/strafe.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01786,
        y: 0.10465,
        width: 0.96429,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["STRAFE RGB MK.2"],
        (1120., 370.),
        Picture::Svg(include_str!("../art/strafe2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01786,
        y: 0.16757,
        width: 0.96429,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_CENTRE.for_models(&["K68", "K68 RGB"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_PLATE.for_models(&[
        "K70 MAX",
        "K70 RGB MK.2",
        "K70 RGB MK.2 SE",
        "K70 RGB PRO",
        "K70 RGB PRO Optical",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_STRIP.for_models(&[
        "K70 LUX",
        "K70 LUX RGB",
        "K70 RAPIDFIRE",
        "K70 RGB",
        "K70 RGB RAPIDFIRE",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_QUAD.for_models(&["K55 CORE RGB"]),
    ngine_ui::artwork::keys::KEY_SCREEN96_BANK.for_models(&["VANGUARD 99 AIR"]),
    ngine_ui::artwork::keys::KEY_SCREEN96_DIAL.for_models(&[
        "VANGUARD 96",
        "VANGUARD 96 Wireless",
        "VANGUARD PRO 96",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FRAME.for_models(&["K55 CORE RGB TKL"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_MEDIA_LEFT.for_models(&["K63", "K63 Wireless"]),
    ngine_ui::artwork::audio::AUDIO_FACET_OVAL.for_models(&["HS55 Wireless"]),
    ngine_ui::artwork::audio::AUDIO_LIGHT_BAR.for_models(&["VOID Wireless V2"]),
    Artwork::new(
        DeviceKind::Mouse,
        &["M55 RGB PRO"],
        (640., 640.),
        Picture::Svg(include_str!("../art/m55.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.5, 0.11544)),
        (MouseButton::Middle, Place::right(0.5, 0.167)),
        (MouseButton::WheelDown, Place::right(0.5, 0.21856)),
        (MouseButton::Dpi, Place::right(0.49907, 0.41645)),
        (MouseButton::Forward, Place::left(0.2819, 0.37512)),
        (MouseButton::Back, Place::left(0.28067, 0.51156)),
        (MouseButton::Left, Place::left(0.38651, 0.167)),
        (MouseButton::Right, Place::right(0.61349, 0.167)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5, 0.833))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["SABRE RGB"],
        (397., 652.),
        Picture::Svg(include_str!("../art/sabre.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3575, 0.21472)),
        (MouseButton::Right, Place::right(0.7025, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.53, 0.18405)),
        (MouseButton::Middle, Place::right(0.53, 0.23313)),
        (MouseButton::WheelDown, Place::right(0.53, 0.28221)),
        (MouseButton::Forward, Place::left(0.155, 0.40798)),
        (MouseButton::Back, Place::left(0.1425, 0.51227)),
        (MouseButton::Dpi, Place::left(0.1875, 0.17025)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5375, 0.78528)),
        (LightZone::Wheel, Place::right(0.53, 0.23313)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &[
            "SCIMITAR RGB",
            "SCIMITAR PRO RGB",
            "SCIMITAR RGB ELITE",
            "SCIMITAR ELITE RGB",
        ],
        (640., 640.),
        Picture::Svg(include_str!("../art/scimitar.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.52312, 0.14319)),
        (MouseButton::Middle, Place::right(0.52312, 0.19475)),
        (MouseButton::WheelDown, Place::right(0.52312, 0.24631)),
        (MouseButton::Dpi, Place::right(0.52312, 0.41675)),
        (
            MouseButton::Side {
                panel: 12,
                number: 1,
            },
            Place::left(0.23822, 0.37512),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 2,
            },
            Place::left(0.27337, 0.37512),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 3,
            },
            Place::left(0.30852, 0.37512),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 4,
            },
            Place::left(0.23268, 0.4556),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 5,
            },
            Place::left(0.26782, 0.4556),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 6,
            },
            Place::left(0.30297, 0.4556),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 7,
            },
            Place::left(0.23268, 0.53607),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 8,
            },
            Place::left(0.26782, 0.53607),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 9,
            },
            Place::left(0.30297, 0.53607),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 10,
            },
            Place::left(0.23915, 0.61655),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 11,
            },
            Place::left(0.2743, 0.61655),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 12,
            },
            Place::left(0.30945, 0.61655),
        ),
        (MouseButton::Extra(7), Place::right(0.52312, 0.34275)),
        (MouseButton::Left, Place::left(0.39116, 0.19475)),
        (MouseButton::Right, Place::right(0.63366, 0.19475)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.52312, 0.19475)),
        (LightZone::Left, Place::left(0.26782, 0.5)),
        (LightZone::Top, Place::right(0.52312, 0.08375)),
        (LightZone::Logo, Place::right(0.51156, 0.7775)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["HARPOON RGB", "HARPOON RGB PRO"],
        (640., 640.),
        Picture::Svg(include_str!("../art/harpoon-101.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.52368, 0.1754)),
        (MouseButton::Middle, Place::right(0.52368, 0.22696)),
        (MouseButton::WheelDown, Place::right(0.52368, 0.27852)),
        (MouseButton::Dpi, Place::right(0.52888, 0.43781)),
        (MouseButton::Forward, Place::left(0.27514, 0.33283)),
        (MouseButton::Back, Place::left(0.26762, 0.47214)),
        (MouseButton::Left, Place::left(0.38784, 0.22696)),
        (MouseButton::Right, Place::right(0.65045, 0.22696)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.51184, 0.87613))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["HARPOON RGB Wireless", "HARPOON V2 Wireless"],
        (640., 640.),
        Picture::Svg(include_str!("../art/harpoon-wireless.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.52368, 0.1754)),
        (MouseButton::Middle, Place::right(0.52368, 0.22696)),
        (MouseButton::WheelDown, Place::right(0.52368, 0.27852)),
        (MouseButton::Dpi, Place::right(0.52888, 0.43781)),
        (MouseButton::Forward, Place::left(0.27514, 0.33283)),
        (MouseButton::Back, Place::left(0.26762, 0.47214)),
        (MouseButton::Left, Place::left(0.38784, 0.22696)),
        (MouseButton::Right, Place::right(0.65045, 0.22696)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.51184, 0.87613))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["GLAIVE RGB"],
        (417., 652.),
        Picture::Svg(include_str!("../art/glaive.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.355, 0.21472)),
        (MouseButton::Right, Place::right(0.7, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5275, 0.18405)),
        (MouseButton::Middle, Place::right(0.5275, 0.23313)),
        (MouseButton::WheelDown, Place::right(0.5275, 0.28221)),
        (MouseButton::Dpi, Place::right(0.5275, 0.3819)),
        (MouseButton::Forward, Place::left(0.1675, 0.40798)),
        (MouseButton::Back, Place::left(0.155, 0.51227)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5275, 0.78528)),
        (LightZone::Top, Place::right(0.5275, 0.09663)),
        (LightZone::Left, Place::left(0.1725, 0.57362)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["GLAIVE RGB PRO"],
        (417., 652.),
        Picture::Svg(include_str!("../art/glaive-pro.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.355, 0.21472)),
        (MouseButton::Right, Place::right(0.7, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5275, 0.18405)),
        (MouseButton::Middle, Place::right(0.5275, 0.23313)),
        (MouseButton::WheelDown, Place::right(0.5275, 0.28221)),
        (MouseButton::Dpi, Place::right(0.5275, 0.3773)),
        (MouseButton::Extra(5), Place::right(0.5275, 0.44939)),
        (MouseButton::Forward, Place::left(0.1675, 0.40798)),
        (MouseButton::Back, Place::left(0.155, 0.51227)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5275, 0.78528)),
        (LightZone::Top, Place::right(0.5275, 0.09663)),
        (LightZone::Left, Place::left(0.1725, 0.57362)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["KATAR"],
        (355., 652.),
        Picture::Svg(include_str!("../art/katar-105.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3275, 0.21472)),
        (MouseButton::Right, Place::right(0.6725, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5, 0.18712)),
        (MouseButton::Middle, Place::right(0.5, 0.2362)),
        (MouseButton::WheelDown, Place::right(0.5, 0.28528)),
        (MouseButton::Dpi, Place::right(0.5, 0.45399)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5, 0.85276))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["KATAR PRO", "KATAR PRO XT"],
        (640., 640.),
        Picture::Svg(include_str!("../art/katar-106.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.50178, 0.14603)),
        (MouseButton::Middle, Place::right(0.50178, 0.1976)),
        (MouseButton::WheelDown, Place::right(0.50178, 0.24916)),
        (MouseButton::Dpi, Place::right(0.50092, 0.36629)),
        (MouseButton::Forward, Place::left(0.24004, 0.3826)),
        (MouseButton::Back, Place::left(0.24482, 0.5338)),
        (MouseButton::Left, Place::left(0.36946, 0.1976)),
        (MouseButton::Right, Place::right(0.63232, 0.1976)),
    ])
    .zones(&[(LightZone::Wheel, Place::right(0.50178, 0.1976))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["IRONCLAW RGB"],
        (407., 652.),
        Picture::Svg(include_str!("../art/ironclaw-108.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3725, 0.21472)),
        (MouseButton::Right, Place::right(0.7175, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.545, 0.18405)),
        (MouseButton::Middle, Place::right(0.545, 0.23313)),
        (MouseButton::WheelDown, Place::right(0.545, 0.28221)),
        (MouseButton::Extra(4), Place::right(0.545, 0.3773)),
        (MouseButton::Dpi, Place::right(0.545, 0.44939)),
        (MouseButton::Forward, Place::left(0.1725, 0.40798)),
        (MouseButton::Back, Place::left(0.16, 0.51227)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.53, 0.78528)),
        (LightZone::Wheel, Place::right(0.545, 0.23313)),
    ]),
    SWORD,
    // Same shell. Studio has no confirmed LED positions for these models.
    SWORD.for_models(&["NIGHTSWORD V2 Wireless"]),
    Artwork::new(
        DeviceKind::Mouse,
        &["DARK CORE RGB SE"],
        (640., 640.),
        Picture::Svg(include_str!("../art/dark-110.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.50951, 0.1619)),
        (MouseButton::Middle, Place::right(0.50951, 0.21346)),
        (MouseButton::WheelDown, Place::right(0.50951, 0.26503)),
        (MouseButton::Dpi, Place::left(0.31928, 0.18969)),
        (MouseButton::Forward, Place::left(0.28361, 0.45125)),
        (MouseButton::Back, Place::left(0.27648, 0.57015)),
        (MouseButton::Sniper, Place::left(0.22416, 0.48454)),
        (MouseButton::Extra(10), Place::right(0.51189, 0.43699)),
        (MouseButton::Extra(9), Place::left(0.30026, 0.3276)),
        (MouseButton::Left, Place::left(0.39814, 0.21346)),
        (MouseButton::Right, Place::right(0.64317, 0.21346)),
    ])
    .zones(&[
        (LightZone::Extra(1), Place::right(0.50951, 0.78416)),
        (LightZone::Extra(2), Place::right(0.50951, 0.21346)),
        (LightZone::Extra(3), Place::left(0.25032, 0.651)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["IRONCLAW RGB Wireless", "IRONCLAW SE Wireless"],
        (417., 628.),
        Picture::Svg(include_str!("../art/ironclaw-111.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.37, 0.18471)),
        (MouseButton::Right, Place::right(0.715, 0.18471)),
        (MouseButton::WheelUp, Place::right(0.5425, 0.15287)),
        (MouseButton::Middle, Place::right(0.5425, 0.20382)),
        (MouseButton::WheelDown, Place::right(0.5425, 0.25478)),
        (MouseButton::Extra(4), Place::right(0.5425, 0.3535)),
        (MouseButton::Extra(5), Place::right(0.5425, 0.42834)),
        (MouseButton::Forward, Place::left(0.1925, 0.38535)),
        (MouseButton::Back, Place::left(0.18, 0.49363)),
        (MouseButton::Extra(10), Place::left(0.175, 0.59236)),
        (MouseButton::Dpi, Place::left(0.1725, 0.13854)),
        (MouseButton::Extra(7), Place::left(0.1825, 0.23248)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5325, 0.77707)),
        (LightZone::Wheel, Place::right(0.5425, 0.20382)),
        (LightZone::Top, Place::right(0.5425, 0.0621)),
        (LightZone::Extra(1), Place::left(0.2975, 0.30573)),
        (LightZone::Extra(2), Place::left(0.2975, 0.33599)),
        (LightZone::Extra(3), Place::left(0.2975, 0.36624)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["DARK CORE RGB PRO", "DARK CORE RGB PRO SE"],
        (640., 640.),
        Picture::Svg(include_str!("../art/dark-112.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.50951, 0.1619)),
        (MouseButton::Middle, Place::right(0.50951, 0.21346)),
        (MouseButton::WheelDown, Place::right(0.50951, 0.26503)),
        (MouseButton::Dpi, Place::left(0.31928, 0.18969)),
        (MouseButton::Extra(6), Place::left(0.30026, 0.3276)),
        (MouseButton::Forward, Place::left(0.28361, 0.45125)),
        (MouseButton::Back, Place::left(0.27648, 0.57015)),
        (MouseButton::Extra(4), Place::right(0.51189, 0.43699)),
        (MouseButton::Left, Place::left(0.39814, 0.21346)),
        (MouseButton::Right, Place::right(0.64317, 0.21346)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.50951, 0.21346)),
        (LightZone::Right, Place::right(0.78535, 0.58442)),
        (LightZone::Extra(6), Place::left(0.39299, 0.28718)),
        (LightZone::Extra(7), Place::left(0.39299, 0.31571)),
        (LightZone::Extra(8), Place::left(0.39299, 0.34425)),
        (LightZone::Extra(9), Place::left(0.39299, 0.37278)),
        (LightZone::Logo, Place::right(0.50951, 0.78416)),
        (LightZone::Extra(1), Place::left(0.20514, 0.37516)),
        (LightZone::Extra(2), Place::left(0.20395, 0.4251)),
        (LightZone::Extra(3), Place::left(0.20276, 0.47503)),
        (LightZone::Extra(4), Place::left(0.20157, 0.52497)),
        (LightZone::Extra(5), Place::left(0.20039, 0.5749)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/katar-wireless.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.50178, 0.14603)),
        (MouseButton::Middle, Place::right(0.50178, 0.1976)),
        (MouseButton::WheelDown, Place::right(0.50178, 0.24916)),
        (MouseButton::Dpi, Place::right(0.50092, 0.36629)),
        (MouseButton::Forward, Place::left(0.24004, 0.3826)),
        (MouseButton::Back, Place::left(0.24482, 0.5338)),
        (MouseButton::Left, Place::left(0.36946, 0.1976)),
        (MouseButton::Right, Place::right(0.63232, 0.1976)),
    ])
    .zones(&[(LightZone::Wheel, Place::right(0.50178, 0.1976))])
    // Studio has no confirmed LED positions for these models.
    .for_models(&["KATAR PRO V2 / ELITE Wireless", "KATAR PRO Wireless"]),
    Artwork::new(
        DeviceKind::Mouse,
        &[],
        (640., 640.),
        Picture::Svg(include_str!("../art/scimitar-wireless.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::WheelUp, Place::right(0.52312, 0.14319)),
        (MouseButton::Middle, Place::right(0.52312, 0.19475)),
        (MouseButton::WheelDown, Place::right(0.52312, 0.24631)),
        (MouseButton::Dpi, Place::right(0.52312, 0.41675)),
        (
            MouseButton::Side {
                panel: 12,
                number: 1,
            },
            Place::left(0.23822, 0.37512),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 2,
            },
            Place::left(0.27337, 0.37512),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 3,
            },
            Place::left(0.30852, 0.37512),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 4,
            },
            Place::left(0.23268, 0.4556),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 5,
            },
            Place::left(0.26782, 0.4556),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 6,
            },
            Place::left(0.30297, 0.4556),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 7,
            },
            Place::left(0.23268, 0.53607),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 8,
            },
            Place::left(0.26782, 0.53607),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 9,
            },
            Place::left(0.30297, 0.53607),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 10,
            },
            Place::left(0.23915, 0.61655),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 11,
            },
            Place::left(0.2743, 0.61655),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 12,
            },
            Place::left(0.30945, 0.61655),
        ),
        (MouseButton::Extra(7), Place::right(0.52312, 0.34275)),
        (MouseButton::Left, Place::left(0.39116, 0.19475)),
        (MouseButton::Right, Place::right(0.63366, 0.19475)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.52312, 0.19475)),
        (LightZone::Left, Place::left(0.26782, 0.5)),
        (LightZone::Top, Place::right(0.52312, 0.08375)),
        (LightZone::Logo, Place::right(0.51156, 0.7775)),
    ])
    // Studio has no confirmed LED positions for these models.
    .for_models(&["SCIMITAR ELITE Wireless", "SCIMITAR ELITE Wireless SE"]),
    ngine_ui::artwork::audio::AUDIO_ALLOY_ROUND.for_models(&[
        "VIRTUOSO MAX Wireless",
        "VIRTUOSO RGB Wireless",
        "VIRTUOSO RGB Wireless SE",
        "VIRTUOSO RGB Wireless XT",
    ]),
    ngine_ui::artwork::audio::AUDIO_ANGLED_SHIELD.for_models(&[
        "VOID",
        "VOID ELITE RGB Wireless",
        "VOID PRO RGB USB",
        "VOID PRO RGB Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_SPLIT_HINGE.for_models(&[
        "HS80 MAX Wireless",
        "HS80 RGB USB",
        "HS80 RGB Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_SWIVEL_SCOOP
        .for_models(&["HS70 PRO Wireless", "HS70 Wireless"]),
    ngine_ui::artwork::desk::ANGLE_TOWER.for_models(&["SPEC OMEGA RGB"]),
    ngine_ui::artwork::desk::DUAL_HUB.for_models(&["Lighting Node PRO"]),
    ngine_ui::artwork::desk::FAN_HUB.for_models(&["Commander PRO"]),
    ngine_ui::artwork::desk::NODE_BOARD.for_models(&["Lighting Node CORE"]),
    ngine_ui::artwork::desk::PAD_CORNER.for_models(&["MM700 RGB"]),
    ngine_ui::artwork::desk::PAD_CORNER_3XL.for_models(&["MM700 RGB 3XL"]),
    ngine_ui::artwork::desk::PAD_PERIMETER.for_models(&["MM800 RGB POLARIS"]),
    ngine_ui::artwork::desk::PUMP_DISPLAY.for_models(&["iCUE LINK LCD"]),
    ngine_ui::artwork::desk::RESERVOIR.for_models(&["iCUE LINK XD5 LCD"]),
    ngine_ui::artwork::desk::STAND_RECT.for_models(&["ST100 RGB"]),
    ngine_ui::artwork::desk::STRIP_KIT.for_models(&["LS100"]),
    ngine_ui::artwork::desk::SUPER_TOWER.for_models(&["Obsidian 1000D"]),
    ngine_ui::artwork::desk::SYSTEM_HUB.for_models(&["iCUE LINK System Hub"]),
    ngine_ui::artwork::desk::TOWERS.for_models(&["LT100"]),
    ngine_ui::artwork::mice::CHEVRON_BAR.for_models(&["NIGHTSABRE Wireless"]),
    ngine_ui::artwork::mice::CROSS_BAR.for_models(&["DARKSTAR Wireless"]),
    ngine_ui::artwork::mice::OPEN_FRAME.for_models(&["SABRE V2 PRO Wireless MG"]),
    ngine_ui::artwork::mice::OVAL_SPLIT.for_models(&["M55"]),
    ngine_ui::artwork::mice::RAIL_SPLIT.for_models(&["M75", "M75 Wireless"]),
    ngine_ui::artwork::mice::RECEIVER.for_models(&[
        "SABRE V2 PRO Wireless CF Receiver",
        "SABRE V2 PRO Wireless MG Receiver",
        "SABRE V2 PRO Wireless Receiver",
        "SLIPSTREAM",
        "SLIPSTREAM V2",
        "SLIPSTREAM V2 (SABRE V3 PRO)",
    ]),
    ngine_ui::artwork::mice::RIGHT_ARCH.for_models(&[
        "SABRE PRO CHAMPION SERIES",
        "SABRE RGB PRO",
        "SABRE RGB PRO Wireless",
    ]),
    ngine_ui::artwork::mice::ROUND_BACK.for_models(&["M75 AIR"]),
    ngine_ui::artwork::mice::SLIM_SPLIT.for_models(&[
        "SABRE V2 PRO Wireless",
        "SABRE V2 PRO Wireless CF",
        "SABRE V3 PRO Wireless",
    ]),
    ngine_ui::artwork::mice::WIDE_GRIP.for_models(&["M65 RGB ULTRA", "M65 RGB ULTRA Wireless"]),
    ngine_ui::artwork::mice::WIDE_GRIP
        .for_models(&["M65 PRO RGB", "M65 RGB"])
        .zones(&[
            (LightZone::Logo, Place::right(0.51178, 0.87707)),
            (LightZone::Top, Place::right(0.52357, 0.095)),
        ]),
    ngine_ui::artwork::mice::WIDE_GRIP
        .for_models(&["M65 RGB ELITE"])
        .zones(&[
            (LightZone::Logo, Place::right(0.51178, 0.87707)),
            (LightZone::Wheel, Place::right(0.52357, 0.21131)),
        ]),
];
