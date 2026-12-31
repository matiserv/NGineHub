//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use crate::Q6_ULTRA;
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyLayout, Keys, Picture},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Glorious GMMK 2 65%"],
        (790., 268.),
        Picture::Svg(include_str!("../art/gmmk-65.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01392,
        y: 0.04478,
        width: 0.97215,
        columns: 16.,
    })
    .layout(KeyLayout::Compact),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Glorious GMMK 2 96%"],
        (934., 316.),
        Picture::Svg(include_str!("../art/gmmk-96.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01178,
        y: 0.03797,
        width: 0.97645,
        columns: 19.,
    })
    .layout(KeyLayout::Dense),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Glorious GMMK Pro"],
        (832., 328.),
        Picture::Svg(include_str!("../art/gmmk-pro.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02404,
        y: 0.05793,
        width: 0.95192,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K10 HE"],
        (1128., 319.),
        Picture::Svg(include_str!("../art/k10.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02128,
        y: 0.04389,
        width: 0.95745,
        columns: 22.5,
    })
    .layout(KeyLayout::Full),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K2 HE"],
        (816., 319.),
        Picture::Svg(include_str!("../art/k2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02941,
        y: 0.04389,
        width: 0.94118,
        columns: 16.,
    })
    .layout(KeyLayout::Compact75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K3 Max ANSI RGB"],
        (784., 306.),
        Picture::Svg(include_str!("../art/k3.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.0102,
        y: 0.02614,
        width: 0.97959,
        columns: 16.,
    })
    .layout(KeyLayout::Compact75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K4 HE"],
        (960., 319.),
        Picture::Svg(include_str!("../art/k4.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.025,
        y: 0.04389,
        width: 0.95,
        columns: 19.,
    })
    .layout(KeyLayout::Dense),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K6 HE"],
        (816., 271.),
        Picture::Svg(include_str!("../art/k6.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02941,
        y: 0.05166,
        width: 0.94118,
        columns: 16.,
    })
    .layout(KeyLayout::Compact),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron K8 HE"],
        (924., 319.),
        Picture::Svg(include_str!("../art/k8.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02597,
        y: 0.04389,
        width: 0.94805,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q1 HE", "Keychron Q1 HE 8K"],
        (838., 333.),
        Picture::Svg(include_str!("../art/q1.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02745,
        y: 0.06306,
        width: 0.94511,
        columns: 16.5,
    })
    .layout(KeyLayout::Spaced75),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q12 HE"],
        (1030., 333.),
        Picture::Svg(include_str!("../art/q12.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02233,
        y: 0.06306,
        width: 0.95534,
        columns: 20.5,
    })
    .layout(KeyLayout::Southpaw),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q2 HE"],
        (838., 285.),
        Picture::Svg(include_str!("../art/q2.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02745,
        y: 0.07368,
        width: 0.94511,
        columns: 16.5,
    })
    .layout(KeyLayout::Knob65),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q3 HE", "Keychron Q3 HE 8K"],
        (922., 333.),
        Picture::Svg(include_str!("../art/q3.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02495,
        y: 0.06306,
        width: 0.95011,
        columns: 18.25,
    })
    .layout(KeyLayout::DialTkl),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q4 HE"],
        (766., 285.),
        Picture::Svg(include_str!("../art/q4.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.03003,
        y: 0.07368,
        width: 0.93995,
        columns: 15.,
    })
    .layout(KeyLayout::Mini),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q5 HE"],
        (1030., 333.),
        Picture::Svg(include_str!("../art/q5.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02233,
        y: 0.06306,
        width: 0.95534,
        columns: 20.5,
    })
    .layout(KeyLayout::Knob96),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Keychron Q6 HE", "Keychron Q6 HE 8K", Q6_ULTRA],
        (1130., 333.),
        Picture::Svg(include_str!("../art/q6.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.02513,
        y: 0.07508,
        width: 0.95575,
        columns: 22.5,
    })
    .layout(KeyLayout::DialFull),
    ngine_ui::artwork::keys::KEY_COMPACT75_LOOP.for_models(&["Attack Shark R82 HE"]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOOP.for_models(&[
        "Attack Shark X68 HE",
        "MADLIONS MAD68 HE",
        "MCHOSE Ace 68 Air II",
        "MCHOSE Ace 68 Air III",
        "MCHOSE Ace 68 V2 III",
    ]),
    ngine_ui::artwork::keys::KEY_COMPACT_LOW
        .for_models(&["AULA HERO 68 XS", "Kochi Hummingbird 68"]),
    ngine_ui::artwork::keys::KEY_FULL_FRAME.for_models(&["Anvil Native", "VIA", "Vial"]),
    ngine_ui::artwork::keys::KEY_FULL_KNOB.for_models(&["Glorious GMMK 3", "Glorious GMMK 3 HE"]),
    ngine_ui::artwork::keys::KEY_KNOB75_LOW.for_models(&["Attack Shark K85", "Wraith W75 V1"]),
    ngine_ui::artwork::keys::KEY_KNOB75_WIDE.for_models(&[
        "Glorious GMMK 3 Pro",
        "Glorious GMMK 3 Pro HE",
        "Glorious GMMK 3 Pro HE Wireless",
        "Glorious GMMK 3 Pro Wireless",
        "Redragon K721WRB",
    ]),
    ngine_ui::artwork::keys::KEY_KNOB96_WIDE.for_models(&["AULA F99 Pro"]),
    ngine_ui::artwork::keys::KEY_MINI_LOOP.for_models(&["AULA MINI60HE MAX"]),
    ngine_ui::artwork::keys::KEY_NUM_KNOB.for_models(&["Keychron Q0 HE"]),
    ngine_ui::artwork::keys::KEY_NUM_SIDE.for_models(&["Glorious GMMK Numpad"]),
    ngine_ui::artwork::keys::KEY_SPLIT75.for_models(&["Keychron Q11 HE"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_SLIM_ROLL.for_models(&["MCHOSE Mix 87 III"]),
];
