//! Rysunki modeli SteelSeries.

use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Keys, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Apex 7 TKL"],
        (1885., 670.),
        Picture::Svg(include_str!("../art/apex-7-tkl.svg")),
    )
    .keys(Keys {
        x: 30. / 1885.,
        y: 30. / 670.,
        width: 1825. / 1885.,
        columns: 18.25,
    }),
    // Dodatkowych przycisków nie zaznaczamy: opis protokołu podaje ich numery,
    // ale nie miejsca na obudowie.
    Artwork::new(
        DeviceKind::Mouse,
        &["Rival 5"],
        (340., 640.),
        Picture::Svg(include_str!("../art/rival-5.svg")),
    )
    .buttons(&[
        (MouseButton::Left, Place::left(0.3, 0.2)),
        (MouseButton::Right, Place::right(0.7, 0.2)),
        (MouseButton::WheelUp, Place::right(0.5, 0.125)),
        (MouseButton::Middle, Place::left(0.5, 0.17)),
        (MouseButton::WheelDown, Place::right(0.5, 0.215)),
        (MouseButton::Dpi, Place::right(0.5, 0.308)),
        (MouseButton::Forward, Place::left(0.115, 0.372)),
        (MouseButton::Back, Place::left(0.125, 0.487)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.5, 0.17)),
        (LightZone::Logo, Place::right(0.5, 0.875)),
        (LightZone::Extra(2), Place::left(0.13, 0.25)),
        (LightZone::Extra(3), Place::right(0.865, 0.25)),
        (LightZone::Extra(4), Place::left(0.153, 0.42)),
        (LightZone::Extra(5), Place::right(0.85, 0.42)),
        (LightZone::Extra(6), Place::left(0.156, 0.59)),
        (LightZone::Extra(7), Place::right(0.857, 0.59)),
        (LightZone::Extra(8), Place::left(0.125, 0.76)),
        (LightZone::Extra(9), Place::right(0.887, 0.76)),
    ]),
];
