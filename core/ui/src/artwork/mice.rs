//! Reusable mouse enclosures and normalized reference positions.
//! The integration selects the enclosure. The driver supplies the actual
//! buttons and light zones, including the presence of a side keypad.
use super::{Artwork, DeviceKind, LightZone, MouseButton, Picture, Place};

pub const AMBIDEXTROUS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/ambidextrous.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.15791)),
    (MouseButton::Middle, Place::right(0.5, 0.20947)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26103)),
    (MouseButton::Forward, Place::left(0.26606, 0.42574)),
    (MouseButton::Back, Place::left(0.27428, 0.5469)),
    (MouseButton::Left, Place::left(0.36707, 0.20947)),
    (MouseButton::Right, Place::right(0.63293, 0.20947)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20947)),
    (LightZone::Logo, Place::right(0.5, 0.75405)),
]);

pub const ANGLED_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/angled-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5294, 0.18583)),
    (MouseButton::Middle, Place::right(0.5294, 0.23739)),
    (MouseButton::WheelDown, Place::right(0.5294, 0.28896)),
    (MouseButton::Dpi, Place::right(0.5294, 0.38242)),
    (MouseButton::Forward, Place::left(0.25503, 0.5)),
    (MouseButton::Back, Place::left(0.23935, 0.59799)),
    (MouseButton::TiltLeft, Place::right(0.49971, 0.23739)),
    (MouseButton::TiltRight, Place::right(0.55908, 0.23739)),
    (MouseButton::Left, Place::left(0.40452, 0.23739)),
    (MouseButton::Right, Place::right(0.65688, 0.23739)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5294, 0.23739)),
    (LightZone::Left, Place::left(0.33477, 0.50659)),
    (LightZone::Right, Place::right(0.72796, 0.50454)),
    (LightZone::Logo, Place::right(0.5147, 0.85275)),
]);

pub const BALANCED_CREASE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-crease.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.09356)),
    (MouseButton::Middle, Place::right(0.5, 0.14512)),
    (MouseButton::WheelDown, Place::right(0.5, 0.19668)),
    (MouseButton::Dpi, Place::right(0.5, 0.25274)),
    (MouseButton::Forward, Place::left(0.25238, 0.35779)),
    (MouseButton::Back, Place::left(0.27293, 0.47438)),
    (MouseButton::Left, Place::left(0.37647, 0.14512)),
    (MouseButton::Right, Place::right(0.62353, 0.14512)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.14512)),
    (LightZone::Logo, Place::right(0.5, 0.67552)),
]);

pub const BALANCED_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.17901)),
    (MouseButton::Middle, Place::right(0.5, 0.23057)),
    (MouseButton::WheelDown, Place::right(0.5, 0.28213)),
    (MouseButton::Dpi, Place::right(0.5, 0.34871)),
    (MouseButton::Forward, Place::left(0.27325, 0.41787)),
    (MouseButton::Back, Place::left(0.27717, 0.56628)),
    (MouseButton::Left, Place::left(0.37043, 0.23057)),
    (MouseButton::Right, Place::right(0.62957, 0.23057)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.23057)),
    (LightZone::Bottom, Place::right(0.5, 0.95511)),
    (LightZone::Left, Place::left(0.26903, 0.7042)),
    (LightZone::Right, Place::right(0.73097, 0.7042)),
    (LightZone::Logo, Place::right(0.5, 0.77808)),
]);

pub const BALANCED_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.13394)),
    (MouseButton::Middle, Place::right(0.5, 0.1855)),
    (MouseButton::WheelDown, Place::right(0.5, 0.23706)),
    (MouseButton::Dpi, Place::right(0.5, 0.30575)),
    (MouseButton::Forward, Place::left(0.255, 0.19475)),
    (MouseButton::Back, Place::left(0.27344, 0.3705)),
    (MouseButton::Left, Place::left(0.35172, 0.1855)),
    (MouseButton::Right, Place::right(0.64828, 0.1855)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.1855)),
    (LightZone::Bottom, Place::right(0.5, 0.93475)),
    (LightZone::Logo, Place::right(0.5, 0.7775)),
]);

pub const BALANCED_VEE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-vee.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.16169)),
    (MouseButton::Middle, Place::right(0.5, 0.21325)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26481)),
    (MouseButton::Dpi, Place::right(0.5, 0.34645)),
    (MouseButton::Forward, Place::left(0.26007, 0.352)),
    (MouseButton::Back, Place::left(0.26981, 0.47919)),
    (MouseButton::Left, Place::left(0.36378, 0.21325)),
    (MouseButton::Right, Place::right(0.63622, 0.21325)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21325)),
    (LightZone::Logo, Place::right(0.5, 0.796)),
]);

pub const BALANCED_WING: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-wing.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.14154)),
    (MouseButton::Middle, Place::right(0.5, 0.19311)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24467)),
    (MouseButton::Dpi, Place::right(0.5, 0.33143)),
    (MouseButton::Forward, Place::left(0.27984, 0.27379)),
    (MouseButton::Back, Place::left(0.29151, 0.3977)),
    (MouseButton::Left, Place::left(0.37694, 0.19311)),
    (MouseButton::Right, Place::right(0.62306, 0.19311)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19311)),
    (LightZone::Right, Place::right(0.7046, 0.44669)),
    (LightZone::Left, Place::left(0.2954, 0.44669)),
    (LightZone::Logo, Place::right(0.5, 0.74062)),
]);

pub const BODY_SECTIONS: &[(LightZone, Place)] = &[
    (LightZone::Top, Place::right(0.5, 0.1)),
    (LightZone::Middle, Place::left(0.5, 0.5)),
    (LightZone::Bottom, Place::right(0.5, 0.87)),
];

pub const CENTRE_PLATE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/centre-plate.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.16253)),
    (MouseButton::Middle, Place::right(0.5, 0.21409)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26565)),
    (MouseButton::Dpi, Place::right(0.5, 0.38227)),
    (MouseButton::Forward, Place::left(0.27136, 0.40049)),
    (MouseButton::Back, Place::left(0.26533, 0.56447)),
    (MouseButton::Left, Place::left(0.37741, 0.21409)),
    (MouseButton::Right, Place::right(0.62259, 0.21409)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21409)),
    (LightZone::Logo, Place::right(0.5, 0.71864)),
]);

pub const CHARGE_DOCK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/charge-dock.svg")),
)
.catalogue();

pub const CHEVRON_BAR: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/chevron-bar.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49572, 0.17436)),
    (MouseButton::Middle, Place::left(0.49572, 0.22593)),
    (MouseButton::WheelDown, Place::left(0.49572, 0.27749)),
    (MouseButton::Dpi, Place::left(0.49572, 0.43148)),
    (MouseButton::Forward, Place::left(0.28546, 0.36725)),
    (MouseButton::Back, Place::left(0.29587, 0.49358)),
    (MouseButton::Left, Place::left(0.37702, 0.22593)),
    (MouseButton::Right, Place::right(0.6187, 0.22593)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49572, 0.22593)),
    (LightZone::Left, Place::left(0.44861, 0.44005)),
    (LightZone::Right, Place::right(0.71412, 0.50428)),
    (LightZone::Logo, Place::left(0.49572, 0.80833)),
]);

pub const CLASSIC_SLIM: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/classic-slim.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.13394)),
    (MouseButton::Middle, Place::right(0.5, 0.1855)),
    (MouseButton::WheelDown, Place::right(0.5, 0.23706)),
    (MouseButton::Left, Place::left(0.36355, 0.1855)),
    (MouseButton::Right, Place::right(0.63645, 0.1855)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.1855)),
    (LightZone::Logo, Place::right(0.5, 0.7775)),
]);

pub const COMPACT_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/compact-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49492, 0.18669)),
    (MouseButton::Middle, Place::left(0.49492, 0.23826)),
    (MouseButton::WheelDown, Place::left(0.49492, 0.28982)),
    (MouseButton::Dpi, Place::right(0.49746, 0.39581)),
    (MouseButton::Forward, Place::left(0.28848, 0.284)),
    (MouseButton::Back, Place::left(0.2712, 0.59657)),
    (MouseButton::Left, Place::left(0.38025, 0.23826)),
    (MouseButton::Right, Place::right(0.61493, 0.23826)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49492, 0.23826)),
    (LightZone::Logo, Place::left(0.49492, 0.83798)),
]);

pub const COMPACT_ROUND: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/compact-round.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.18082)),
    (MouseButton::Middle, Place::right(0.5, 0.23238)),
    (MouseButton::WheelDown, Place::right(0.5, 0.28394)),
    (MouseButton::Dpi, Place::right(0.5, 0.39432)),
    (MouseButton::Forward, Place::left(0.22772, 0.41079)),
    (MouseButton::Back, Place::left(0.2179, 0.53843)),
    (MouseButton::Left, Place::left(0.35738, 0.23238)),
    (MouseButton::Right, Place::right(0.64262, 0.23238)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.23238)),
    (LightZone::Logo, Place::right(0.5, 0.73743)),
]);

pub const CROSS_BAR: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cross-bar.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5109, 0.18215)),
    (MouseButton::Middle, Place::right(0.5109, 0.23371)),
    (MouseButton::WheelDown, Place::right(0.5109, 0.28527)),
    (MouseButton::Dpi, Place::right(0.5109, 0.4237)),
    (MouseButton::TiltLeft, Place::left(0.48121, 0.23371)),
    (MouseButton::TiltRight, Place::right(0.54059, 0.23371)),
    (MouseButton::Forward, Place::left(0.28838, 0.41124)),
    (MouseButton::Back, Place::left(0.27145, 0.49844)),
    (MouseButton::Left, Place::left(0.38846, 0.23371)),
    (MouseButton::Right, Place::right(0.62242, 0.23371)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5109, 0.23371)),
    (LightZone::Left, Place::left(0.4673, 0.53893)),
    (LightZone::Right, Place::right(0.73514, 0.45795)),
    (LightZone::Logo, Place::right(0.5109, 0.80989)),
]);

pub const CUT_GLOW: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cut-glow.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.49828, 0.15099)),
    (MouseButton::Middle, Place::right(0.49828, 0.20256)),
    (MouseButton::WheelDown, Place::right(0.49828, 0.25412)),
    (MouseButton::Dpi, Place::right(0.49828, 0.37449)),
    (MouseButton::Forward, Place::left(0.28223, 0.39168)),
    (MouseButton::Back, Place::left(0.27713, 0.52235)),
    (MouseButton::Left, Place::left(0.37203, 0.20256)),
    (MouseButton::Right, Place::right(0.62625, 0.20256)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.49828, 0.20256)),
    (LightZone::Bottom, Place::right(0.49833, 0.95768)),
    (LightZone::Left, Place::left(0.26937, 0.71085)),
    (LightZone::Right, Place::right(0.73061, 0.71085)),
    (LightZone::Logo, Place::right(0.49828, 0.84902)),
]);

pub const CUT_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cut-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.13931)),
    (MouseButton::Middle, Place::right(0.5, 0.19087)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24243)),
    (MouseButton::Forward, Place::left(0.27776, 0.41613)),
    (MouseButton::Back, Place::left(0.27069, 0.55272)),
    (MouseButton::Left, Place::left(0.37039, 0.19087)),
    (MouseButton::Right, Place::right(0.62961, 0.19087)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19087)),
    (LightZone::Logo, Place::right(0.5, 0.79955)),
]);

pub const CUT_GRIP_LEFT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cut-grip-left.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.13931)),
    (MouseButton::Middle, Place::right(0.5, 0.19087)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24243)),
    (MouseButton::Forward, Place::left(0.27776, 0.41613)),
    (MouseButton::Back, Place::left(0.27069, 0.55272)),
    (MouseButton::Left, Place::left(0.37039, 0.19087)),
    (MouseButton::Right, Place::right(0.62961, 0.19087)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19087)),
    (LightZone::Logo, Place::right(0.5, 0.79955)),
]);

pub const CUT_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cut-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.50122, 0.16607)),
    (MouseButton::Middle, Place::right(0.50122, 0.21763)),
    (MouseButton::WheelDown, Place::right(0.50122, 0.26919)),
    (MouseButton::Dpi, Place::right(0.50122, 0.36125)),
    (MouseButton::Forward, Place::left(0.27589, 0.39533)),
    (MouseButton::Back, Place::left(0.27872, 0.51826)),
    (MouseButton::Left, Place::left(0.37344, 0.21763)),
    (MouseButton::Right, Place::right(0.62778, 0.21763)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.50122, 0.21763)),
    (LightZone::Bottom, Place::right(0.50118, 0.95563)),
    (LightZone::Left, Place::left(0.26499, 0.68492)),
    (LightZone::Right, Place::right(0.73502, 0.68492)),
    (LightZone::Logo, Place::right(0.50122, 0.83592)),
]);

pub const DIAGONAL_GLOW: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diagonal-glow.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.53885, 0.23843)),
    (MouseButton::Middle, Place::right(0.53885, 0.28999)),
    (MouseButton::WheelDown, Place::right(0.53885, 0.34156)),
    (MouseButton::Dpi, Place::right(0.53885, 0.41138)),
    (MouseButton::Forward, Place::left(0.32167, 0.2123)),
    (MouseButton::Back, Place::left(0.31838, 0.33005)),
    (MouseButton::Sniper, Place::left(0.27178, 0.48422)),
    (MouseButton::TiltLeft, Place::right(0.50916, 0.28999)),
    (MouseButton::TiltRight, Place::right(0.56853, 0.28999)),
    (MouseButton::Left, Place::left(0.41769, 0.28999)),
    (MouseButton::Right, Place::right(0.66025, 0.28999)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.53885, 0.28999)),
    (LightZone::Bottom, Place::right(0.56051, 0.95899)),
    (LightZone::Left, Place::left(0.25215, 0.71063)),
    (LightZone::Right, Place::right(0.7584, 0.7099)),
    (LightZone::Logo, Place::right(0.51942, 0.8144)),
]);

pub const DIAGONAL_STRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diagonal-strip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.55464, 0.1848)),
    (MouseButton::Middle, Place::right(0.55464, 0.23232)),
    (MouseButton::WheelDown, Place::right(0.55464, 0.27984)),
    (MouseButton::Forward, Place::left(0.29528, 0.43823)),
    (MouseButton::Back, Place::left(0.29211, 0.59662)),
    (MouseButton::TiltLeft, Place::left(0.47505, 0.23311)),
    (MouseButton::TiltRight, Place::right(0.63028, 0.23311)),
    (MouseButton::Left, Place::left(0.43308, 0.20856)),
    (MouseButton::Right, Place::right(0.6865, 0.20856)),
    (MouseButton::Mute, Place::left(0.34438, 0.18876)),
    // Leży pod spodem, więc linia prowadzi do dolnej krawędzi.
    (MouseButton::Dpi, Place::left(0.5, 0.955)),
    (MouseButton::Sniper, Place::left(0.30637, 0.33924)),
    (MouseButton::Light, Place::right(0.55345, 0.47386)),
])
.zones(&[
    // Rolka i logo świecą razem.
    (LightZone::Middle, Place::right(0.55464, 0.23232)),
    (LightZone::Left, Place::left(0.27469, 0.72333)),
    (LightZone::Right, Place::right(0.7752, 0.6085)),
]);

pub const DIAGONAL_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diagonal-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.53885, 0.23843)),
    (MouseButton::Middle, Place::right(0.53885, 0.28999)),
    (MouseButton::WheelDown, Place::right(0.53885, 0.34156)),
    (MouseButton::Dpi, Place::right(0.53885, 0.41138)),
    (MouseButton::Forward, Place::left(0.32167, 0.2123)),
    (MouseButton::Back, Place::left(0.31838, 0.33005)),
    (MouseButton::Sniper, Place::left(0.27178, 0.48422)),
    (MouseButton::TiltLeft, Place::right(0.50916, 0.28999)),
    (MouseButton::TiltRight, Place::right(0.56853, 0.28999)),
    (MouseButton::Left, Place::left(0.41769, 0.28999)),
    (MouseButton::Right, Place::right(0.66025, 0.28999)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.53885, 0.28999)),
    (LightZone::Logo, Place::right(0.51942, 0.8144)),
]);

pub const DIAMOND_BACK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diamond-back.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.1875)),
    (MouseButton::Right, Place::right(0.6, 0.1875)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15156)),
    (MouseButton::Middle, Place::right(0.5, 0.20312)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25469)),
    (MouseButton::Dpi, Place::right(0.5, 0.35469)),
    (MouseButton::Forward, Place::left(0.26562, 0.41406)),
    (MouseButton::Back, Place::left(0.26719, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20312)),
    (LightZone::Logo, Place::right(0.49922, 0.8125)),
]);

// Three independently addressable sections along the perforated body.
pub const DIAMOND_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diamond-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38281, 0.175)),
    (MouseButton::Right, Place::right(0.58594, 0.175)),
    (MouseButton::WheelUp, Place::left(0.48594, 0.13906)),
    (MouseButton::Middle, Place::left(0.48594, 0.19062)),
    (MouseButton::WheelDown, Place::left(0.48594, 0.24219)),
    (MouseButton::Dpi, Place::left(0.48594, 0.34219)),
    (MouseButton::Forward, Place::left(0.28281, 0.41406)),
    (MouseButton::Back, Place::left(0.28437, 0.51562)),
])
.zones(BODY_SECTIONS);

pub const DIAMOND_KEYPAD: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diamond-keypad.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38281, 0.175)),
    (MouseButton::Right, Place::right(0.58594, 0.175)),
    (MouseButton::WheelUp, Place::left(0.48594, 0.13906)),
    (MouseButton::Middle, Place::left(0.48594, 0.19062)),
    (MouseButton::WheelDown, Place::left(0.48594, 0.24219)),
    (MouseButton::Dpi, Place::left(0.48594, 0.34219)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::left(0.34375, 0.38281),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::left(0.34375, 0.45469),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::left(0.34375, 0.52656),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::left(0.34375, 0.59844),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::left(0.30469, 0.375),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::left(0.30469, 0.44688),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::left(0.30469, 0.51875),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::left(0.30469, 0.59062),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::left(0.26562, 0.36719),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::left(0.26562, 0.43906),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::left(0.26562, 0.51094),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::left(0.26562, 0.58281),
    ),
])
.zones(BODY_SECTIONS);

pub const DIAMOND_SHELL: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diamond-shell.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.175)),
    (MouseButton::Right, Place::right(0.6, 0.175)),
    (MouseButton::WheelUp, Place::right(0.5, 0.13906)),
    (MouseButton::Middle, Place::right(0.5, 0.19062)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24219)),
    (MouseButton::Dpi, Place::right(0.5, 0.34219)),
    (MouseButton::Forward, Place::left(0.28437, 0.41406)),
    (MouseButton::Back, Place::left(0.28594, 0.51562)),
])
.zones(BODY_SECTIONS);

pub const FLARED_FRONT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-front.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.16979)),
    (MouseButton::Middle, Place::right(0.5, 0.22135)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27291)),
    (MouseButton::Forward, Place::left(0.25012, 0.23859)),
    (MouseButton::Back, Place::right(0.74988, 0.23859)),
    (MouseButton::Left, Place::left(0.36266, 0.22135)),
    (MouseButton::Right, Place::right(0.63734, 0.22135)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.22135)),
    (LightZone::Bottom, Place::right(0.5, 0.95816)),
]);

pub const FLARED_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.48861, 0.14542)),
    (MouseButton::Middle, Place::left(0.48861, 0.19698)),
    (MouseButton::WheelDown, Place::left(0.48861, 0.24855)),
    (MouseButton::Forward, Place::left(0.27987, 0.36786)),
    (MouseButton::Back, Place::left(0.2725, 0.48861)),
    (MouseButton::Left, Place::left(0.36442, 0.19698)),
    (MouseButton::Right, Place::right(0.62275, 0.19698)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48861, 0.19698)),
    (LightZone::Logo, Place::left(0.48861, 0.73011)),
]);

pub const FLARED_LONG: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-long.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.50875, 0.15226)),
    (MouseButton::Middle, Place::right(0.50875, 0.20382)),
    (MouseButton::WheelDown, Place::right(0.50875, 0.25539)),
    (MouseButton::Dpi, Place::right(0.50292, 0.39058)),
    (MouseButton::Forward, Place::left(0.26015, 0.35556)),
    (MouseButton::Back, Place::left(0.24829, 0.47666)),
    (MouseButton::Left, Place::left(0.36236, 0.20382)),
    (MouseButton::Right, Place::right(0.6431, 0.20382)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.50875, 0.20382)),
    (LightZone::Logo, Place::right(0.50875, 0.767)),
]);

pub const FLARED_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.48573, 0.15952)),
    (MouseButton::Middle, Place::left(0.48573, 0.21109)),
    (MouseButton::WheelDown, Place::left(0.48573, 0.26265)),
    (MouseButton::Dpi, Place::left(0.48573, 0.35614)),
    (MouseButton::TiltLeft, Place::left(0.45605, 0.21109)),
    (MouseButton::TiltRight, Place::right(0.51542, 0.21109)),
    (MouseButton::Forward, Place::left(0.27474, 0.38229)),
    (MouseButton::Back, Place::left(0.26135, 0.52735)),
    (MouseButton::Left, Place::left(0.36474, 0.21109)),
    (MouseButton::Right, Place::right(0.61257, 0.21109)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48573, 0.21109)),
    (LightZone::Left, Place::left(0.27839, 0.52027)),
    (LightZone::Right, Place::right(0.71248, 0.49053)),
    (LightZone::Logo, Place::left(0.48573, 0.74611)),
]);

pub const FLARED_RIDGE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-ridge.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.48573, 0.15952)),
    (MouseButton::Middle, Place::left(0.48573, 0.21109)),
    (MouseButton::WheelDown, Place::left(0.48573, 0.26265)),
    (MouseButton::Dpi, Place::left(0.48573, 0.35614)),
    (MouseButton::TiltLeft, Place::left(0.45605, 0.21109)),
    (MouseButton::TiltRight, Place::right(0.51542, 0.21109)),
    (MouseButton::Forward, Place::left(0.27474, 0.38229)),
    (MouseButton::Back, Place::left(0.26135, 0.52735)),
    (MouseButton::Left, Place::left(0.36474, 0.21109)),
    (MouseButton::Right, Place::right(0.61257, 0.21109)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48573, 0.21109)),
    (LightZone::Logo, Place::left(0.48573, 0.74611)),
]);

pub const FLARED_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.48861, 0.14542)),
    (MouseButton::Middle, Place::left(0.48861, 0.19698)),
    (MouseButton::WheelDown, Place::left(0.48861, 0.24855)),
    (MouseButton::Dpi, Place::left(0.48861, 0.3428)),
    (MouseButton::Forward, Place::left(0.27987, 0.36786)),
    (MouseButton::Back, Place::left(0.2725, 0.48861)),
    (MouseButton::Left, Place::left(0.36442, 0.19698)),
    (MouseButton::Right, Place::right(0.62275, 0.19698)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48861, 0.19698)),
    (LightZone::Logo, Place::left(0.48861, 0.73011)),
]);

pub const FLAT_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flat-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.13394)),
    (MouseButton::Middle, Place::right(0.5, 0.1855)),
    (MouseButton::WheelDown, Place::right(0.5, 0.23706)),
    (MouseButton::Forward, Place::left(0.25017, 0.36588)),
    (MouseButton::Back, Place::left(0.26752, 0.48613)),
    (MouseButton::Left, Place::left(0.35125, 0.1855)),
    (MouseButton::Right, Place::right(0.64875, 0.1855)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.1855)),
    (LightZone::Logo, Place::right(0.5, 0.722)),
]);

pub const FRONT_VEE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/front-vee.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.49874, 0.15686)),
    (MouseButton::Middle, Place::right(0.49874, 0.20842)),
    (MouseButton::WheelDown, Place::right(0.49874, 0.25999)),
    (MouseButton::Dpi, Place::right(0.49874, 0.37935)),
    (MouseButton::Forward, Place::left(0.28618, 0.40197)),
    (MouseButton::Back, Place::left(0.27855, 0.53268)),
    (MouseButton::Left, Place::left(0.37838, 0.20842)),
    (MouseButton::Right, Place::right(0.62036, 0.20842)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.49874, 0.20842)),
    (LightZone::Logo, Place::right(0.49874, 0.78152)),
]);

pub const HONEYCOMB: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/honeycomb.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.18281)),
    (MouseButton::Right, Place::right(0.6, 0.18281)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14688)),
    (MouseButton::Middle, Place::right(0.5, 0.19844)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25)),
    (MouseButton::Dpi, Place::right(0.5, 0.35)),
    (MouseButton::Forward, Place::left(0.29375, 0.41406)),
    (MouseButton::Back, Place::left(0.29531, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19844)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const LEFT_RIDGE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/left-ridge.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39844, 0.2125)),
    (MouseButton::Right, Place::right(0.60156, 0.2125)),
    (MouseButton::WheelUp, Place::right(0.49844, 0.17656)),
    (MouseButton::Middle, Place::right(0.49844, 0.22812)),
    (MouseButton::WheelDown, Place::right(0.49844, 0.27969)),
    (MouseButton::Forward, Place::right(0.7, 0.41406)),
    (MouseButton::Back, Place::right(0.69844, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.49844, 0.22812)),
    (LightZone::Logo, Place::right(0.475, 0.82031)),
]);

pub const LONG_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/long-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.47489, 0.17358)),
    (MouseButton::Middle, Place::left(0.47489, 0.22514)),
    (MouseButton::WheelDown, Place::left(0.47489, 0.27671)),
    (MouseButton::Dpi, Place::left(0.47489, 0.42336)),
    (MouseButton::Forward, Place::left(0.25731, 0.37843)),
    (MouseButton::Back, Place::left(0.27478, 0.51982)),
    (MouseButton::Left, Place::left(0.35094, 0.22514)),
    (MouseButton::Right, Place::right(0.58686, 0.22514)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.47489, 0.22514)),
    (LightZone::Logo, Place::left(0.48745, 0.88321)),
]);

pub const LONG_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/long-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.15161)),
    (MouseButton::Middle, Place::right(0.5, 0.20317)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25473)),
    (MouseButton::Forward, Place::left(0.2725, 0.41026)),
    (MouseButton::Back, Place::left(0.27274, 0.54832)),
    (MouseButton::Left, Place::left(0.38013, 0.20317)),
    (MouseButton::Right, Place::right(0.61987, 0.20317)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20317)),
    (LightZone::Left, Place::left(0.29015, 0.59526)),
    (LightZone::Right, Place::right(0.70985, 0.59526)),
    (LightZone::Logo, Place::right(0.5, 0.78302)),
]);

pub const LOW_GLOW: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/low-glow.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49568, 0.12426)),
    (MouseButton::Middle, Place::left(0.49568, 0.17582)),
    (MouseButton::WheelDown, Place::left(0.49568, 0.22738)),
    (MouseButton::Dpi, Place::right(0.5, 0.34439)),
    (MouseButton::Forward, Place::left(0.28528, 0.30549)),
    (MouseButton::Back, Place::left(0.2734, 0.43516)),
    (MouseButton::Left, Place::left(0.38104, 0.17582)),
    (MouseButton::Right, Place::right(0.61464, 0.17582)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49568, 0.17582)),
    (LightZone::Bottom, Place::right(0.5, 0.95873)),
    (LightZone::Left, Place::left(0.25574, 0.78418)),
    (LightZone::Right, Place::right(0.74426, 0.78418)),
    (LightZone::Logo, Place::right(0.5, 0.85876)),
]);

pub const LOW_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/low-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49568, 0.12426)),
    (MouseButton::Middle, Place::left(0.49568, 0.17582)),
    (MouseButton::WheelDown, Place::left(0.49568, 0.22738)),
    (MouseButton::Dpi, Place::right(0.5, 0.34439)),
    (MouseButton::Forward, Place::left(0.28528, 0.30549)),
    (MouseButton::Back, Place::left(0.2734, 0.43516)),
    (MouseButton::Left, Place::left(0.38104, 0.17582)),
    (MouseButton::Right, Place::right(0.61464, 0.17582)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49568, 0.17582)),
    (LightZone::Logo, Place::right(0.5, 0.85876)),
]);

pub const NARROW_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/narrow-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.19062)),
    (MouseButton::Right, Place::right(0.6, 0.19062)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15625)),
    (MouseButton::Middle, Place::right(0.5, 0.20625)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25625)),
    (MouseButton::Forward, Place::left(0.30781, 0.37969)),
    (MouseButton::Back, Place::left(0.30781, 0.49531)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20625)),
    (LightZone::Logo, Place::right(0.49922, 0.82031)),
]);

pub const NOTCH_VEE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/notch-vee.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.12071)),
    (MouseButton::Middle, Place::right(0.5, 0.17227)),
    (MouseButton::WheelDown, Place::right(0.5, 0.22383)),
    (MouseButton::Dpi, Place::right(0.5, 0.36217)),
    (MouseButton::Forward, Place::left(0.24396, 0.4173)),
    (MouseButton::Back, Place::left(0.24481, 0.57045)),
    (MouseButton::Left, Place::left(0.36932, 0.17227)),
    (MouseButton::Right, Place::right(0.63068, 0.17227)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.17227)),
    (LightZone::Logo, Place::right(0.5, 0.83386)),
]);

pub const OPEN_FRAME: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/open-frame.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.17969)),
    (MouseButton::Right, Place::right(0.6, 0.17969)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14375)),
    (MouseButton::Middle, Place::right(0.5, 0.19531)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24688)),
    (MouseButton::Forward, Place::left(0.28906, 0.41406)),
    (MouseButton::Back, Place::left(0.29063, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19531)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const OVAL_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/oval-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.14319)),
    (MouseButton::Middle, Place::right(0.5, 0.19475)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24631)),
    (MouseButton::Dpi, Place::right(0.5, 0.34275)),
    (MouseButton::Forward, Place::left(0.24398, 0.36588)),
    (MouseButton::Back, Place::left(0.26364, 0.47919)),
    (MouseButton::Left, Place::left(0.35404, 0.19475)),
    (MouseButton::Right, Place::right(0.64596, 0.19475)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19475)),
    (LightZone::Logo, Place::right(0.5, 0.8145)),
]);

pub const OVAL_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/oval-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.4, 0.1875)),
    (MouseButton::Right, Place::right(0.6, 0.1875)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15781)),
    (MouseButton::Middle, Place::right(0.5, 0.20938)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26094)),
    (MouseButton::Dpi, Place::right(0.5, 0.33437)),
    (MouseButton::Forward, Place::left(0.28281, 0.37188)),
    (MouseButton::Back, Place::left(0.28437, 0.47187)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20938)),
    (LightZone::Logo, Place::right(0.5, 0.8125)),
    (LightZone::Left, Place::left(0.29844, 0.5)),
    (LightZone::Right, Place::right(0.70156, 0.5)),
    (LightZone::Bottom, Place::right(0.5, 0.94375)),
]);

pub const OVAL_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/oval-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.17888)),
    (MouseButton::Middle, Place::right(0.5, 0.23044)),
    (MouseButton::WheelDown, Place::right(0.5, 0.28201)),
    (MouseButton::Dpi, Place::right(0.5, 0.35529)),
    (MouseButton::Forward, Place::left(0.24738, 0.38083)),
    (MouseButton::Back, Place::left(0.24647, 0.53689)),
    (MouseButton::Left, Place::left(0.36982, 0.23044)),
    (MouseButton::Right, Place::right(0.63018, 0.23044)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.23044)),
    (LightZone::Logo, Place::right(0.5, 0.79225)),
]);

pub const PLATE_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/plate-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.15723)),
    (MouseButton::Middle, Place::right(0.5, 0.2088)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26036)),
    (MouseButton::Dpi, Place::right(0.5, 0.33266)),
    (MouseButton::Forward, Place::left(0.28217, 0.3959)),
    (MouseButton::Back, Place::left(0.27624, 0.52504)),
    (MouseButton::Left, Place::left(0.37866, 0.2088)),
    (MouseButton::Right, Place::right(0.62134, 0.2088)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.2088)),
    (LightZone::Bottom, Place::right(0.5, 0.94669)),
    (LightZone::Logo, Place::right(0.5, 0.80175)),
]);

pub const POLYGON_WING: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/polygon-wing.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.51665, 0.21184)),
    (MouseButton::Middle, Place::right(0.51665, 0.2634)),
    (MouseButton::WheelDown, Place::right(0.51665, 0.31496)),
    (MouseButton::Dpi, Place::right(0.5154, 0.38603)),
    (MouseButton::TiltLeft, Place::left(0.48696, 0.2634)),
    (MouseButton::TiltRight, Place::right(0.54633, 0.2634)),
    (MouseButton::Forward, Place::left(0.26221, 0.48692)),
    (MouseButton::Back, Place::left(0.27648, 0.65813)),
    (MouseButton::Left, Place::left(0.36961, 0.2634)),
    (MouseButton::Right, Place::right(0.63457, 0.2634)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.51665, 0.2634)),
    (LightZone::Logo, Place::right(0.51665, 0.89592)),
]);

pub const RAIL_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/rail-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.50238, 0.12861)),
    (MouseButton::Middle, Place::right(0.50238, 0.18017)),
    (MouseButton::WheelDown, Place::right(0.50238, 0.23174)),
    (MouseButton::Forward, Place::left(0.29924, 0.36565)),
    (MouseButton::Back, Place::left(0.28357, 0.50594)),
    (MouseButton::Left, Place::left(0.38853, 0.18017)),
    (MouseButton::Right, Place::right(0.61384, 0.18017)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.50238, 0.18017)),
    (LightZone::Left, Place::left(0.36408, 0.65779)),
    (LightZone::Right, Place::right(0.63592, 0.65779)),
    (LightZone::Logo, Place::right(0.50238, 0.87927)),
]);

pub const REAR_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/rear-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38438, 0.175)),
    (MouseButton::Right, Place::right(0.59375, 0.175)),
    (MouseButton::WheelUp, Place::left(0.4875, 0.15313)),
    (MouseButton::Middle, Place::left(0.4875, 0.20469)),
    (MouseButton::WheelDown, Place::left(0.4875, 0.25625)),
    (MouseButton::Dpi, Place::left(0.4875, 0.42344)),
    (MouseButton::Forward, Place::left(0.27031, 0.36094)),
    (MouseButton::Back, Place::left(0.26562, 0.49219)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.4875, 0.20469)),
    (LightZone::Logo, Place::left(0.49062, 0.83437)),
]);

pub const RECEIVER: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/receiver.svg")),
)
.catalogue();

pub const RETRO: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/retro.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.19531)),
    (MouseButton::Right, Place::right(0.6, 0.19531)),
    (MouseButton::WheelUp, Place::right(0.5, 0.16094)),
    (MouseButton::Middle, Place::right(0.5, 0.21094)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26094)),
    (MouseButton::Forward, Place::left(0.27187, 0.37969)),
    (MouseButton::Back, Place::left(0.27187, 0.48438)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21094)),
    (LightZone::Logo, Place::right(0.5, 0.73281)),
]);

pub const RIGHT_ARCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-arch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.48584, 0.14325)),
    (MouseButton::Middle, Place::left(0.48584, 0.19481)),
    (MouseButton::WheelDown, Place::left(0.48584, 0.24638)),
    (MouseButton::Dpi, Place::left(0.48584, 0.33954)),
    (MouseButton::Forward, Place::left(0.27181, 0.36471)),
    (MouseButton::Back, Place::left(0.26011, 0.52674)),
    (MouseButton::Left, Place::left(0.36622, 0.19481)),
    (MouseButton::Right, Place::right(0.60562, 0.19481)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48584, 0.19481)),
    (LightZone::Logo, Place::left(0.48584, 0.85553)),
]);

pub const RIGHT_BANK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-bank.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49349, 0.17485)),
    (MouseButton::Middle, Place::left(0.49349, 0.22641)),
    (MouseButton::WheelDown, Place::left(0.49349, 0.27797)),
    (MouseButton::Dpi, Place::left(0.49349, 0.4088)),
    (MouseButton::TiltLeft, Place::left(0.4638, 0.22641)),
    (MouseButton::TiltRight, Place::right(0.52317, 0.22641)),
    (MouseButton::Forward, Place::left(0.20972, 0.41532)),
    (MouseButton::Back, Place::left(0.25246, 0.57165)),
    (MouseButton::Left, Place::left(0.35, 0.22641)),
    (MouseButton::Right, Place::right(0.63216, 0.22641)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49349, 0.22641)),
    (LightZone::Logo, Place::left(0.49349, 0.87782)),
]);

pub const RIGHT_GLOW: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-glow.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.15599)),
    (MouseButton::Middle, Place::right(0.5, 0.20756)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25912)),
    (MouseButton::Dpi, Place::right(0.49828, 0.36681)),
    (MouseButton::Forward, Place::left(0.27757, 0.40595)),
    (MouseButton::Back, Place::left(0.26532, 0.55926)),
    (MouseButton::Left, Place::left(0.37039, 0.20756)),
    (MouseButton::Right, Place::right(0.62854, 0.20756)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20756)),
    (LightZone::Bottom, Place::left(0.49323, 0.95832)),
    (LightZone::Left, Place::left(0.26128, 0.71031)),
    (LightZone::Right, Place::right(0.7437, 0.66208)),
    (LightZone::Logo, Place::right(0.5, 0.83625)),
]);

pub const RIGHT_NOTCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-notch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.15477)),
    (MouseButton::Middle, Place::right(0.5, 0.20633)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25789)),
    (MouseButton::Forward, Place::left(0.28539, 0.38943)),
    (MouseButton::Back, Place::left(0.28201, 0.54161)),
    (MouseButton::Left, Place::left(0.37989, 0.20633)),
    (MouseButton::Right, Place::right(0.62647, 0.20633)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20633)),
    (LightZone::Logo, Place::right(0.5, 0.78654)),
]);

pub const RIGHT_PADDLES: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-paddles.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38438, 0.18438)),
    (MouseButton::Right, Place::right(0.5875, 0.18438)),
    (MouseButton::WheelUp, Place::left(0.4875, 0.14844)),
    (MouseButton::Middle, Place::left(0.4875, 0.2)),
    (MouseButton::WheelDown, Place::left(0.4875, 0.25156)),
    (MouseButton::Dpi, Place::left(0.4875, 0.35156)),
    (MouseButton::Forward, Place::left(0.28125, 0.41406)),
    (MouseButton::Back, Place::left(0.28281, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.4875, 0.2)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
    (LightZone::Left, Place::left(0.30938, 0.55312)),
    (LightZone::Right, Place::right(0.69063, 0.55312)),
]);

pub const RIGHT_PLATE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-plate.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.52919, 0.14267)),
    (MouseButton::Middle, Place::right(0.52919, 0.19423)),
    (MouseButton::WheelDown, Place::right(0.52919, 0.24579)),
    (MouseButton::Dpi, Place::right(0.52919, 0.3571)),
    (MouseButton::Forward, Place::left(0.30971, 0.30179)),
    (MouseButton::Back, Place::left(0.29372, 0.43547)),
    (MouseButton::TiltLeft, Place::right(0.49951, 0.19423)),
    (MouseButton::TiltRight, Place::right(0.55888, 0.19423)),
    (MouseButton::Left, Place::left(0.40897, 0.19423)),
    (MouseButton::Right, Place::right(0.6349, 0.19423)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52919, 0.19423)),
    (LightZone::Logo, Place::right(0.5146, 0.78426)),
]);

pub const RIGHT_RIDGE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-ridge.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39844, 0.2125)),
    (MouseButton::Right, Place::right(0.60156, 0.2125)),
    (MouseButton::WheelUp, Place::right(0.50156, 0.17656)),
    (MouseButton::Middle, Place::right(0.50156, 0.22812)),
    (MouseButton::WheelDown, Place::right(0.50156, 0.27969)),
    (MouseButton::Forward, Place::left(0.3, 0.41406)),
    (MouseButton::Back, Place::left(0.30156, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.50156, 0.22812)),
    (LightZone::Logo, Place::right(0.52344, 0.82031)),
]);

pub const RIGHT_SCREEN: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-screen.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.46967, 0.19318)),
    (MouseButton::Middle, Place::left(0.46967, 0.24474)),
    (MouseButton::WheelDown, Place::left(0.46967, 0.2963)),
    (MouseButton::Dpi, Place::left(0.46967, 0.40649)),
    (MouseButton::Forward, Place::left(0.25969, 0.38627)),
    (MouseButton::Back, Place::left(0.26353, 0.50505)),
    (MouseButton::Left, Place::left(0.34968, 0.24474)),
    (MouseButton::Right, Place::right(0.58372, 0.24474)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.46967, 0.24474)),
    (LightZone::Logo, Place::left(0.48484, 0.87152)),
]);

pub const RIGHT_SLEEK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-sleek.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.49799, 0.15083)),
    (MouseButton::Middle, Place::right(0.49799, 0.20239)),
    (MouseButton::WheelDown, Place::right(0.49799, 0.25395)),
    (MouseButton::Dpi, Place::right(0.49799, 0.315)),
    (MouseButton::TiltLeft, Place::left(0.4683, 0.20239)),
    (MouseButton::TiltRight, Place::right(0.52768, 0.20239)),
    (MouseButton::Forward, Place::left(0.27403, 0.35924)),
    (MouseButton::Back, Place::left(0.26158, 0.49598)),
    (MouseButton::Left, Place::left(0.36851, 0.20239)),
    (MouseButton::Right, Place::right(0.62887, 0.20239)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.49799, 0.20239)),
    (LightZone::Logo, Place::right(0.49799, 0.76543)),
]);

pub const RIGHT_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.49799, 0.16289)),
    (MouseButton::Middle, Place::right(0.49799, 0.21446)),
    (MouseButton::WheelDown, Place::right(0.49799, 0.26602)),
    (MouseButton::Forward, Place::left(0.27408, 0.37533)),
    (MouseButton::Back, Place::left(0.26346, 0.51609)),
    (MouseButton::Left, Place::left(0.36898, 0.21446)),
    (MouseButton::Right, Place::right(0.62727, 0.21446)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.49799, 0.21446)),
    (LightZone::Logo, Place::right(0.49799, 0.76543)),
]);

pub const RIGHT_TAPER: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-taper.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49407, 0.12587)),
    (MouseButton::Middle, Place::left(0.49407, 0.17744)),
    (MouseButton::WheelDown, Place::left(0.49407, 0.229)),
    (MouseButton::Forward, Place::left(0.26922, 0.37667)),
    (MouseButton::Back, Place::left(0.26026, 0.54032)),
    (MouseButton::Left, Place::left(0.36967, 0.17744)),
    (MouseButton::Right, Place::right(0.62618, 0.17744)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49407, 0.17744)),
    (LightZone::Logo, Place::left(0.49407, 0.77038)),
]);

pub const RIGHT_VEE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-vee.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.49327, 0.14739)),
    (MouseButton::Middle, Place::left(0.49327, 0.19895)),
    (MouseButton::WheelDown, Place::left(0.49327, 0.25052)),
    (MouseButton::Dpi, Place::left(0.49183, 0.30643)),
    (MouseButton::Forward, Place::left(0.28298, 0.40414)),
    (MouseButton::Back, Place::left(0.26213, 0.55214)),
    (MouseButton::Left, Place::left(0.36446, 0.19895)),
    (MouseButton::Right, Place::right(0.60777, 0.19895)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49327, 0.19895)),
    (LightZone::Logo, Place::left(0.49327, 0.81786)),
]);

pub const RIGHT_VENTS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-vents.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39062, 0.18594)),
    (MouseButton::Right, Place::right(0.59375, 0.18594)),
    (MouseButton::WheelUp, Place::right(0.49375, 0.15)),
    (MouseButton::Middle, Place::right(0.49375, 0.20156)),
    (MouseButton::WheelDown, Place::right(0.49375, 0.25312)),
    (MouseButton::Dpi, Place::right(0.49375, 0.35313)),
    (MouseButton::Forward, Place::left(0.2875, 0.41406)),
    (MouseButton::Back, Place::left(0.28906, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.49375, 0.20156)),
    (LightZone::Logo, Place::right(0.49844, 0.50469)),
    (LightZone::Left, Place::left(0.30938, 0.55312)),
    (LightZone::Right, Place::right(0.69063, 0.55312)),
]);

pub const ROUND_BACK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/round-back.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.16738)),
    (MouseButton::Middle, Place::right(0.5, 0.21894)),
    (MouseButton::WheelDown, Place::right(0.5, 0.2705)),
    (MouseButton::Forward, Place::left(0.28207, 0.36125)),
    (MouseButton::Back, Place::left(0.2882, 0.49466)),
    (MouseButton::Left, Place::left(0.37514, 0.21894)),
    (MouseButton::Right, Place::right(0.62486, 0.21894)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21894)),
    (LightZone::Logo, Place::right(0.5, 0.72058)),
]);

pub const ROUND_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/round-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.14319)),
    (MouseButton::Middle, Place::right(0.5, 0.19475)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24631)),
    (MouseButton::Dpi, Place::right(0.5, 0.34275)),
    (MouseButton::Left, Place::left(0.36274, 0.19475)),
    (MouseButton::Right, Place::right(0.63726, 0.19475)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19475)),
    (LightZone::Logo, Place::right(0.5, 0.7775)),
]);

pub const SIDE_BANK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-bank.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.51423, 0.17805)),
    (MouseButton::Middle, Place::right(0.51423, 0.22962)),
    (MouseButton::WheelDown, Place::right(0.51423, 0.28118)),
    (MouseButton::Dpi, Place::right(0.51423, 0.38615)),
    (MouseButton::TiltLeft, Place::left(0.48454, 0.22962)),
    (MouseButton::TiltRight, Place::right(0.54392, 0.22962)),
    (MouseButton::Forward, Place::left(0.25571, 0.44545)),
    (MouseButton::Back, Place::left(0.29128, 0.57115)),
    (MouseButton::Left, Place::left(0.37755, 0.22962)),
    (MouseButton::Right, Place::right(0.63267, 0.22962)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.51423, 0.22962)),
    (LightZone::Logo, Place::right(0.5375, 0.78906)),
]);

pub const SIDE_CIRCLE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-circle.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.47247, 0.18415)),
    (MouseButton::Middle, Place::left(0.47247, 0.23571)),
    (MouseButton::WheelDown, Place::left(0.47247, 0.28728)),
    (MouseButton::Dpi, Place::left(0.47247, 0.37612)),
    (MouseButton::TiltLeft, Place::left(0.44278, 0.23571)),
    (MouseButton::TiltRight, Place::right(0.50216, 0.23571)),
    (
        MouseButton::Side {
            panel: 6,
            number: 1,
        },
        Place::left(0.23661, 0.42827),
    ),
    (
        MouseButton::Side {
            panel: 6,
            number: 2,
        },
        Place::left(0.26786, 0.42827),
    ),
    (
        MouseButton::Side {
            panel: 6,
            number: 3,
        },
        Place::left(0.28036, 0.52202),
    ),
    (
        MouseButton::Side {
            panel: 6,
            number: 4,
        },
        Place::left(0.26786, 0.61577),
    ),
    (
        MouseButton::Side {
            panel: 6,
            number: 5,
        },
        Place::left(0.23661, 0.61577),
    ),
    (
        MouseButton::Side {
            panel: 6,
            number: 6,
        },
        Place::left(0.22411, 0.52202),
    ),
    (MouseButton::Left, Place::left(0.34123, 0.23571)),
    (MouseButton::Right, Place::right(0.60416, 0.23571)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.47247, 0.23571)),
    (LightZone::Logo, Place::left(0.48624, 0.76429)),
]);

pub const SIDE_KEYPAD: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-keypad.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.47279, 0.19412)),
    (MouseButton::Middle, Place::left(0.47279, 0.24568)),
    (MouseButton::WheelDown, Place::left(0.47279, 0.29725)),
    (MouseButton::Dpi, Place::left(0.47279, 0.40182)),
    (MouseButton::TiltLeft, Place::left(0.44311, 0.24568)),
    (MouseButton::TiltRight, Place::right(0.50248, 0.24568)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::left(0.2292, 0.41365),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::left(0.25286, 0.41365),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::left(0.27888, 0.41365),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::left(0.22323, 0.48935),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::left(0.24689, 0.48935),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::left(0.27291, 0.48935),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::left(0.21961, 0.56506),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::left(0.24327, 0.56506),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::left(0.26929, 0.56506),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::left(0.22237, 0.64076),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::left(0.24603, 0.64076),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::left(0.27205, 0.64076),
    ),
    (MouseButton::Left, Place::left(0.34134, 0.24568)),
    (MouseButton::Right, Place::right(0.60764, 0.24568)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.47279, 0.24568)),
    (LightZone::Logo, Place::left(0.4864, 0.76378)),
]);

pub const SIDE_KEYPAD_LEFT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-keypad-left.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.52753, 0.18415)),
    (MouseButton::Middle, Place::right(0.52753, 0.23571)),
    (MouseButton::WheelDown, Place::right(0.52753, 0.28728)),
    (MouseButton::Dpi, Place::right(0.52753, 0.37612)),
    (MouseButton::TiltLeft, Place::right(0.49784, 0.23571)),
    (MouseButton::TiltRight, Place::right(0.55722, 0.23571)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::right(0.77553, 0.4119),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::right(0.75076, 0.4119),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::right(0.72323, 0.4119),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::right(0.77786, 0.48899),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::right(0.75309, 0.48899),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::right(0.72556, 0.48899),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::right(0.77795, 0.56607),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::right(0.75317, 0.56607),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::right(0.72564, 0.56607),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::right(0.77642, 0.64315),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::right(0.75164, 0.64315),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::right(0.72412, 0.64315),
    ),
    (MouseButton::Left, Place::left(0.39584, 0.23571)),
    (MouseButton::Right, Place::right(0.65877, 0.23571)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52753, 0.23571)),
    (LightZone::Logo, Place::right(0.51376, 0.76429)),
]);

pub const SIDE_KEYPAD_SLIM: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-keypad-slim.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::left(0.47247, 0.18415)),
    (MouseButton::Middle, Place::left(0.47247, 0.23571)),
    (MouseButton::WheelDown, Place::left(0.47247, 0.28728)),
    (MouseButton::Dpi, Place::left(0.47247, 0.37612)),
    (MouseButton::TiltLeft, Place::left(0.44278, 0.23571)),
    (MouseButton::TiltRight, Place::right(0.50216, 0.23571)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::left(0.22447, 0.4119),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::left(0.24924, 0.4119),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::left(0.27677, 0.4119),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::left(0.22214, 0.48899),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::left(0.24691, 0.48899),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::left(0.27444, 0.48899),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::left(0.22205, 0.56607),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::left(0.24683, 0.56607),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::left(0.27436, 0.56607),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::left(0.22358, 0.64315),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::left(0.24836, 0.64315),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::left(0.27588, 0.64315),
    ),
    (MouseButton::Left, Place::left(0.34123, 0.23571)),
    (MouseButton::Right, Place::right(0.60416, 0.23571)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.47247, 0.23571)),
    (LightZone::Logo, Place::left(0.48624, 0.76429)),
]);

pub const SLIM_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/slim-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.16709)),
    (MouseButton::Middle, Place::right(0.5, 0.21866)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27022)),
    (MouseButton::Forward, Place::left(0.289, 0.39158)),
    (MouseButton::Back, Place::left(0.28466, 0.53705)),
    (MouseButton::Left, Place::left(0.38026, 0.21866)),
    (MouseButton::Right, Place::right(0.61974, 0.21866)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21866)),
    (LightZone::Logo, Place::right(0.5, 0.76762)),
]);

pub const SLIM_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/slim-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.16709)),
    (MouseButton::Middle, Place::right(0.5, 0.21866)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27022)),
    (MouseButton::Dpi, Place::right(0.5, 0.35041)),
    (MouseButton::Forward, Place::left(0.289, 0.39158)),
    (MouseButton::Back, Place::left(0.28466, 0.53705)),
    (MouseButton::Left, Place::left(0.38026, 0.21866)),
    (MouseButton::Right, Place::right(0.61974, 0.21866)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21866)),
    (LightZone::Logo, Place::right(0.5, 0.76762)),
]);

pub const SMALL_OVAL: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/small-oval.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5026, 0.13664)),
    (MouseButton::Middle, Place::right(0.5026, 0.1882)),
    (MouseButton::WheelDown, Place::right(0.5026, 0.23976)),
    (MouseButton::Dpi, Place::right(0.5026, 0.35969)),
    (MouseButton::Forward, Place::left(0.2347, 0.37788)),
    (MouseButton::Back, Place::left(0.24238, 0.51169)),
    (MouseButton::Left, Place::left(0.36575, 0.1882)),
    (MouseButton::Right, Place::right(0.63685, 0.1882)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5026, 0.1882)),
    (LightZone::Logo, Place::right(0.5026, 0.73904)),
]);

pub const SPLIT_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/split-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.3875, 0.22031)),
    (MouseButton::Right, Place::right(0.59688, 0.22031)),
    (MouseButton::WheelUp, Place::left(0.49062, 0.19844)),
    (MouseButton::Middle, Place::left(0.49062, 0.25)),
    (MouseButton::WheelDown, Place::left(0.49062, 0.30156)),
    (MouseButton::Dpi, Place::left(0.49062, 0.425)),
    (MouseButton::Forward, Place::left(0.27187, 0.36875)),
    (MouseButton::Back, Place::left(0.26719, 0.48906)),
    (MouseButton::Extra(6), Place::left(0.26875, 0.27187)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49062, 0.25)),
    (LightZone::Logo, Place::left(0.49062, 0.86406)),
    (LightZone::Extra(2), Place::left(0.40156, 0.47031)),
    (LightZone::Extra(3), Place::right(0.58125, 0.47031)),
    (LightZone::Extra(4), Place::left(0.38438, 0.57188)),
    (LightZone::Extra(5), Place::right(0.59688, 0.57188)),
    (LightZone::Extra(6), Place::left(0.32188, 0.65)),
    (LightZone::Extra(7), Place::right(0.66719, 0.65)),
]);

pub const SPLIT_WINGS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/split-wings.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.53348, 0.12406)),
    (MouseButton::Middle, Place::right(0.53348, 0.17562)),
    (MouseButton::WheelDown, Place::right(0.53348, 0.22718)),
    (MouseButton::Dpi, Place::right(0.53348, 0.38908)),
    (MouseButton::Forward, Place::left(0.28654, 0.35979)),
    (MouseButton::Back, Place::left(0.28235, 0.4435)),
    (MouseButton::TiltLeft, Place::right(0.5038, 0.17562)),
    (MouseButton::TiltRight, Place::right(0.56317, 0.17562)),
    (MouseButton::Left, Place::left(0.40744, 0.17562)),
    (MouseButton::Right, Place::right(0.65485, 0.17562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.53348, 0.17562)),
    (LightZone::Logo, Place::right(0.51674, 0.76997)),
]);

pub const TALL_WINGS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/tall-wings.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.17351)),
    (MouseButton::Middle, Place::right(0.5, 0.22507)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27663)),
    (MouseButton::Dpi, Place::right(0.5, 0.36382)),
    (MouseButton::Forward, Place::left(0.21736, 0.47687)),
    (MouseButton::Back, Place::left(0.21993, 0.60021)),
    (MouseButton::Left, Place::left(0.36793, 0.22507)),
    (MouseButton::Right, Place::right(0.63207, 0.22507)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.22507)),
    (LightZone::Right, Place::right(0.74714, 0.58137)),
    (LightZone::Left, Place::left(0.25286, 0.58137)),
    (LightZone::Logo, Place::right(0.5, 0.82632)),
]);

pub const THUMB_REST: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/thumb-rest.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.53162, 0.16514)),
    (MouseButton::Middle, Place::right(0.53162, 0.2167)),
    (MouseButton::WheelDown, Place::right(0.53162, 0.26826)),
    (MouseButton::Dpi, Place::right(0.53162, 0.39063)),
    (MouseButton::TiltLeft, Place::right(0.50194, 0.2167)),
    (MouseButton::TiltRight, Place::right(0.56131, 0.2167)),
    (MouseButton::Forward, Place::left(0.29707, 0.35374)),
    (MouseButton::Back, Place::left(0.26809, 0.54348)),
    (MouseButton::Left, Place::left(0.40748, 0.2167)),
    (MouseButton::Right, Place::right(0.64194, 0.2167)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.53162, 0.2167)),
    (LightZone::Logo, Place::right(0.51581, 0.74904)),
]);

pub const THUMB_WHEEL: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/thumb-wheel.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.43125, 0.19062)),
    (MouseButton::Right, Place::right(0.63438, 0.19062)),
    (MouseButton::WheelUp, Place::right(0.53438, 0.15625)),
    (MouseButton::Middle, Place::right(0.53438, 0.20625)),
    (MouseButton::WheelDown, Place::right(0.53438, 0.25625)),
    (MouseButton::Dpi, Place::right(0.53438, 0.35625)),
    (MouseButton::TiltLeft, Place::right(0.50781, 0.20625)),
    (MouseButton::TiltRight, Place::right(0.56094, 0.20625)),
    (MouseButton::Forward, Place::left(0.30781, 0.46563)),
    (MouseButton::Back, Place::left(0.3125, 0.56094)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.53438, 0.20625)),
    (LightZone::Logo, Place::right(0.54219, 0.79688)),
]);

pub const TRIANGLE_VENTS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/triangle-vents.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.175)),
    (MouseButton::Right, Place::right(0.6, 0.175)),
    (MouseButton::WheelUp, Place::right(0.5, 0.13906)),
    (MouseButton::Middle, Place::right(0.5, 0.19062)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24219)),
    (MouseButton::Dpi, Place::right(0.5, 0.34219)),
    (MouseButton::Forward, Place::left(0.28906, 0.41406)),
    (MouseButton::Back, Place::left(0.29063, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19062)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const TWIN_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/twin-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.16562)),
    (MouseButton::Right, Place::right(0.60625, 0.16562)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14375)),
    (MouseButton::Middle, Place::right(0.5, 0.19531)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24688)),
    (MouseButton::Dpi, Place::right(0.5, 0.37812)),
    (MouseButton::Forward, Place::left(0.27656, 0.36562)),
    (MouseButton::Extra(7), Place::right(0.72344, 0.36562)),
    (MouseButton::Back, Place::left(0.27187, 0.4875)),
    (MouseButton::Extra(6), Place::right(0.72813, 0.4875)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19531)),
    (LightZone::Logo, Place::right(0.5, 0.87813)),
]);

pub const VERTICAL: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/vertical.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.53281, 0.30938)),
    (MouseButton::Right, Place::right(0.72813, 0.32812)),
    (MouseButton::Middle, Place::right(0.64062, 0.25781)),
    (MouseButton::WheelUp, Place::right(0.63281, 0.21094)),
    (MouseButton::WheelDown, Place::right(0.64844, 0.30469)),
    (MouseButton::Forward, Place::left(0.27344, 0.31719)),
    (MouseButton::Back, Place::left(0.17656, 0.51719)),
    (MouseButton::Dpi, Place::left(0.38438, 0.47031)),
])
.zones(&[(LightZone::Bottom, Place::right(0.5, 0.939))]);

pub const VERTICAL_SCROLL: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/vertical-scroll.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.49375, 0.28594)),
    (MouseButton::Right, Place::right(0.67344, 0.34531)),
    (MouseButton::Middle, Place::right(0.58906, 0.23125)),
    (MouseButton::WheelUp, Place::right(0.575, 0.1875)),
    (MouseButton::WheelDown, Place::right(0.60313, 0.275)),
    (MouseButton::Forward, Place::left(0.24219, 0.38125)),
    (MouseButton::Back, Place::left(0.23438, 0.48281)),
]);

pub const WAVE_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wave-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.19844)),
    (MouseButton::Right, Place::right(0.6, 0.19844)),
    (MouseButton::WheelUp, Place::right(0.5, 0.17656)),
    (MouseButton::Middle, Place::right(0.5, 0.21406)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25156)),
    (MouseButton::Dpi, Place::right(0.5, 0.12344)),
    (MouseButton::Forward, Place::left(0.275, 0.37188)),
    (MouseButton::Back, Place::left(0.28125, 0.47813)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21406)),
    (LightZone::Logo, Place::right(0.5, 0.66406)),
]);

pub const WIDE_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wide-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.52357, 0.15974)),
    (MouseButton::Middle, Place::right(0.52357, 0.21131)),
    (MouseButton::WheelDown, Place::right(0.52357, 0.26287)),
    (MouseButton::Dpi, Place::right(0.52357, 0.34682)),
    (MouseButton::TiltLeft, Place::left(0.49388, 0.21131)),
    (MouseButton::TiltRight, Place::right(0.55325, 0.21131)),
    (MouseButton::Forward, Place::left(0.27906, 0.41162)),
    (MouseButton::Back, Place::left(0.30557, 0.54713)),
    (MouseButton::Sniper, Place::left(0.23782, 0.53535)),
    (MouseButton::Left, Place::left(0.40068, 0.21131)),
    (MouseButton::Right, Place::right(0.65863, 0.21131)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52357, 0.21131)),
    (LightZone::Top, Place::right(0.52357, 0.095)),
    (LightZone::Logo, Place::right(0.51178, 0.87707)),
]);

pub const WIDE_REAR: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wide-rear.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.15791)),
    (MouseButton::Middle, Place::right(0.5, 0.20947)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26103)),
    (MouseButton::Forward, Place::left(0.26606, 0.42574)),
    (MouseButton::Back, Place::left(0.27428, 0.5469)),
    (MouseButton::Left, Place::left(0.36707, 0.20947)),
    (MouseButton::Right, Place::right(0.63293, 0.20947)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20947)),
    (LightZone::Logo, Place::right(0.5, 0.75405)),
]);

pub const WIDE_VENTS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wide-vents.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.34844, 0.24219)),
    (MouseButton::Right, Place::right(0.55156, 0.24219)),
    (MouseButton::WheelUp, Place::left(0.45156, 0.20781)),
    (MouseButton::Middle, Place::left(0.45156, 0.25781)),
    (MouseButton::WheelDown, Place::left(0.45156, 0.30781)),
    (MouseButton::Forward, Place::left(0.19062, 0.4)),
    (MouseButton::Back, Place::left(0.20625, 0.53438)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.45156, 0.25781)),
    (LightZone::Logo, Place::left(0.45312, 0.78594)),
]);

pub const WING_KEYPAD: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wing-keypad.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.5, 0.14319)),
    (MouseButton::Middle, Place::right(0.5, 0.19475)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24631)),
    (MouseButton::Dpi, Place::right(0.5, 0.3705)),
    (MouseButton::TiltLeft, Place::left(0.47031, 0.19475)),
    (MouseButton::TiltRight, Place::right(0.52969, 0.19475)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::left(0.19792, 0.4075),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::left(0.23584, 0.4075),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::left(0.27562, 0.4075),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::left(0.19889, 0.47687),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::left(0.23681, 0.47687),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::left(0.27659, 0.47687),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::left(0.20099, 0.54625),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::left(0.23892, 0.54625),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::left(0.27869, 0.54625),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::left(0.20423, 0.61562),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::left(0.24216, 0.61562),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::left(0.28193, 0.61562),
    ),
    (MouseButton::Left, Place::left(0.36553, 0.19475)),
    (MouseButton::Right, Place::right(0.63447, 0.19475)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19475)),
    (LightZone::Left, Place::left(0.315, 0.8885)),
    (LightZone::Right, Place::right(0.685, 0.8885)),
    (LightZone::Logo, Place::right(0.5, 0.8145)),
]);

pub const WING_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wing-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.42656, 0.19687)),
    (MouseButton::Right, Place::right(0.62969, 0.19687)),
    (MouseButton::WheelUp, Place::right(0.52969, 0.1625)),
    (MouseButton::Middle, Place::right(0.52969, 0.2125)),
    (MouseButton::WheelDown, Place::right(0.52969, 0.2625)),
    (MouseButton::TiltLeft, Place::right(0.5, 0.2125)),
    (MouseButton::TiltRight, Place::right(0.55937, 0.2125)),
    (MouseButton::Forward, Place::left(0.34687, 0.40469)),
    (MouseButton::Back, Place::left(0.35625, 0.5125)),
    (MouseButton::Sniper, Place::left(0.29063, 0.44844)),
    (MouseButton::Dpi, Place::right(0.52969, 0.44844)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52969, 0.2125)),
    (LightZone::Logo, Place::right(0.53281, 0.8125)),
]);

pub const WING_VEE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wing-vee.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::WheelUp, Place::right(0.55274, 0.17797)),
    (MouseButton::Middle, Place::right(0.55274, 0.22953)),
    (MouseButton::WheelDown, Place::right(0.55274, 0.28109)),
    (MouseButton::Dpi, Place::right(0.55274, 0.37558)),
    (MouseButton::Forward, Place::left(0.33401, 0.31067)),
    (MouseButton::Back, Place::left(0.32284, 0.45402)),
    (MouseButton::Left, Place::left(0.43581, 0.22953)),
    (MouseButton::Right, Place::right(0.66957, 0.22953)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.55274, 0.22953)),
    (LightZone::Logo, Place::right(0.52637, 0.79481)),
]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perforated_three_section_cases_match_body_zones() {
        for art in [DIAMOND_SHELL, DIAMOND_GRIP, DIAMOND_KEYPAD] {
            let top = art.zone(LightZone::Top).unwrap();
            let middle = art.zone(LightZone::Middle).unwrap();
            let bottom = art.zone(LightZone::Bottom).unwrap();
            assert!(0. < top.y && top.y < middle.y && middle.y < bottom.y && bottom.y < 1.);
            assert!(art.zone(LightZone::Logo).is_none());
            assert!(art.zone(LightZone::Wheel).is_none());
        }
    }
}
