//! Rysunki modeli Logitech.

use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Picture, Place},
};

pub const ALL: &[Artwork] = &[Artwork::new(
    DeviceKind::Mouse,
    &["G502 HERO", "G502 LIGHTSPEED", "G502 Proteus Spectrum"],
    (370., 640.),
    Picture::Svg(include_str!("../art/g502-hero.svg")),
)
.buttons(&[
    (MouseButton::Left, Place::left(0.37, 0.2)),
    (MouseButton::Right, Place::right(0.73, 0.2)),
    (MouseButton::WheelUp, Place::right(0.55, 0.115)),
    (MouseButton::Middle, Place::left(0.55, 0.17)),
    (MouseButton::WheelDown, Place::right(0.55, 0.22)),
    (MouseButton::TiltLeft, Place::left(0.515, 0.145)),
    (MouseButton::TiltRight, Place::right(0.585, 0.17)),
    (MouseButton::Sniper, Place::left(0.21, 0.378)),
    (MouseButton::Forward, Place::left(0.224, 0.484)),
    (MouseButton::Back, Place::left(0.21, 0.598)),
    // G8, G7 i G9. Kolejność z rysunku `logitech-g502.svg` programu Piper.
    (MouseButton::Extra(8), Place::left(0.227, 0.17)),
    (MouseButton::Extra(7), Place::left(0.208, 0.261)),
    (MouseButton::Extra(9), Place::right(0.549, 0.348)),
])
.zones(&[
    (LightZone::Logo, Place::right(0.549, 0.8)),
    // Trzy kreski przy lewym przycisku, które pokazują też poziom DPI.
    (LightZone::Extra(1), Place::left(0.322, 0.465)),
])];
