//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyLayout, Keys, Picture},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Glorious GMMK 2 65%"],
        (794., 273.),
        Picture::Svg(include_str!("../art/gmmk-65.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01637,
        y: 0.04762,
        width: 0.96725,
        columns: 16.,
    })
    .layout(KeyLayout::Compact),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Glorious GMMK 2 96%"],
        (938., 321.),
        Picture::Svg(include_str!("../art/gmmk-96.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01386,
        y: 0.0405,
        width: 0.97228,
        columns: 19.,
    })
    .layout(KeyLayout::Dense),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Glorious GMMK Pro"],
        (832., 335.),
        Picture::Svg(include_str!("../art/gmmk-pro.svg")),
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
        &["Keychron K10 HE"],
        (1098., 313.),
        Picture::Svg(include_str!("../art/k10.svg")),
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
        &["Keychron K2 HE"],
        (794., 321.),
        Picture::Svg(include_str!("../art/k2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01637,
        y: 0.0405,
        width: 0.96725,
        columns: 16.,
    })
    .layout(KeyLayout::Compact75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K3 Max ANSI RGB"],
        (786., 313.),
        Picture::Svg(include_str!("../art/k3.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01145,
        y: 0.02875,
        width: 0.9771,
        columns: 16.,
    })
    .layout(KeyLayout::Compact75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K4 HE"],
        (938., 321.),
        Picture::Svg(include_str!("../art/k4.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01386,
        y: 0.0405,
        width: 0.97228,
        columns: 19.,
    })
    .layout(KeyLayout::Dense),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K6 HE"],
        (794., 273.),
        Picture::Svg(include_str!("../art/k6.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01637,
        y: 0.04762,
        width: 0.96725,
        columns: 16.,
    })
    .layout(KeyLayout::Compact),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K8 HE"],
        (902., 321.),
        Picture::Svg(include_str!("../art/k8.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01441,
        y: 0.0405,
        width: 0.97118,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q1 HE", "Keychron Q1 HE 8K"],
        (832., 335.),
        Picture::Svg(include_str!("../art/q1.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02404,
        y: 0.0597,
        width: 0.95192,
        columns: 16.5,
    })
    .layout(KeyLayout::Spaced75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q12 HE"],
        (1024., 335.),
        Picture::Svg(include_str!("../art/q12.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01953,
        y: 0.0597,
        width: 0.96094,
        columns: 20.5,
    })
    .layout(KeyLayout::Southpaw),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q2 HE"],
        (832., 287.),
        Picture::Svg(include_str!("../art/q2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02404,
        y: 0.06969,
        width: 0.95192,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob65),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q3 HE", "Keychron Q3 HE 8K"],
        (916., 335.),
        Picture::Svg(include_str!("../art/q3.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02183,
        y: 0.0597,
        width: 0.95633,
        columns: 18.25,
    })
    .layout(KeyLayout::DialTkl),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q4 HE"],
        (760., 287.),
        Picture::Svg(include_str!("../art/q4.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02632,
        y: 0.06969,
        width: 0.94737,
        columns: 15.,
    })
    .layout(KeyLayout::Mini),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q5 HE"],
        (1024., 335.),
        Picture::Svg(include_str!("../art/q5.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01953,
        y: 0.0597,
        width: 0.96094,
        columns: 20.5,
    })
    .layout(KeyLayout::Knob96),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q6 HE", "Keychron Q6 HE 8K"],
        (1168., 335.),
        Picture::Svg(include_str!("../art/q6.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01712,
        y: 0.0597,
        width: 0.96575,
        columns: 23.5,
    })
    .layout(KeyLayout::DialFull),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW_SIDES.for_models(&[
        "AULA HERO 68 XS",
        "Attack Shark X68 HE",
        "Kochi Hummingbird 68",
        "MADLIONS MAD68 HE",
        "MCHOSE Ace 68 Air II",
        "MCHOSE Ace 68 Air III",
        "MCHOSE Ace 68 V2 III",
    ]),
    ngine_ui::artwork::keys::KEY_FULL_INLINE_KNOB_FLAT
        .for_models(&["Glorious GMMK 3", "Glorious GMMK 3 HE"]),
    ngine_ui::artwork::keys::KEY_FULL_WIDE.for_models(&["Anvil Native", "VIA", "Vial"]),
    ngine_ui::artwork::keys::KEY_KNOB75_LOW_KNOB.for_models(&[
        "Attack Shark K85",
        "Attack Shark R82 HE",
        "Redragon K721WRB",
        "Wraith W75 V1",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB75_WIDE_KNOB.for_models(&[
        "Glorious GMMK 3 Pro",
        "Glorious GMMK 3 Pro HE",
        "Glorious GMMK 3 Pro HE Wireless",
        "Glorious GMMK 3 Pro Wireless",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB96_WIDE_KNOB.for_models(&["AULA F99 Pro"]),
    ngine_ui::artwork::keys::KEY_MINI_FLAT_STRAP.for_models(&["AULA MINI60HE MAX"]),
    ngine_ui::artwork::keys::KEY_NUM_KNOB.for_models(&["Keychron Q0 HE"]),
    ngine_ui::artwork::keys::KEY_NUM_SIDE.for_models(&["Glorious GMMK Numpad"]),
    ngine_ui::artwork::keys::KEY_SPLIT75.for_models(&["Keychron Q11 HE"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&["MCHOSE Mix 87 III"]),
];
