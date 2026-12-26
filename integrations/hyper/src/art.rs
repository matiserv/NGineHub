//! Rysunki modeli HyperX.

use ngine_core::device::LightZone;
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Part, Picture, Place},
};

/// QuadCast 2 i QuadCast 2 S mają tę samą obudowę. Starsze modele inną.
pub const ALL: &[Artwork] = &[Artwork::new(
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
])];
