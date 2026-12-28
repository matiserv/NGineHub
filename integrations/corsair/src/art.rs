//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyBank, KeyLayout, Keys, Picture, Place},
};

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
        DeviceKind::Mouse,
        &["M55 RGB PRO"],
        (352., 652.),
        Picture::Svg(include_str!("../art/m55.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3275, 0.21472)),
        (MouseButton::Right, Place::right(0.6725, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5, 0.16718)),
        (MouseButton::Middle, Place::right(0.5, 0.21626)),
        (MouseButton::WheelDown, Place::right(0.5, 0.26534)),
        (MouseButton::Dpi, Place::right(0.5, 0.42945)),
        (MouseButton::Forward, Place::left(0.1475, 0.40798)),
        (MouseButton::Back, Place::left(0.135, 0.51227)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5, 0.8635))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["M65 RGB", "M65 PRO RGB"],
        (434., 652.),
        Picture::Svg(include_str!("../art/m65-93.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.375, 0.21472)),
        (MouseButton::Right, Place::right(0.72, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5475, 0.18252)),
        (MouseButton::Middle, Place::right(0.5475, 0.2316)),
        (MouseButton::WheelDown, Place::right(0.5475, 0.28067)),
        (MouseButton::Dpi, Place::right(0.5475, 0.3773)),
        (MouseButton::Forward, Place::left(0.2075, 0.37423)),
        (MouseButton::Back, Place::left(0.195, 0.47853)),
        (MouseButton::Sniper, Place::left(0.1725, 0.57669)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.515, 0.87883)),
        (LightZone::Top, Place::right(0.5475, 0.09663)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["M65 RGB ELITE"],
        (430., 652.),
        Picture::Svg(include_str!("../art/m65-95.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3675, 0.21472)),
        (MouseButton::Right, Place::right(0.7125, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.54, 0.18252)),
        (MouseButton::Middle, Place::right(0.54, 0.2316)),
        (MouseButton::WheelDown, Place::right(0.54, 0.28067)),
        (MouseButton::Dpi, Place::right(0.54, 0.3773)),
        (MouseButton::Forward, Place::left(0.2, 0.37423)),
        (MouseButton::Back, Place::left(0.1875, 0.47853)),
        (MouseButton::Sniper, Place::left(0.18, 0.57209)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5275, 0.85276)),
        (LightZone::Wheel, Place::right(0.54, 0.2316)),
    ]),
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
        (439., 652.),
        Picture::Svg(include_str!("../art/scimitar.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3825, 0.21472)),
        (MouseButton::Right, Place::right(0.7275, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.555, 0.18405)),
        (MouseButton::Middle, Place::right(0.555, 0.23313)),
        (MouseButton::WheelDown, Place::right(0.555, 0.28221)),
        (MouseButton::Extra(7), Place::right(0.555, 0.3773)),
        (MouseButton::Dpi, Place::right(0.555, 0.44939)),
        (
            MouseButton::Side {
                panel: 12,
                number: 1,
            },
            Place::left(0.105, 0.42485),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 2,
            },
            Place::left(0.1825, 0.41871),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 3,
            },
            Place::left(0.26, 0.41258),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 4,
            },
            Place::left(0.11, 0.50613),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 5,
            },
            Place::left(0.1875, 0.5),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 6,
            },
            Place::left(0.265, 0.49387),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 7,
            },
            Place::left(0.105, 0.58742),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 8,
            },
            Place::left(0.1825, 0.58129),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 9,
            },
            Place::left(0.26, 0.57515),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 10,
            },
            Place::left(0.105, 0.66871),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 11,
            },
            Place::left(0.1825, 0.66258),
        ),
        (
            MouseButton::Side {
                panel: 12,
                number: 12,
            },
            Place::left(0.26, 0.65644),
        ),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5225, 0.78528)),
        (LightZone::Wheel, Place::right(0.555, 0.23313)),
        (LightZone::Top, Place::right(0.555, 0.09663)),
        (LightZone::Left, Place::left(0.3125, 0.55368)),
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["HARPOON RGB"],
        (366., 652.),
        Picture::Svg(include_str!("../art/harpoon-101.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3425, 0.21472)),
        (MouseButton::Right, Place::right(0.6875, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.515, 0.20399)),
        (MouseButton::Middle, Place::right(0.515, 0.25307)),
        (MouseButton::WheelDown, Place::right(0.515, 0.30215)),
        (MouseButton::Dpi, Place::right(0.515, 0.42638)),
        (MouseButton::Forward, Place::left(0.1475, 0.40798)),
        (MouseButton::Back, Place::left(0.135, 0.51227)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.555, 0.8773))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["HARPOON RGB PRO"],
        (362., 652.),
        Picture::Svg(include_str!("../art/harpoon-102.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.345, 0.21472)),
        (MouseButton::Right, Place::right(0.69, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5175, 0.20399)),
        (MouseButton::Middle, Place::right(0.5175, 0.25307)),
        (MouseButton::WheelDown, Place::right(0.5175, 0.30215)),
        (MouseButton::Dpi, Place::right(0.5175, 0.42638)),
        (MouseButton::Forward, Place::left(0.1475, 0.40798)),
        (MouseButton::Back, Place::left(0.135, 0.51227)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5475, 0.8773))]),
    Artwork::new(
        DeviceKind::Mouse,
        &["HARPOON RGB Wireless", "HARPOON V2 Wireless"],
        (362., 652.),
        Picture::Svg(include_str!("../art/harpoon-wireless.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.345, 0.21472)),
        (MouseButton::Right, Place::right(0.69, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5175, 0.20399)),
        (MouseButton::Middle, Place::right(0.5175, 0.25307)),
        (MouseButton::WheelDown, Place::right(0.5175, 0.30215)),
        (MouseButton::Dpi, Place::right(0.5175, 0.42638)),
        (MouseButton::Forward, Place::left(0.1475, 0.40798)),
        (MouseButton::Back, Place::left(0.135, 0.51227)),
    ])
    .zones(&[(LightZone::Logo, Place::right(0.5475, 0.8773))]),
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
        (347., 652.),
        Picture::Svg(include_str!("../art/katar-106.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.3275, 0.21472)),
        (MouseButton::Right, Place::right(0.6725, 0.21472)),
        (MouseButton::WheelUp, Place::right(0.5, 0.16871)),
        (MouseButton::Middle, Place::right(0.5, 0.21779)),
        (MouseButton::WheelDown, Place::right(0.5, 0.26687)),
        (MouseButton::Dpi, Place::right(0.5, 0.36503)),
        (MouseButton::Forward, Place::left(0.1475, 0.40798)),
        (MouseButton::Back, Place::left(0.135, 0.51227)),
    ])
    .zones(&[(LightZone::Wheel, Place::right(0.5, 0.21779))]),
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
    Artwork::new(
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
    ]),
    Artwork::new(
        DeviceKind::Mouse,
        &["DARK CORE RGB SE"],
        (425., 628.),
        Picture::Svg(include_str!("../art/dark-110.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.36, 0.18471)),
        (MouseButton::Right, Place::right(0.705, 0.18471)),
        (MouseButton::WheelUp, Place::right(0.5325, 0.17675)),
        (MouseButton::Middle, Place::right(0.5325, 0.22771)),
        (MouseButton::WheelDown, Place::right(0.5325, 0.27866)),
        (MouseButton::Extra(10), Place::right(0.5325, 0.40924)),
        (MouseButton::Forward, Place::left(0.19, 0.36624)),
        (MouseButton::Sniper, Place::left(0.19, 0.46656)),
        (MouseButton::Back, Place::left(0.1775, 0.56051)),
        (MouseButton::Dpi, Place::left(0.2375, 0.16561)),
        (MouseButton::Extra(9), Place::left(0.205, 0.25955)),
    ])
    .zones(&[
        (LightZone::Extra(1), Place::right(0.5175, 0.77707)),
        (LightZone::Extra(2), Place::right(0.5325, 0.22771)),
        (LightZone::Extra(3), Place::left(0.125, 0.48089)),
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
        (434., 628.),
        Picture::Svg(include_str!("../art/dark-112.svg")),
    )
    .catalogue()
    .buttons(&[
        (MouseButton::Left, Place::left(0.35, 0.18471)),
        (MouseButton::Right, Place::right(0.695, 0.18471)),
        (MouseButton::WheelUp, Place::right(0.5225, 0.17675)),
        (MouseButton::Middle, Place::right(0.5225, 0.22771)),
        (MouseButton::WheelDown, Place::right(0.5225, 0.27866)),
        (MouseButton::Extra(4), Place::right(0.5225, 0.40924)),
        (MouseButton::Forward, Place::left(0.2075, 0.38535)),
        (MouseButton::Back, Place::left(0.195, 0.49363)),
        (MouseButton::Dpi, Place::left(0.2375, 0.16561)),
        (MouseButton::Extra(6), Place::left(0.205, 0.25955)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.5175, 0.77707)),
        (LightZone::Wheel, Place::right(0.5225, 0.22771)),
        (LightZone::Extra(6), Place::left(0.2975, 0.30573)),
        (LightZone::Extra(7), Place::left(0.2975, 0.33599)),
        (LightZone::Extra(8), Place::left(0.2975, 0.36624)),
        (LightZone::Extra(9), Place::left(0.2975, 0.3965)),
        (LightZone::Right, Place::right(0.86, 0.54618)),
        (LightZone::Extra(1), Place::left(0.125, 0.38376)),
        (LightZone::Extra(2), Place::left(0.125, 0.4379)),
        (LightZone::Extra(3), Place::left(0.1175, 0.49204)),
        (LightZone::Extra(4), Place::left(0.1025, 0.54618)),
        (LightZone::Extra(5), Place::left(0.0925, 0.60032)),
    ]),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K100 AIR Wireless"],
        (1098., 365.),
        Picture::Svg(include_str!("../art/k100-air.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.0082,
        y: 0.16712,
        width: 0.98361,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K100 RGB"],
        (1172., 369.),
        Picture::Keyboard {
            shell: include_str!("../art/k100.svg"),
            bank: KeyBank {
                x: 0.01706,
                y: 0.16531,
                width: 0.03754,
                height: 0.11653,
                step: 0.13008,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.06741,
        y: 0.16531,
        width: 0.9215,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K55 RGB PRO", "K55 RGB PRO XT", "K57 RGB Wireless"],
        (1186., 376.),
        Picture::Keyboard {
            shell: include_str!("../art/k55-k57.svg"),
            bank: KeyBank {
                x: 0.02277,
                y: 0.16223,
                width: 0.0371,
                height: 0.11436,
                step: 0.12766,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.07251,
        y: 0.16223,
        width: 0.91062,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K60 PRO TKL RGB"],
        (894., 313.),
        Picture::Svg(include_str!("../art/k60-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01007,
        y: 0.02875,
        width: 0.97987,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K60 RGB PRO", "K60 RGB PRO SE"],
        (1106., 342.),
        Picture::Svg(include_str!("../art/k60.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01175,
        y: 0.09942,
        width: 0.97649,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K60 RGB PRO Low Profile"],
        (1098., 313.),
        Picture::Svg(include_str!("../art/k60-low.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.0082,
        y: 0.02875,
        width: 0.98361,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 LUX RGB", "K65 RGB RAPIDFIRE"],
        (902., 369.),
        Picture::Svg(include_str!("../art/k65.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.16531,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 PLUS Wireless"],
        (818., 321.),
        Picture::Svg(include_str!("../art/k65-plus.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01589,
        y: 0.0405,
        width: 0.96822,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 PRO MINI"],
        (786., 265.),
        Picture::Svg(include_str!("../art/k65-pro-mini.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01145,
        y: 0.03396,
        width: 0.9771,
        columns: 16.,
    })
    .layout(KeyLayout::Compact),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K65 RGB MINI", "K70 PRO MINI Wireless"],
        (738., 265.),
        Picture::Svg(include_str!("../art/k65-k70-mini.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.0122,
        y: 0.03396,
        width: 0.97561,
        columns: 15.,
    })
    .layout(KeyLayout::Mini),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K70 CORE RGB"],
        (1106., 321.),
        Picture::Svg(include_str!("../art/k70-core.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01175,
        y: 0.0405,
        width: 0.97649,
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
        (902., 321.),
        Picture::Svg(include_str!("../art/k70-core-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.0405,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::MediaTkl),
    Artwork::new(
        DeviceKind::Keyboard,
        &[
            "K70 LUX RGB",
            "K70 RGB",
            "K70 RGB PRO",
            "K70 RGB PRO Optical",
            "K70 RGB RAPIDFIRE",
        ],
        (1106., 369.),
        Picture::Svg(include_str!("../art/k70.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01175,
        y: 0.16531,
        width: 0.97649,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K70 RGB MK.2 Low Profile", "K70 RGB MK.2 SE"],
        (1098., 365.),
        Picture::Svg(include_str!("../art/k70-mk2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.0082,
        y: 0.16712,
        width: 0.98361,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K70 RGB TKL", "K70 RGB TKL CHAMPION SERIES"],
        (902., 369.),
        Picture::Svg(include_str!("../art/k70-tkl.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.16531,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["K95 RGB PLATINUM"],
        (1172., 369.),
        Picture::Keyboard {
            shell: include_str!("../art/k95.svg"),
            bank: KeyBank {
                x: 0.01706,
                y: 0.16531,
                width: 0.03754,
                height: 0.11653,
                step: 0.13008,
                labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
                zone_end: 0.1,
            },
        },
    )
    .catalogue()
    .keys(Keys {
        x: 0.06741,
        y: 0.16531,
        width: 0.9215,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["MAKR 75"],
        (832., 335.),
        Picture::Svg(include_str!("../art/makr-75.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02404,
        y: 0.0597,
        width: 0.95192,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["STRAFE RGB"],
        (1120., 349.),
        Picture::Svg(include_str!("../art/strafe.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01786,
        y: 0.09742,
        width: 0.96429,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["STRAFE RGB MK.2"],
        (1120., 376.),
        Picture::Svg(include_str!("../art/strafe2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01786,
        y: 0.16223,
        width: 0.96429,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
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
        "VOID Wireless V2",
    ]),
    ngine_ui::artwork::audio::AUDIO_SPLIT_HINGE.for_models(&[
        "HS80 MAX Wireless",
        "HS80 RGB USB",
        "HS80 RGB Wireless",
    ]),
    ngine_ui::artwork::audio::AUDIO_SWIVEL_SCOOP.for_models(&[
        "HS55 Wireless",
        "HS70 PRO Wireless",
        "HS70 Wireless",
    ]),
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
    ngine_ui::artwork::desk::STRIPS.for_models(&["LS100"]),
    ngine_ui::artwork::desk::SUPER_TOWER.for_models(&["Obsidian 1000D"]),
    ngine_ui::artwork::desk::SYSTEM_HUB.for_models(&["iCUE LINK System Hub"]),
    ngine_ui::artwork::desk::TOWERS.for_models(&["LT100"]),
    ngine_ui::artwork::keys::KEY_FULL_BANK_MEDIA_PRO.for_models(&[
        "K95 RGB",
        "K95 RGB PLATINUM SE",
        "K95 RGB PLATINUM XT",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_FLAT_RAIL.for_models(&["STRAFE"]),
    ngine_ui::artwork::keys::KEY_FULL_INLINE_QUAD_FLAT.for_models(&["K55 CORE RGB"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_CENTRE_FLAT.for_models(&["K68", "K68 RGB"]),
    ngine_ui::artwork::keys::KEY_FULL_MEDIA_PRO.for_models(&[
        "K70 LUX",
        "K70 MAX",
        "K70 RAPIDFIRE",
        "K70 RGB MK.2",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB96_WIDE_KNOB.for_models(&[
        "VANGUARD 96",
        "VANGUARD 96 Wireless",
        "VANGUARD 99 AIR",
        "VANGUARD PRO 96",
    ]),
    ngine_ui::artwork::keys::KEY_MINI_WIDE.for_models(&["CLIPPER PRO MINI 60"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_MEDIA_CENTRE.for_models(&[
        "K63",
        "K63 Wireless",
        "K65 RGB",
    ]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&["K55 CORE RGB TKL"]),
    ngine_ui::artwork::mice::CHEVRON_BAR.for_models(&["NIGHTSABRE Wireless"]),
    ngine_ui::artwork::mice::CROSS_BAR.for_models(&["DARKSTAR Wireless"]),
    ngine_ui::artwork::mice::LOW_SWITCH.for_models(&["M55"]),
    ngine_ui::artwork::mice::OPEN_FRAME.for_models(&["SABRE V2 PRO Wireless MG"]),
    ngine_ui::artwork::mice::RECEIVER.for_models(&[
        "SABRE V2 PRO Wireless CF Receiver",
        "SABRE V2 PRO Wireless MG Receiver",
        "SABRE V2 PRO Wireless Receiver",
        "SLIPSTREAM",
        "SLIPSTREAM V2",
        "SLIPSTREAM V2 (SABRE V3 PRO)",
    ]),
    ngine_ui::artwork::mice::RIGHT_SPLIT.for_models(&[
        "SABRE PRO CHAMPION SERIES",
        "SABRE RGB PRO",
        "SABRE RGB PRO Wireless",
        "SABRE V2 PRO Wireless",
        "SABRE V2 PRO Wireless CF",
        "SABRE V3 PRO Wireless",
    ]),
    ngine_ui::artwork::mice::ROUND_BACK.for_models(&["M75", "M75 AIR", "M75 Wireless"]),
    ngine_ui::artwork::mice::SIDE_KEYPAD
        .for_models(&["SCIMITAR ELITE Wireless", "SCIMITAR ELITE Wireless SE"]),
    ngine_ui::artwork::mice::SMALL_OVAL
        .for_models(&["KATAR PRO V2 / ELITE Wireless", "KATAR PRO Wireless"]),
    ngine_ui::artwork::mice::THUMB_REST.for_models(&["NIGHTSWORD V2 Wireless"]),
    ngine_ui::artwork::mice::WIDE_GRIP.for_models(&["M65 RGB ULTRA", "M65 RGB ULTRA Wireless"]),
];
