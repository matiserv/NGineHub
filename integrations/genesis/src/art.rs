//! Original NGineHub schematics. Positions are fractions of the unscaled illustration.
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyLayout, Keys, Picture},
};

pub const ALL: &[Artwork] = &[
    Artwork::new(
        DeviceKind::Keyboard,
        &["Thor 230"],
        (900., 342.),
        Picture::Svg(include_str!("../art/thor-230.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01333,
        y: 0.03509,
        width: 0.97333,
        columns: 18.25,
    })
    .layout(KeyLayout::Tenkeyless),
    Artwork::new(
        DeviceKind::Keyboard,
        &["Thor 303 TKL"],
        (900., 316.),
        Picture::Svg(include_str!("../art/thor-303.svg")),
    )
    .catalogue()
    .keys(Keys {
        x: 0.01333,
        y: 0.03797,
        width: 0.97333,
        columns: 18.25,
    })
    .layout(KeyLayout::IsoTkl),
    ngine_ui::artwork::keys::KEY_FULL_FRAME.for_models(&["Thor 404"]),
    ngine_ui::artwork::keys::KEY_FULL_PLATE.for_models(&["Thor 300", "Thor 300 RGB", "Thor 303"]),
    ngine_ui::artwork::keys::KEY_FULL_RAIL.for_models(&["Thor 210 RGB"]),
    ngine_ui::artwork::keys::KEY_MINI_LOW.for_models(&["Thor 660"]),
    ngine_ui::artwork::keys::KEY_TENKEYLESS_FRAME.for_models(&["Thor 230 Lite", "Thor 404 TKL"]),
    ngine_ui::artwork::audio::AUDIO_RING_ROUND.for_models(&["Neon XV"]),
    ngine_ui::artwork::audio::AUDIO_TALL_VENTS.for_models(&["HX88"]),
    ngine_ui::artwork::audio::AUDIO_ARCHED_FORK.for_models(&["Toron 706"]),
    ngine_ui::artwork::audio::AUDIO_GIMBAL_RING.for_models(&["Neon 764 Black", "Neon 764 White"]),
    ngine_ui::artwork::audio::AUDIO_SIDE_DYNAMIC.for_models(&["Radium 350D"]),
    ngine_ui::artwork::audio::AUDIO_SUSPENDED_FOAM.for_models(&["Radium 600 G2"]),
    ngine_ui::artwork::audio::AUDIO_TRIPOD_CAPSULE.for_models(&["Radium 250"]),
    ngine_ui::artwork::mice::BALANCED_VEE.for_models(&["Xenon 220 G2"]),
    ngine_ui::artwork::mice::LOW_SWITCH.for_models(&["Zircon 500", "Zircon 500 G2"]),
    ngine_ui::artwork::mice::OVAL_GRIP.for_models(&["Xenon 200"]),
    ngine_ui::artwork::mice::OVAL_RAILS.for_models(&["Krypton 510"]),
    ngine_ui::artwork::mice::RIGHT_GLOW.for_models(&["Xenon 770"]),
    ngine_ui::artwork::mice::SLIM_SPLIT.for_models(&[
        "Zircon 660",
        "Zircon 660 Pro",
        "Zircon 880 Pro 8K",
        "Zircon XIII",
    ]),
];
