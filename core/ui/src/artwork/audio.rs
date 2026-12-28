//! Obudowy sprzętu audio. Miejsca wskazują części na rysunku.
//! Lewa muszla znajduje się po prawej stronie rysunku.

use super::{Artwork, DeviceKind, LightZone, Part, Picture, Place};

pub const AUDIO_ALLOY_ROUND: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/alloy-round.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_ANGLED_SHIELD: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/angled-shield.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.23773, 0.90076)),
]);

pub const AUDIO_ARCHED_FORK: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/arched-fork.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_AVIATOR: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/aviator.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_BUTTON_EARBUDS: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 266.),
    Picture::Svg(include_str!("../../art/audio/button-earbuds.svg")),
)
.catalogue()
.parts(&[
    (Part::RightCup, Place::left(0.17344, 0.41729)),
    (Part::LeftCup, Place::right(0.82656, 0.41729)),
]);

pub const AUDIO_CABLED_EARBUDS: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 594.),
    Picture::Svg(include_str!("../../art/audio/cabled-earbuds.svg")),
)
.catalogue()
.parts(&[
    (Part::RightCup, Place::left(0.17344, 0.18687)),
    (Part::LeftCup, Place::right(0.82656, 0.18687)),
]);

pub const AUDIO_CAT_BAND: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (609., 715.),
    Picture::Svg(include_str!("../../art/audio/cat-band.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.66831, 0.12028)),
    (Part::LeftCup, Place::right(0.82594, 0.77762)),
    (Part::RightCup, Place::left(0.45977, 0.65874)),
    (Part::Microphone, Place::left(0.10837, 0.92448)),
]);

pub const AUDIO_CAT_BAND_MOBILE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (545., 715.),
    Picture::Svg(include_str!("../../art/audio/cat-band-mobile.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.62936, 0.12028)),
    (Part::LeftCup, Place::right(0.8055, 0.77762)),
    (Part::RightCup, Place::left(0.39633, 0.65874)),
]);

pub const AUDIO_COMPACT_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/compact-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
]);

pub const AUDIO_CROSS_YOKE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/cross-yoke.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_D_CUP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/d-cup.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
])
.zones(&[
    (LightZone::Left, Place::right(0.84356, 0.77252)),
    (LightZone::Right, Place::left(0.17025, 0.72672)),
]);

pub const AUDIO_DUAL_WIRE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/dual-wire.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.53067, 0.04733)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_GIMBAL_DISC: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/gimbal-disc.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_GIMBAL_RING: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/gimbal-ring.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
])
.zones(&[
    (LightZone::Left, Place::right(0.84356, 0.77252)),
    (LightZone::Right, Place::left(0.17025, 0.72672)),
]);

pub const AUDIO_HINGED_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/hinged-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.23773, 0.90076)),
]);

pub const AUDIO_HOOK_EARBUDS: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 386.),
    Picture::Svg(include_str!("../../art/audio/hook-earbuds.svg")),
)
.catalogue()
.parts(&[
    (Part::RightCup, Place::left(0.34219, 0.52073)),
    (Part::LeftCup, Place::right(0.65781, 0.52073)),
]);

pub const AUDIO_MINI_ADAPTER: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (320., 590.),
    Picture::Svg(include_str!("../../art/audio/mini-adapter.svg")),
)
.catalogue();

pub const AUDIO_NECK_LOOP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 375.),
    Picture::Svg(include_str!("../../art/audio/neck-loop.svg")),
)
.catalogue()
.parts(&[
    (Part::LeftCup, Place::right(0.86406, 0.61333)),
    (Part::RightCup, Place::left(0.25469, 0.41867)),
    (Part::Microphone, Place::left(0.41094, 0.856)),
]);

pub const AUDIO_OPEN_BACK: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/open-back.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_PISTON_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/piston-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.23773, 0.90076)),
]);

pub const AUDIO_POCKET_CASE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 405.),
    Picture::Svg(include_str!("../../art/audio/pocket-case.svg")),
)
.catalogue();

pub const AUDIO_ROUND_CUP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (609., 655.),
    Picture::Svg(include_str!("../../art/audio/round-cup.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.66831, 0.03969)),
    (Part::LeftCup, Place::right(0.82594, 0.75725)),
    (Part::RightCup, Place::left(0.45977, 0.62748)),
    (Part::Microphone, Place::left(0.10837, 0.91756)),
]);

pub const AUDIO_ROUND_MESH: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (609., 655.),
    Picture::Svg(include_str!("../../art/audio/round-mesh.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.66831, 0.03969)),
    (Part::LeftCup, Place::right(0.82594, 0.75725)),
    (Part::RightCup, Place::left(0.45977, 0.62748)),
    (Part::Microphone, Place::left(0.10837, 0.91756)),
]);

pub const AUDIO_SLING_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/sling-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_SLING_OVAL_LIT: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/sling-oval-lit.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
])
.zones(&[
    (LightZone::Left, Place::right(0.84356, 0.77252)),
    (LightZone::Right, Place::left(0.17025, 0.72672)),
]);

pub const AUDIO_SOUND_ADAPTER: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (320., 590.),
    Picture::Svg(include_str!("../../art/audio/sound-adapter.svg")),
)
.catalogue();

pub const AUDIO_SPLIT_HINGE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/split-hinge.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.23773, 0.90076)),
]);

pub const AUDIO_SPLIT_SHELL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/split-shell.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_STEM_EARBUDS: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 350.),
    Picture::Svg(include_str!("../../art/audio/stem-earbuds.svg")),
)
.catalogue()
.parts(&[
    (Part::RightCup, Place::left(0.17344, 0.31714)),
    (Part::LeftCup, Place::right(0.82656, 0.31714)),
]);

pub const AUDIO_STRAP_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/strap-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_STUDIO_BADGE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/studio-badge.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_SUSPENDED_ALLOY: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 690.),
    Picture::Svg(include_str!("../../art/audio/suspended-alloy.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.57031, 0.04493)),
    (Part::LeftCup, Place::right(0.77969, 0.74783)),
    (Part::RightCup, Place::left(0.22031, 0.74783)),
    (Part::Microphone, Place::right(0.60469, 0.86232)),
]);

pub const AUDIO_SUSPENDED_DISC: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 690.),
    Picture::Svg(include_str!("../../art/audio/suspended-disc.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.57031, 0.04493)),
    (Part::LeftCup, Place::right(0.77969, 0.74783)),
    (Part::RightCup, Place::left(0.22031, 0.74783)),
    (Part::Microphone, Place::right(0.60469, 0.86232)),
]);

pub const AUDIO_SUSPENDED_DISC_LIT: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 690.),
    Picture::Svg(include_str!("../../art/audio/suspended-disc-lit.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.57031, 0.04493)),
    (Part::LeftCup, Place::right(0.77969, 0.74783)),
    (Part::RightCup, Place::left(0.22031, 0.74783)),
    (Part::Microphone, Place::right(0.60469, 0.86232)),
])
.zones(&[
    (LightZone::Left, Place::right(0.92812, 0.74783)),
    (LightZone::Right, Place::left(0.07187, 0.74783)),
]);

pub const AUDIO_SWING_BOOM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/swing-boom.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.23773, 0.90076)),
]);

pub const AUDIO_SWIVEL_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/swivel-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_SWIVEL_SCOOP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/swivel-scoop.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58282, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_TAPERED_DISC: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/tapered-disc.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.15184, 0.90992)),
]);

pub const AUDIO_WING_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (652., 655.),
    Picture::Svg(include_str!("../../art/audio/wing-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.58436, 0.03969)),
    (Part::LeftCup, Place::right(0.84202, 0.75725)),
    (Part::RightCup, Place::left(0.3589, 0.62748)),
    (Part::Microphone, Place::left(0.23773, 0.90076)),
]);

pub const AUDIO_COMPACT_YOKE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/compact-yoke.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.11818)),
]);

pub const AUDIO_DESKTOP_CAPSULE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/desktop-capsule.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.50303)),
]);

pub const AUDIO_DESKTOP_DYNAMIC: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/desktop-dynamic.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.34545)),
]);

pub const AUDIO_DESKTOP_MINI: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/desktop-mini.svg")),
)
.catalogue()
.parts(&[(Part::Microphone, Place::right(0.5, 0.22121))]);

pub const AUDIO_DESKTOP_RGB: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/desktop-rgb.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.03939)),
    (Part::Gain, Place::left(0.5, 0.57879)),
])
.zones(&[
    (LightZone::Top, Place::left(0.5, 0.15455)),
    (LightZone::Bottom, Place::left(0.5, 0.33788)),
]);

pub const AUDIO_LOW_SHOCK: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/low-shock.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.07727)),
])
.zones(&[(LightZone::Top, Place::left(0.5, 0.37121))]);

pub const AUDIO_MIXER_BASE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/mixer-base.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Pattern, Place::left(0.20909, 0.85)),
    (Part::Gain, Place::right(0.73864, 0.83939)),
]);

pub const AUDIO_PIXEL_GRILLE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/pixel-grille.svg")),
)
.catalogue()
.parts(&[(Part::Microphone, Place::right(0.5, 0.22121))]);

pub const AUDIO_SHOCK_LATTICE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/shock-lattice.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Gain, Place::left(0.5, 0.70909)),
    (Part::Mute, Place::left(0.5, 0.03485)),
])
.zones(&[
    (LightZone::Top, Place::left(0.5, 0.15)),
    (LightZone::Bottom, Place::left(0.5, 0.30152)),
]);

pub const AUDIO_SIDE_DYNAMIC: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/side-dynamic.svg")),
)
.catalogue()
.parts(&[(Part::Microphone, Place::left(0.4, 0.16667))]);

pub const AUDIO_STUDIO_DYNAMIC: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/studio-dynamic.svg")),
)
.catalogue()
.parts(&[(Part::Microphone, Place::right(0.5, 0.22121))])
.zones(&[(LightZone::Middle, Place::right(0.5, 0.34545))]);

pub const AUDIO_STUDIO_YOKE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/studio-yoke.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.66364)),
]);

pub const AUDIO_SUSPENDED_CAPSULE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/suspended-capsule.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.5)),
]);

pub const AUDIO_SUSPENDED_FOAM: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/suspended-foam.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.33939)),
    (Part::Gain, Place::left(0.5, 0.40758)),
]);

pub const AUDIO_SUSPENDED_STUDIO: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/suspended-studio.svg")),
)
.catalogue()
.parts(&[(Part::Microphone, Place::right(0.5, 0.22121))]);

pub const AUDIO_TRIPOD_CAPSULE: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/tripod-capsule.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.05606)),
]);

pub const AUDIO_ANGLED_PAIR: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 430.),
    Picture::Svg(include_str!("../../art/audio/angled-pair.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.24444, 0.85814)),
    (LightZone::Right, Place::right(0.75556, 0.85814)),
]);

pub const AUDIO_BASS_BAR: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 458.),
    Picture::Svg(include_str!("../../art/audio/bass-bar.svg")),
)
.catalogue();

pub const AUDIO_BASS_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 355.),
    Picture::Svg(include_str!("../../art/audio/bass-stereo.svg")),
)
.catalogue();

pub const AUDIO_COMPACT_PILLOW: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (620., 400.),
    Picture::Svg(include_str!("../../art/audio/compact-pillow.svg")),
)
.catalogue();

pub const AUDIO_COMPACT_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (604., 371.),
    Picture::Svg(include_str!("../../art/audio/compact-stereo.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.25331, 0.88949)),
    (LightZone::Right, Place::right(0.74669, 0.88949)),
]);

pub const AUDIO_DESKTOP_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 371.),
    Picture::Svg(include_str!("../../art/audio/desktop-stereo.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.17, 0.88949)),
    (LightZone::Right, Place::right(0.83, 0.88949)),
]);

pub const AUDIO_FOUR_FADERS: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (444., 603.),
    Picture::Svg(include_str!("../../art/audio/four-faders.svg")),
)
.catalogue();

pub const AUDIO_POD_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 355.),
    Picture::Svg(include_str!("../../art/audio/pod-stereo.svg")),
)
.catalogue();

pub const AUDIO_SLIM_BAR: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 207.),
    Picture::Svg(include_str!("../../art/audio/slim-bar.svg")),
)
.catalogue();

pub const AUDIO_SPEAKER_PILLOW: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 398.),
    Picture::Svg(include_str!("../../art/audio/speaker-pillow.svg")),
)
.catalogue();

pub const AUDIO_STACKED_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 461.),
    Picture::Svg(include_str!("../../art/audio/stacked-stereo.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.16111, 0.9154)),
    (LightZone::Right, Place::right(0.83889, 0.9154)),
]);

pub const AUDIO_STAND_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (604., 413.),
    Picture::Svg(include_str!("../../art/audio/stand-stereo.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.24007, 0.90557)),
    (LightZone::Right, Place::right(0.75993, 0.90557)),
]);

pub const AUDIO_TILTED_STEREO: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (604., 355.),
    Picture::Svg(include_str!("../../art/audio/tilted-stereo.svg")),
)
.catalogue();

pub const AUDIO_TRACKING_BAR: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 453.),
    Picture::Svg(include_str!("../../art/audio/tracking-bar.svg")),
)
.catalogue();

pub const AUDIO_TWO_WAY_PAIR: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 432.),
    Picture::Svg(include_str!("../../art/audio/two-way-pair.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.15556, 0.91435)),
    (LightZone::Right, Place::right(0.84444, 0.91435)),
]);

pub const AUDIO_TWO_WAY_SURROUND: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (900., 530.),
    Picture::Svg(include_str!("../../art/audio/two-way-surround.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::left(0.25222, 0.87736)),
    (LightZone::Right, Place::right(0.74778, 0.87736)),
]);

pub const AUDIO_WING_BAR: Artwork = Artwork::new(
    DeviceKind::Speakers,
    &[],
    (798., 423.),
    Picture::Svg(include_str!("../../art/audio/wing-bar.svg")),
)
.catalogue();
