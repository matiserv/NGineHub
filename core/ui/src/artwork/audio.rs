//! Obudowy sprzętu audio. Miejsca wskazują części na rysunku.
//! Lewa muszla znajduje się po prawej stronie rysunku.

use super::{Artwork, DeviceKind, LightZone, Part, Picture, Place};

pub const AUDIO_ALLOY_ROUND: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (559., 672.),
    Picture::Svg(include_str!("../../art/audio/alloy-round.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49952, 0.0247)),
    (Part::LeftCup, Place::right(0.7507, 0.8058)),
    (Part::RightCup, Place::left(0.38605, 0.66174)),
    (Part::Microphone, Place::left(0.10687, 0.95194)),
]);

pub const AUDIO_ANGLED_SHIELD: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (556., 645.),
    Picture::Svg(include_str!("../../art/audio/angled-shield.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49674, 0.03128)),
    (Part::LeftCup, Place::right(0.74921, 0.84581)),
    (Part::RightCup, Place::left(0.38866, 0.69497)),
    (Part::Microphone, Place::left(0.05935, 0.9324)),
]);

pub const AUDIO_ANGLED_YOKE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (540., 678.),
    Picture::Svg(include_str!("../../art/audio/angled-yoke.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50203, 0.0249)),
    (Part::LeftCup, Place::right(0.76157, 0.81109)),
    (Part::RightCup, Place::left(0.38777, 0.66412)),
    (Part::Microphone, Place::left(0.06481, 0.94781)),
]);

pub const AUDIO_ARCHED_FORK: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (561., 691.),
    Picture::Svg(include_str!("../../art/audio/arched-fork.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50641, 0.0244)),
    (Part::LeftCup, Place::right(0.75654, 0.79225)),
    (Part::RightCup, Place::left(0.39339, 0.65082)),
    (Part::Microphone, Place::left(0.08556, 0.92994)),
]);

pub const AUDIO_AVIATOR: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (540., 664.),
    Picture::Svg(include_str!("../../art/audio/aviator.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51567, 0.02522)),
    (Part::LeftCup, Place::right(0.77505, 0.82984)),
    (Part::RightCup, Place::left(0.41687, 0.67791)),
    (Part::Microphone, Place::left(0.08148, 0.93243)),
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
    (534., 730.),
    Picture::Svg(include_str!("../../art/audio/cat-band.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.48613, 0.04773)),
    (Part::LeftCup, Place::right(0.76667, 0.80628)),
    (Part::RightCup, Place::left(0.39573, 0.68976)),
    (Part::Microphone, Place::left(0.21034, 0.94802)),
]);

pub const AUDIO_CAT_BAND_MOBILE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (534., 692.),
    Picture::Svg(include_str!("../../art/audio/cat-band-mobile.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.48613, 0.06697)),
    (Part::LeftCup, Place::right(0.76667, 0.86718)),
    (Part::RightCup, Place::left(0.39573, 0.74426)),
]);

pub const AUDIO_CAT_POINTS: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (534., 747.),
    Picture::Svg(include_str!("../../art/audio/cat-points.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.48613, 0.06204)),
    (Part::LeftCup, Place::right(0.76667, 0.80333)),
    (Part::RightCup, Place::left(0.39573, 0.68946)),
    (Part::Microphone, Place::left(0.20419, 0.95375)),
]);

pub const AUDIO_COMPACT_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (505., 642.),
    Picture::Svg(include_str!("../../art/audio/compact-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49779, 0.02509)),
    (Part::LeftCup, Place::right(0.77549, 0.85578)),
    (Part::RightCup, Place::left(0.36568, 0.7023)),
]);

pub const AUDIO_COMPACT_RING: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (530., 684.),
    Picture::Svg(include_str!("../../art/audio/compact-ring.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.52094, 0.02353)),
    (Part::LeftCup, Place::right(0.78538, 0.805)),
    (Part::RightCup, Place::left(0.3951, 0.65959)),
    (Part::Microphone, Place::left(0.07547, 0.94052)),
]);

pub const AUDIO_COMPACT_RING_LIT: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (530., 684.),
    Picture::Svg(include_str!("../../art/audio/compact-ring-lit.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.52094, 0.02353)),
    (Part::LeftCup, Place::right(0.78538, 0.805)),
    (Part::RightCup, Place::left(0.3951, 0.65959)),
    (Part::Microphone, Place::left(0.07547, 0.94052)),
]);

pub const AUDIO_CROSS_YOKE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (544., 679.),
    Picture::Svg(include_str!("../../art/audio/cross-yoke.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.5057, 0.02497)),
    (Part::LeftCup, Place::right(0.76348, 0.80382)),
    (Part::RightCup, Place::left(0.3953, 0.65833)),
    (Part::Microphone, Place::left(0.07169, 0.94213)),
]);

pub const AUDIO_CURVED_WING: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (514., 659.),
    Picture::Svg(include_str!("../../art/audio/curved-wing.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50066, 0.02552)),
    (Part::LeftCup, Place::right(0.77325, 0.84661)),
    (Part::RightCup, Place::left(0.40008, 0.69413)),
    (Part::Microphone, Place::left(0.06226, 0.93459)),
]);

pub const AUDIO_DUAL_WIRE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (540., 708.),
    Picture::Svg(include_str!("../../art/audio/dual-wire.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.43532, 0.03445)),
    (Part::LeftCup, Place::right(0.75949, 0.80469)),
    (Part::RightCup, Place::left(0.41325, 0.66447)),
    (Part::Microphone, Place::left(0.05185, 0.95441)),
]);

pub const AUDIO_D_CUP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (541., 686.),
    Picture::Svg(include_str!("../../art/audio/d-cup.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51589, 0.02461)),
    (Part::LeftCup, Place::right(0.77495, 0.80163)),
    (Part::RightCup, Place::left(0.41723, 0.65592)),
    (Part::Microphone, Place::left(0.07948, 0.93675)),
])
.zones(&[
    (LightZone::Left, Place::right(0.74074, 0.70352)),
    (LightZone::Right, Place::left(0.10444, 0.67688)),
]);

pub const AUDIO_EDGE_LIT_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (525., 675.),
    Picture::Svg(include_str!("../../art/audio/edge-lit-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51066, 0.02722)),
    (Part::LeftCup, Place::right(0.77794, 0.81107)),
    (Part::RightCup, Place::left(0.41526, 0.66554)),
    (Part::Microphone, Place::left(0.06095, 0.95202)),
]);

pub const AUDIO_FABRIC_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (503., 654.),
    Picture::Svg(include_str!("../../art/audio/fabric-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49855, 0.02506)),
    (Part::LeftCup, Place::right(0.77684, 0.85068)),
    (Part::RightCup, Place::left(0.36604, 0.69577)),
]);

pub const AUDIO_FABRIC_OVAL_BOOM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (521., 679.),
    Picture::Svg(include_str!("../../art/audio/fabric-oval-boom.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51458, 0.02449)),
    (Part::LeftCup, Place::right(0.78326, 0.81971)),
    (Part::RightCup, Place::left(0.38665, 0.6705)),
    (Part::Microphone, Place::left(0.06142, 0.95262)),
]);

pub const AUDIO_FACET_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (510., 656.),
    Picture::Svg(include_str!("../../art/audio/facet-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50227, 0.02536)),
    (Part::LeftCup, Place::right(0.77758, 0.83231)),
    (Part::RightCup, Place::left(0.37137, 0.68493)),
    (Part::Microphone, Place::left(0.05882, 0.94503)),
]);

pub const AUDIO_FLAT_BOW: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (514., 682.),
    Picture::Svg(include_str!("../../art/audio/flat-bow.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.45864, 0.02828)),
    (Part::LeftCup, Place::right(0.78486, 0.81388)),
    (Part::RightCup, Place::left(0.38526, 0.67067)),
    (Part::Microphone, Place::left(0.05253, 0.95339)),
]);

pub const AUDIO_FLIP_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (516., 656.),
    Picture::Svg(include_str!("../../art/audio/flip-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49871, 0.0261)),
    (Part::LeftCup, Place::right(0.77032, 0.85001)),
    (Part::RightCup, Place::left(0.40494, 0.69735)),
    (Part::Microphone, Place::left(0.08773, 0.9401)),
]);

pub const AUDIO_GIMBAL_DISC: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (554., 684.),
    Picture::Svg(include_str!("../../art/audio/gimbal-disc.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50018, 0.02465)),
    (Part::LeftCup, Place::right(0.75378, 0.79677)),
    (Part::RightCup, Place::left(0.38565, 0.6566)),
    (Part::Microphone, Place::left(0.07401, 0.93946)),
]);

pub const AUDIO_GIMBAL_RING: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (554., 684.),
    Picture::Svg(include_str!("../../art/audio/gimbal-ring.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50018, 0.02465)),
    (Part::LeftCup, Place::right(0.75347, 0.80036)),
    (Part::RightCup, Place::left(0.38572, 0.65748)),
    (Part::Microphone, Place::left(0.07401, 0.93946)),
])
.zones(&[
    (LightZone::Left, Place::right(0.91684, 0.70893)),
    (LightZone::Right, Place::left(0.08917, 0.67927)),
]);

pub const AUDIO_HALO_WIRE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (514., 663.),
    Picture::Svg(include_str!("../../art/audio/halo-wire.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.43535, 0.03374)),
    (Part::LeftCup, Place::right(0.77175, 0.84916)),
    (Part::RightCup, Place::left(0.36829, 0.70613)),
    (Part::Microphone, Place::left(0.1204, 0.9565)),
]);

pub const AUDIO_HINGED_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (500., 644.),
    Picture::Svg(include_str!("../../art/audio/hinged-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49837, 0.02531)),
    (Part::LeftCup, Place::right(0.77936, 0.86389)),
    (Part::RightCup, Place::left(0.35482, 0.71549)),
]);

pub const AUDIO_HINGED_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (524., 648.),
    Picture::Svg(include_str!("../../art/audio/hinged-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51376, 0.02617)),
    (Part::LeftCup, Place::right(0.78129, 0.8572)),
    (Part::RightCup, Place::left(0.39917, 0.7039)),
    (Part::Microphone, Place::left(0.05916, 0.93858)),
]);

pub const AUDIO_HONEY_WINDOW: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (528., 682.),
    Picture::Svg(include_str!("../../art/audio/honey-window.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50966, 0.02411)),
    (Part::LeftCup, Place::right(0.77477, 0.81802)),
    (Part::RightCup, Place::left(0.4118, 0.66865)),
    (Part::Microphone, Place::left(0.0625, 0.95034)),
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

pub const AUDIO_LIGHT_BAR: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (541., 683.),
    Picture::Svg(include_str!("../../art/audio/light-bar.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.5048, 0.02656)),
    (Part::LeftCup, Place::right(0.76416, 0.80575)),
    (Part::RightCup, Place::left(0.41222, 0.66181)),
    (Part::Microphone, Place::left(0.06839, 0.94489)),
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
    (572., 386.),
    Picture::Svg(include_str!("../../art/audio/neck-loop.svg")),
)
.catalogue()
.parts(&[
    (Part::LeftCup, Place::right(0.68451, 0.78798)),
    (Part::RightCup, Place::left(0.21047, 0.52646)),
    (Part::Microphone, Place::left(0.18081, 0.92118)),
]);

pub const AUDIO_OPEN_BACK: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (552., 689.),
    Picture::Svg(include_str!("../../art/audio/open-back.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50018, 0.02472)),
    (Part::LeftCup, Place::right(0.75407, 0.80701)),
    (Part::RightCup, Place::left(0.37633, 0.66274)),
    (Part::Microphone, Place::left(0.07246, 0.94154)),
]);

pub const AUDIO_PELTA_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (539., 686.),
    Picture::Svg(include_str!("../../art/audio/pelta-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51966, 0.0251)),
    (Part::LeftCup, Place::right(0.77984, 0.79816)),
    (Part::RightCup, Place::left(0.4206, 0.6538)),
    (Part::Microphone, Place::left(0.08163, 0.93507)),
]);

pub const AUDIO_PISTON_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (520., 660.),
    Picture::Svg(include_str!("../../art/audio/piston-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51086, 0.0268)),
    (Part::LeftCup, Place::right(0.78071, 0.842)),
    (Part::RightCup, Place::left(0.41453, 0.69317)),
    (Part::Microphone, Place::left(0.06154, 0.93309)),
]);

pub const AUDIO_POCKET_CASE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (640., 405.),
    Picture::Svg(include_str!("../../art/audio/pocket-case.svg")),
)
.catalogue();

pub const AUDIO_RING_ROUND: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (509., 649.),
    Picture::Svg(include_str!("../../art/audio/ring-round.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49826, 0.0258)),
    (Part::LeftCup, Place::right(0.77445, 0.83768)),
    (Part::RightCup, Place::left(0.3703, 0.69147)),
    (Part::Microphone, Place::left(0.11589, 0.95633)),
]);

pub const AUDIO_ROUND_CUP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (529., 685.),
    Picture::Svg(include_str!("../../art/audio/round-cup.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50322, 0.02464)),
    (Part::LeftCup, Place::right(0.7688, 0.79129)),
    (Part::RightCup, Place::left(0.39587, 0.65096)),
    (Part::Microphone, Place::left(0.07183, 0.94363)),
]);

pub const AUDIO_ROUND_MESH: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (557., 673.),
    Picture::Svg(include_str!("../../art/audio/round-mesh.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49938, 0.02538)),
    (Part::LeftCup, Place::right(0.75177, 0.80389)),
    (Part::RightCup, Place::left(0.3944, 0.66252)),
    (Part::Microphone, Place::left(0.09042, 0.95209)),
]);

pub const AUDIO_ROUND_SLIM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (500., 664.),
    Picture::Svg(include_str!("../../art/audio/round-slim.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49801, 0.02511)),
    (Part::LeftCup, Place::right(0.779, 0.81601)),
    (Part::RightCup, Place::left(0.35779, 0.67198)),
    (Part::Microphone, Place::left(0.08681, 0.95334)),
]);

pub const AUDIO_SLING_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (505., 671.),
    Picture::Svg(include_str!("../../art/audio/sling-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49804, 0.02497)),
    (Part::LeftCup, Place::right(0.77556, 0.8491)),
    (Part::RightCup, Place::left(0.37915, 0.7005)),
    (Part::Microphone, Place::left(0.0699, 0.95259)),
]);

pub const AUDIO_SLING_OVAL_LIT: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (505., 671.),
    Picture::Svg(include_str!("../../art/audio/sling-oval-lit.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49804, 0.02497)),
    (Part::LeftCup, Place::right(0.77556, 0.8491)),
    (Part::RightCup, Place::left(0.37915, 0.7005)),
    (Part::Microphone, Place::left(0.0699, 0.95259)),
])
.zones(&[
    (LightZone::Left, Place::right(0.95579, 0.76049)),
    (LightZone::Right, Place::left(0.05963, 0.72132)),
]);

pub const AUDIO_SLOTTED_YOKE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (552., 679.),
    Picture::Svg(include_str!("../../art/audio/slotted-yoke.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49914, 0.02497)),
    (Part::LeftCup, Place::right(0.75319, 0.80382)),
    (Part::RightCup, Place::left(0.39034, 0.65833)),
    (Part::Microphone, Place::left(0.07142, 0.94213)),
]);

pub const AUDIO_SOLID_ARM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (506., 673.),
    Picture::Svg(include_str!("../../art/audio/solid-arm.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49767, 0.02466)),
    (Part::LeftCup, Place::right(0.77448, 0.834)),
    (Part::RightCup, Place::left(0.38565, 0.68428)),
    (Part::Microphone, Place::left(0.09012, 0.94128)),
]);

pub const AUDIO_SOUND_ADAPTER: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (300., 648.),
    Picture::Svg(include_str!("../../art/audio/sound-adapter.svg")),
)
.catalogue();

pub const AUDIO_SPLIT_HINGE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (518., 680.),
    Picture::Svg(include_str!("../../art/audio/split-hinge.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49883, 0.02419)),
    (Part::LeftCup, Place::right(0.76972, 0.82417)),
    (Part::RightCup, Place::left(0.38285, 0.68027)),
    (Part::Microphone, Place::left(0.06866, 0.93306)),
]);

pub const AUDIO_SPLIT_SHELL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (536., 682.),
    Picture::Svg(include_str!("../../art/audio/split-shell.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51324, 0.02455)),
    (Part::LeftCup, Place::right(0.77504, 0.80254)),
    (Part::RightCup, Place::left(0.40737, 0.65887)),
    (Part::Microphone, Place::left(0.07276, 0.94204)),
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

pub const AUDIO_STRAP_BOW: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (526., 685.),
    Picture::Svg(include_str!("../../art/audio/strap-bow.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50015, 0.02284)),
    (Part::LeftCup, Place::right(0.76676, 0.84485)),
    (Part::RightCup, Place::left(0.39231, 0.70046)),
    (Part::Microphone, Place::left(0.06464, 0.93876)),
]);

pub const AUDIO_STRAP_FLIP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (519., 672.),
    Picture::Svg(include_str!("../../art/audio/strap-flip.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.5069, 0.02976)),
    (Part::LeftCup, Place::right(0.77706, 0.84342)),
    (Part::RightCup, Place::left(0.39761, 0.69591)),
    (Part::Microphone, Place::left(0.06551, 0.9387)),
]);

pub const AUDIO_STRAP_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (519., 672.),
    Picture::Svg(include_str!("../../art/audio/strap-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.5069, 0.02976)),
    (Part::LeftCup, Place::right(0.77706, 0.84342)),
    (Part::RightCup, Place::left(0.39761, 0.69591)),
    (Part::Microphone, Place::left(0.06551, 0.9387)),
]);

pub const AUDIO_STUDIO_BADGE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (547., 686.),
    Picture::Svg(include_str!("../../art/audio/studio-badge.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51024, 0.02458)),
    (Part::LeftCup, Place::right(0.76708, 0.79445)),
    (Part::RightCup, Place::left(0.39424, 0.65469)),
    (Part::Microphone, Place::left(0.07861, 0.93672)),
]);

pub const AUDIO_SUSPENDED_ALLOY: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (487., 683.),
    Picture::Svg(include_str!("../../art/audio/suspended-alloy.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.47891, 0.0235)),
    (Part::LeftCup, Place::right(0.73305, 0.84402)),
    (Part::RightCup, Place::left(0.38467, 0.71018)),
    (Part::Microphone, Place::left(0.14183, 0.94556)),
]);

pub const AUDIO_SUSPENDED_DISC: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (487., 683.),
    Picture::Svg(include_str!("../../art/audio/suspended-disc.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.47891, 0.0235)),
    (Part::LeftCup, Place::right(0.73305, 0.84402)),
    (Part::RightCup, Place::left(0.38467, 0.71018)),
    (Part::Microphone, Place::left(0.14183, 0.94556)),
]);

pub const AUDIO_SUSPENDED_FOAM_BOOM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (487., 683.),
    Picture::Svg(include_str!("../../art/audio/suspended-foam-boom.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.47891, 0.0235)),
    (Part::LeftCup, Place::right(0.73305, 0.84402)),
    (Part::RightCup, Place::left(0.38467, 0.71018)),
    (Part::Microphone, Place::left(0.13552, 0.89605)),
]);

pub const AUDIO_SUSPENDED_DISC_LIT: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (487., 683.),
    Picture::Svg(include_str!("../../art/audio/suspended-disc-lit.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.47891, 0.0235)),
    (Part::LeftCup, Place::right(0.73305, 0.84402)),
    (Part::RightCup, Place::left(0.38467, 0.71018)),
    (Part::Microphone, Place::left(0.14183, 0.94556)),
])
.zones(&[
    (LightZone::Left, Place::right(0.88671, 0.74961)),
    (LightZone::Right, Place::left(0.11088, 0.7383)),
]);

pub const AUDIO_SWING_BOOM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (512., 675.),
    Picture::Svg(include_str!("../../art/audio/swing-boom.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49791, 0.02457)),
    (Part::LeftCup, Place::right(0.77164, 0.84073)),
    (Part::RightCup, Place::left(0.37089, 0.69329)),
    (Part::Microphone, Place::left(0.09834, 0.94694)),
]);

pub const AUDIO_SWIVEL_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (505., 655.),
    Picture::Svg(include_str!("../../art/audio/swivel-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49804, 0.02518)),
    (Part::LeftCup, Place::right(0.77556, 0.8458)),
    (Part::RightCup, Place::left(0.37915, 0.69357)),
    (Part::Microphone, Place::left(0.0699, 0.95182)),
]);

pub const AUDIO_SWIVEL_SCOOP: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (536., 688.),
    Picture::Svg(include_str!("../../art/audio/swivel-scoop.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51324, 0.02442)),
    (Part::LeftCup, Place::right(0.77472, 0.80784)),
    (Part::RightCup, Place::left(0.40745, 0.66274)),
    (Part::Microphone, Place::left(0.07276, 0.94257)),
]);

pub const AUDIO_TALL_VENTS: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (519., 680.),
    Picture::Svg(include_str!("../../art/audio/tall-vents.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49919, 0.02772)),
    (Part::LeftCup, Place::right(0.76784, 0.84204)),
    (Part::RightCup, Place::left(0.40309, 0.68344)),
    (Part::Microphone, Place::left(0.0578, 0.91972)),
]);

pub const AUDIO_TAPERED_DISC: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (529., 683.),
    Picture::Svg(include_str!("../../art/audio/tapered-disc.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50322, 0.0244)),
    (Part::LeftCup, Place::right(0.76848, 0.79471)),
    (Part::RightCup, Place::left(0.40224, 0.65107)),
    (Part::Microphone, Place::left(0.07183, 0.9439)),
]);

pub const AUDIO_TAPERED_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (528., 683.),
    Picture::Svg(include_str!("../../art/audio/tapered-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50417, 0.0244)),
    (Part::LeftCup, Place::right(0.76945, 0.80009)),
    (Part::RightCup, Place::left(0.40312, 0.65238)),
    (Part::Microphone, Place::left(0.07197, 0.9439)),
]);

pub const AUDIO_TRIPLE_PAD: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (560., 656.),
    Picture::Svg(include_str!("../../art/audio/triple-pad.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.5424, 0.02665)),
    (Part::LeftCup, Place::right(0.79258, 0.8516)),
    (Part::RightCup, Place::left(0.44116, 0.69862)),
    (Part::Microphone, Place::left(0.06071, 0.92926)),
]);

pub const AUDIO_TROOPER: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (510., 644.),
    Picture::Svg(include_str!("../../art/audio/trooper.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49753, 0.02969)),
    (Part::LeftCup, Place::right(0.77267, 0.84664)),
    (Part::RightCup, Place::left(0.38626, 0.6945)),
    (Part::Microphone, Place::left(0.06544, 0.94079)),
]);

pub const AUDIO_TWIN_BOW_OVAL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (527., 693.),
    Picture::Svg(include_str!("../../art/audio/twin-bow-oval.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.45774, 0.03077)),
    (Part::LeftCup, Place::right(0.77103, 0.81886)),
    (Part::RightCup, Place::left(0.40045, 0.67605)),
    (Part::Microphone, Place::left(0.05693, 0.95439)),
]);

pub const AUDIO_TWIN_BOW_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (518., 673.),
    Picture::Svg(include_str!("../../art/audio/twin-bow-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.43853, 0.03337)),
    (Part::LeftCup, Place::right(0.76655, 0.85676)),
    (Part::RightCup, Place::left(0.40601, 0.70649)),
    (Part::Microphone, Place::right(0.58393, 0.6321)),
]);

pub const AUDIO_UPRIGHT_BOOM: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (519., 630.),
    Picture::Svg(include_str!("../../art/audio/upright-boom.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::left(0.49824, 0.02697)),
    (Part::LeftCup, Place::right(0.76911, 0.86333)),
    (Part::RightCup, Place::left(0.38879, 0.71222)),
    (Part::Microphone, Place::right(0.61194, 0.33688)),
]);

pub const AUDIO_WEDGE_SHELL: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (537., 682.),
    Picture::Svg(include_str!("../../art/audio/wedge-shell.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.51229, 0.02438)),
    (Part::LeftCup, Place::right(0.77362, 0.80205)),
    (Part::RightCup, Place::left(0.3942, 0.65899)),
    (Part::Microphone, Place::left(0.07263, 0.94187)),
]);

pub const AUDIO_WIDE_BOW: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (536., 689.),
    Picture::Svg(include_str!("../../art/audio/wide-bow.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50899, 0.02476)),
    (Part::LeftCup, Place::right(0.77095, 0.8298)),
    (Part::RightCup, Place::left(0.4124, 0.68867)),
    (Part::Microphone, Place::left(0.05224, 0.94544)),
]);

pub const AUDIO_WING_SQUARE: Artwork = Artwork::new(
    DeviceKind::Headset,
    &[],
    (524., 671.),
    Picture::Svg(include_str!("../../art/audio/wing-square.svg")),
)
.catalogue()
.parts(&[
    (Part::Headband, Place::right(0.50158, 0.02698)),
    (Part::LeftCup, Place::right(0.76812, 0.84492)),
    (Part::RightCup, Place::left(0.40629, 0.68803)),
    (Part::Microphone, Place::left(0.05725, 0.90324)),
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

pub const AUDIO_DESKTOP_CYLINDER: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/desktop-cylinder.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22727)),
    (Part::Mute, Place::left(0.5, 0.65)),
]);

pub const AUDIO_DESKTOP_DIAL: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (440., 660.),
    Picture::Svg(include_str!("../../art/audio/desktop-dial.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.5, 0.22121)),
    (Part::Mute, Place::left(0.5, 0.64848)),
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

pub const AUDIO_SPIDER_ARM: Artwork = Artwork::new(
    DeviceKind::Microphone,
    &[],
    (540., 660.),
    Picture::Svg(include_str!("../../art/audio/spider-arm.svg")),
)
.catalogue()
.parts(&[
    (Part::Microphone, Place::right(0.40741, 0.16667)),
    (Part::Mute, Place::left(0.2963, 0.02121)),
]);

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
    (720., 354.),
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
    (LightZone::Left, Place::left(0.25497, 0.91644)),
    (LightZone::Right, Place::right(0.74503, 0.91644)),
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
