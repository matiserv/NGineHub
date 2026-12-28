//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyLayout, Keys, Picture},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Thor 230"],
        (894., 342.),
        Picture::Svg(include_str!("../art/thor-230.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01007,
        y: 0.02632,
        width: 0.97987,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Thor 303 TKL"],
        (894., 313.),
        Picture::Svg(include_str!("../art/thor-303.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01007,
        y: 0.02875,
        width: 0.97987,
        columns: 18.25,
    })
    .layout(KeyLayout::IsoTkl),
    ngine_ui::artwork::audio::AUDIO_ARCHED_FORK.for_models(&["Toron 706"]),
    ngine_ui::artwork::audio::AUDIO_GIMBAL_RING.for_models(&["Neon 764 Black", "Neon 764 White"]),
    ngine_ui::artwork::audio::AUDIO_ROUND_MESH.for_models(&["Neon XV"]),
    ngine_ui::artwork::audio::AUDIO_SIDE_DYNAMIC.for_models(&["Radium 350D"]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_FOAM.for_models(&["Radium 600 G2"]),
    ngine_ui::artwork::audio::AUDIO_TRIPOD_CAPSULE.for_models(&["Radium 250"]),
    ngine_ui::artwork::audio::AUDIO_WING_SQUARE.for_models(&["HX88"]),
    ngine_ui::artwork::keys::KEY_FULL_FLAT_RAIL.for_models(&[
        "Thor 210 RGB",
        "Thor 300",
        "Thor 300 RGB",
        "Thor 303",
        "Thor 404",
    ]),
    ngine_ui::artwork::keys::KEY_MINI_LOW_FLAT.for_models(&["Thor 660"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FLAT_LOW.for_models(&["Thor 230 Lite"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_RAIL.for_models(&["Thor 404 TKL"]),
    ngine_ui::artwork::mice::ANGLED_RAILS.for_models(&["Xenon 220 G2"]),
    ngine_ui::artwork::mice::CUT_SWITCH.for_models(&["Xenon 770"]),
    ngine_ui::artwork::mice::LOW_SWITCH.for_models(&["Zircon 500", "Zircon 500 G2"]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["Xenon 200"]),
    ngine_ui::artwork::mice::OVAL_RAILS.for_models(&["Krypton 510"]),
    ngine_ui::artwork::mice::SLIM_SPLIT.for_models(&[
        "Zircon 660",
        "Zircon 660 Pro",
        "Zircon 880 Pro 8K",
        "Zircon XIII",
    ]),
];
