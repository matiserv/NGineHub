//! Rysunki modeli Logitech.

use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Mouse,
        &["G502 HERO", "G502 LIGHTSPEED", "G502 Proteus Spectrum"],
        (845., 1450.),
        Picture::Svg(include_str!("../art/g502-hero.svg")),
    )
    .buttons(&[
        (MouseButton::Left, Place::left(0.379, 0.2)),
        (MouseButton::Right, Place::right(0.775, 0.2)),
        (MouseButton::WheelUp, Place::right(0.576, 0.207)),
        (MouseButton::Middle, Place::left(0.576, 0.253)),
        (MouseButton::WheelDown, Place::right(0.576, 0.303)),
        (MouseButton::TiltLeft, Place::left(0.447, 0.257)),
        (MouseButton::TiltRight, Place::right(0.7, 0.257)),
        (MouseButton::Sniper, Place::left(0.149, 0.348)),
        (MouseButton::Forward, Place::left(0.154, 0.441)),
        (MouseButton::Back, Place::left(0.201, 0.621)),
        // G8, G7 i G9. Kolejność z rysunku `logitech-g502.svg` programu Piper.
        (MouseButton::Extra(8), Place::left(0.207, 0.207)),
        (MouseButton::Extra(7), Place::left(0.213, 0.331)),
        (MouseButton::Extra(9), Place::right(0.586, 0.471)),
    ])
    .zones(&[
        (LightZone::Logo, Place::right(0.414, 0.666)),
        // Trzy kreski przy lewym przycisku, które pokazują też poziom DPI.
        (LightZone::Extra(1), Place::left(0.214, 0.503)),
    ]),
    Artwork::new(
        DeviceKind::Wheel,
        &["G29"],
        (716., 680.),
        Picture::Svg(include_str!("../art/g29.svg")),
    ),
];
