//! Rysunki modeli SteelSeries.

use ngine_core::device::{LightZone, MouseButton};
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, Keys, Part, Picture, Place},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Apex 7 TKL"],
        (1885., 720.),
        Picture::Svg(include_str!("../art/apex-7-tkl.svg")),
    )
    .keys(Keys {
        x: 30. / 1885.,
        y: 62. / 720.,
        width: 1825. / 1885.,
        columns: 18.25,
    }),
    // Dodatkowych przycisków nie zaznaczamy: opis protokołu podaje ich numery,
    // ale nie miejsca na obudowie.
    Artwork::new(
        DeviceKind::Mouse,
        &["Rival 5"],
        (516., 1010.),
        Picture::Svg(include_str!("../art/rival-5.svg")),
    )
    .buttons(&[
        (MouseButton::Left, Place::left(0.25, 0.2)),
        (MouseButton::Right, Place::right(0.75, 0.2)),
        (MouseButton::WheelUp, Place::right(0.5, 0.203)),
        (MouseButton::Middle, Place::left(0.5, 0.246)),
        (MouseButton::WheelDown, Place::right(0.5, 0.292)),
        (MouseButton::Dpi, Place::right(0.5, 0.442)),
        (MouseButton::Forward, Place::left(0.09, 0.436)),
        (MouseButton::Back, Place::left(0.095, 0.564)),
    ])
    .zones(&[
        (LightZone::Wheel, Place::right(0.5, 0.246)),
        (LightZone::Logo, Place::right(0.5, 0.903)),
        (LightZone::Extra(2), Place::left(0.151, 0.436)),
        (LightZone::Extra(3), Place::right(0.845, 0.436)),
        (LightZone::Extra(4), Place::left(0.163, 0.535)),
        (LightZone::Extra(5), Place::right(0.833, 0.535)),
        (LightZone::Extra(6), Place::left(0.153, 0.634)),
        (LightZone::Extra(7), Place::right(0.843, 0.634)),
        (LightZone::Extra(8), Place::left(0.074, 0.723)),
        (LightZone::Extra(9), Place::right(0.922, 0.723)),
    ]),
    // Widok od przodu, więc lewa muszla z mikrofonem jest po prawej stronie.
    Artwork::new(
        DeviceKind::Headset,
        &["Arctis Nova Pro Wireless"],
        (790., 840.),
        Picture::Svg(include_str!("../art/arctis-nova-pro-wireless.svg")),
    )
    .parts(&[
        (Part::Headband, Place::right(0.5, 0.03)),
        (Part::LeftCup, Place::right(0.82, 0.76)),
        (Part::RightCup, Place::left(0.18, 0.76)),
        (Part::Microphone, Place::right(0.597, 0.873)),
    ]),
];
