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
    (MouseButton::Left, Place::left(0.39687, 0.19062)),
    (MouseButton::Right, Place::right(0.6, 0.19062)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15469)),
    (MouseButton::Middle, Place::right(0.5, 0.20625)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25781)),
    (MouseButton::Forward, Place::left(0.2875, 0.41406)),
    (MouseButton::Back, Place::left(0.28906, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20625)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const ANGLED_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/angled-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.41719, 0.19219)),
    (MouseButton::Right, Place::right(0.62031, 0.19219)),
    (MouseButton::WheelUp, Place::right(0.52031, 0.15781)),
    (MouseButton::Middle, Place::right(0.52031, 0.20781)),
    (MouseButton::WheelDown, Place::right(0.52031, 0.25781)),
    (MouseButton::Dpi, Place::right(0.52031, 0.32656)),
    (MouseButton::Forward, Place::left(0.29844, 0.36562)),
    (MouseButton::Back, Place::left(0.28594, 0.48125)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52031, 0.20781)),
    (LightZone::Logo, Place::right(0.49531, 0.84375)),
    (LightZone::Left, Place::left(0.36719, 0.54375)),
    (LightZone::Right, Place::right(0.66094, 0.54375)),
]);

pub const BALANCED_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.18281)),
    (MouseButton::Right, Place::right(0.6, 0.18281)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14688)),
    (MouseButton::Middle, Place::right(0.5, 0.19844)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25)),
    (MouseButton::Dpi, Place::right(0.5, 0.32031)),
    (MouseButton::Forward, Place::left(0.28906, 0.41406)),
    (MouseButton::Back, Place::left(0.29063, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19844)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
    (LightZone::Left, Place::left(0.30938, 0.55312)),
    (LightZone::Right, Place::right(0.69063, 0.55312)),
]);

pub const BALANCED_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/balanced-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.4, 0.17813)),
    (MouseButton::Right, Place::right(0.6, 0.17813)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14844)),
    (MouseButton::Middle, Place::right(0.5, 0.2)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25156)),
    (MouseButton::Dpi, Place::right(0.5, 0.325)),
    (MouseButton::Forward, Place::left(0.28906, 0.34063)),
    (MouseButton::Back, Place::left(0.29375, 0.44375)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.2)),
    (LightZone::Logo, Place::right(0.5, 0.8125)),
]);

pub const BODY_SECTIONS: &[(LightZone, Place)] = &[
    (LightZone::Top, Place::right(0.5, 0.1)),
    (LightZone::Middle, Place::left(0.5, 0.5)),
    (LightZone::Bottom, Place::right(0.5, 0.87)),
];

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
    (MouseButton::Left, Place::left(0.4, 0.17813)),
    (MouseButton::Right, Place::right(0.6, 0.17813)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14844)),
    (MouseButton::Middle, Place::right(0.5, 0.2)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25156)),
    (MouseButton::Dpi, Place::right(0.5, 0.33125)),
    (MouseButton::Forward, Place::left(0.28906, 0.34687)),
    (MouseButton::Back, Place::left(0.29375, 0.45)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.2)),
    (LightZone::Logo, Place::right(0.5, 0.8125)),
    (LightZone::Left, Place::left(0.35625, 0.44844)),
    (LightZone::Right, Place::right(0.64375, 0.44844)),
]);

pub const CLASSIC_SLIM: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/classic-slim.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.18594)),
    (MouseButton::Right, Place::right(0.6, 0.18594)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15)),
    (MouseButton::Middle, Place::right(0.5, 0.20156)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25312)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20156)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const COMPACT_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/compact-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.3875, 0.22969)),
    (MouseButton::Right, Place::right(0.59062, 0.22969)),
    (MouseButton::WheelUp, Place::left(0.49062, 0.19375)),
    (MouseButton::Middle, Place::left(0.49062, 0.24531)),
    (MouseButton::WheelDown, Place::left(0.49062, 0.29688)),
    (MouseButton::Dpi, Place::left(0.49062, 0.39687)),
    (MouseButton::Forward, Place::left(0.26719, 0.41406)),
    (MouseButton::Back, Place::left(0.26875, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49062, 0.24531)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const CROSS_BAR: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cross-bar.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.41563, 0.20625)),
    (MouseButton::Right, Place::right(0.61562, 0.20625)),
    (MouseButton::WheelUp, Place::right(0.51562, 0.17656)),
    (MouseButton::Middle, Place::right(0.51562, 0.22812)),
    (MouseButton::WheelDown, Place::right(0.51562, 0.27969)),
    (MouseButton::Dpi, Place::right(0.51562, 0.36562)),
    (MouseButton::Forward, Place::left(0.27813, 0.44688)),
    (MouseButton::Back, Place::left(0.26406, 0.53438)),
    (MouseButton::TiltLeft, Place::left(0.48438, 0.22812)),
    (MouseButton::TiltRight, Place::right(0.54688, 0.22812)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.51562, 0.22812)),
    (LightZone::Logo, Place::right(0.51875, 0.83437)),
    (LightZone::Left, Place::left(0.35625, 0.61406)),
    (LightZone::Right, Place::right(0.66875, 0.48594)),
]);

pub const CUT_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cut-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.17031)),
    (MouseButton::Right, Place::right(0.6, 0.17031)),
    (MouseButton::WheelUp, Place::right(0.5, 0.13437)),
    (MouseButton::Middle, Place::right(0.5, 0.18594)),
    (MouseButton::WheelDown, Place::right(0.5, 0.2375)),
    (MouseButton::Forward, Place::left(0.29688, 0.41406)),
    (MouseButton::Back, Place::left(0.29844, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.18594)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const CUT_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/cut-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.17813)),
    (MouseButton::Right, Place::right(0.6, 0.17813)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14219)),
    (MouseButton::Middle, Place::right(0.5, 0.19375)),
    (MouseButton::WheelDown, Place::right(0.5, 0.24531)),
    (MouseButton::Dpi, Place::right(0.5, 0.31562)),
    (MouseButton::Forward, Place::left(0.29375, 0.41406)),
    (MouseButton::Back, Place::left(0.29531, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19375)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const DIAGONAL_GLOW: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diagonal-glow.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.4375, 0.21875)),
    (MouseButton::Right, Place::right(0.6625, 0.2)),
    (MouseButton::WheelUp, Place::right(0.55781, 0.16406)),
    (MouseButton::Middle, Place::right(0.55781, 0.21563)),
    (MouseButton::WheelDown, Place::right(0.55781, 0.26719)),
    (MouseButton::Dpi, Place::right(0.55781, 0.3375)),
    (MouseButton::TiltLeft, Place::right(0.52812, 0.21563)),
    (MouseButton::TiltRight, Place::right(0.5875, 0.21563)),
    (MouseButton::Forward, Place::left(0.33906, 0.30625)),
    (MouseButton::Back, Place::left(0.32188, 0.40937)),
    (MouseButton::Sniper, Place::left(0.27813, 0.53125)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.55781, 0.21563)),
    (LightZone::Logo, Place::right(0.54063, 0.8)),
    (LightZone::Left, Place::left(0.26094, 0.70625)),
    (LightZone::Bottom, Place::right(0.51562, 0.94844)),
    (LightZone::Right, Place::right(0.73438, 0.78125)),
]);

pub const DIAGONAL_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/diagonal-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.4375, 0.21875)),
    (MouseButton::Right, Place::right(0.6625, 0.2)),
    (MouseButton::WheelUp, Place::right(0.55781, 0.16406)),
    (MouseButton::Middle, Place::right(0.55781, 0.21563)),
    (MouseButton::WheelDown, Place::right(0.55781, 0.26719)),
    (MouseButton::Dpi, Place::right(0.55781, 0.3375)),
    (MouseButton::TiltLeft, Place::right(0.52812, 0.21563)),
    (MouseButton::TiltRight, Place::right(0.5875, 0.21563)),
    (MouseButton::Forward, Place::left(0.33906, 0.30625)),
    (MouseButton::Back, Place::left(0.32188, 0.40937)),
    (MouseButton::Sniper, Place::left(0.27813, 0.53125)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.55781, 0.21563)),
    (LightZone::Logo, Place::right(0.54063, 0.8)),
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
    (MouseButton::Left, Place::left(0.38281, 0.25312)),
    (MouseButton::Right, Place::right(0.61719, 0.25312)),
    (MouseButton::WheelUp, Place::right(0.5, 0.20469)),
    (MouseButton::Middle, Place::right(0.5, 0.25625)),
    (MouseButton::WheelDown, Place::right(0.5, 0.30781)),
    (MouseButton::Forward, Place::right(0.75625, 0.35938)),
    (MouseButton::Back, Place::left(0.24375, 0.35938)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.25625)),
    (LightZone::Bottom, Place::right(0.5, 0.89531)),
]);

pub const FLARED_GRIP: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-grip.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38594, 0.2)),
    (MouseButton::Right, Place::right(0.58906, 0.2)),
    (MouseButton::WheelUp, Place::left(0.48906, 0.16406)),
    (MouseButton::Middle, Place::left(0.48906, 0.21563)),
    (MouseButton::WheelDown, Place::left(0.48906, 0.26719)),
    (MouseButton::Forward, Place::left(0.30469, 0.41406)),
    (MouseButton::Back, Place::left(0.30625, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48906, 0.21563)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
]);

pub const FLARED_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38906, 0.19375)),
    (MouseButton::Right, Place::right(0.58906, 0.19375)),
    (MouseButton::WheelUp, Place::left(0.48906, 0.16406)),
    (MouseButton::Middle, Place::left(0.48906, 0.21563)),
    (MouseButton::WheelDown, Place::left(0.48906, 0.26719)),
    (MouseButton::Dpi, Place::left(0.48906, 0.3375)),
    (MouseButton::Forward, Place::left(0.30312, 0.38125)),
    (MouseButton::Back, Place::left(0.30469, 0.4875)),
    (MouseButton::TiltLeft, Place::left(0.45937, 0.21563)),
    (MouseButton::TiltRight, Place::right(0.51875, 0.21563)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48906, 0.21563)),
    (LightZone::Logo, Place::right(0.5, 0.8125)),
    (LightZone::Left, Place::left(0.31406, 0.51562)),
    (LightZone::Right, Place::right(0.68594, 0.51562)),
]);

pub const FLARED_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/flared-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38594, 0.2)),
    (MouseButton::Right, Place::right(0.58906, 0.2)),
    (MouseButton::WheelUp, Place::left(0.48906, 0.16406)),
    (MouseButton::Middle, Place::left(0.48906, 0.21563)),
    (MouseButton::WheelDown, Place::left(0.48906, 0.26719)),
    (MouseButton::Dpi, Place::left(0.48906, 0.3375)),
    (MouseButton::Forward, Place::left(0.30469, 0.41406)),
    (MouseButton::Back, Place::left(0.30625, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48906, 0.21563)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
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
    (MouseButton::Left, Place::left(0.37812, 0.20469)),
    (MouseButton::Right, Place::right(0.5875, 0.20469)),
    (MouseButton::WheelUp, Place::left(0.48125, 0.18281)),
    (MouseButton::Middle, Place::left(0.48125, 0.23438)),
    (MouseButton::WheelDown, Place::left(0.48125, 0.28594)),
    (MouseButton::Dpi, Place::left(0.48125, 0.42344)),
    (MouseButton::Forward, Place::left(0.275, 0.39844)),
    (MouseButton::Back, Place::left(0.27031, 0.52187)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48125, 0.23438)),
    (LightZone::Logo, Place::left(0.49062, 0.87969)),
]);

pub const LONG_RAILS: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/long-rails.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.20625)),
    (MouseButton::Right, Place::right(0.6, 0.20625)),
    (MouseButton::WheelUp, Place::right(0.5, 0.17031)),
    (MouseButton::Middle, Place::right(0.5, 0.22187)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27344)),
    (MouseButton::Forward, Place::left(0.30938, 0.41406)),
    (MouseButton::Back, Place::left(0.31094, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.22187)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
    (LightZone::Left, Place::left(0.30938, 0.55312)),
    (LightZone::Right, Place::right(0.69063, 0.55312)),
]);

pub const LOW_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/low-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.18281)),
    (MouseButton::Right, Place::right(0.6, 0.18281)),
    (MouseButton::WheelUp, Place::right(0.5, 0.14688)),
    (MouseButton::Middle, Place::right(0.5, 0.19844)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25)),
    (MouseButton::Dpi, Place::right(0.5, 0.35)),
    (MouseButton::Forward, Place::left(0.28906, 0.41406)),
    (MouseButton::Back, Place::left(0.29063, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.19844)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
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
    (MouseButton::Left, Place::left(0.39687, 0.19687)),
    (MouseButton::Right, Place::right(0.6, 0.19687)),
    (MouseButton::WheelUp, Place::right(0.5, 0.16094)),
    (MouseButton::Middle, Place::right(0.5, 0.2125)),
    (MouseButton::WheelDown, Place::right(0.5, 0.26406)),
    (MouseButton::Dpi, Place::right(0.5, 0.36406)),
    (MouseButton::Forward, Place::left(0.28437, 0.41406)),
    (MouseButton::Back, Place::left(0.28594, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.2125)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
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

pub const POLYGON_WING: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/polygon-wing.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.42344, 0.17969)),
    (MouseButton::Right, Place::right(0.62656, 0.17969)),
    (MouseButton::WheelUp, Place::right(0.52656, 0.14531)),
    (MouseButton::Middle, Place::right(0.52656, 0.19531)),
    (MouseButton::WheelDown, Place::right(0.52656, 0.24531)),
    (MouseButton::Dpi, Place::right(0.52656, 0.32188)),
    (MouseButton::Forward, Place::left(0.33594, 0.38281)),
    (MouseButton::Back, Place::left(0.30156, 0.47344)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52656, 0.19531)),
    (LightZone::Logo, Place::right(0.53125, 0.80469)),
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

pub const RIGHT_BANK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-bank.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.38906, 0.18438)),
    (MouseButton::Right, Place::right(0.58906, 0.18438)),
    (MouseButton::WheelUp, Place::left(0.48906, 0.15469)),
    (MouseButton::Middle, Place::left(0.48906, 0.20625)),
    (MouseButton::WheelDown, Place::left(0.48906, 0.25781)),
    (MouseButton::Dpi, Place::left(0.48906, 0.35313)),
    (MouseButton::Forward, Place::left(0.27813, 0.39687)),
    (MouseButton::Back, Place::left(0.27813, 0.49375)),
    (MouseButton::TiltLeft, Place::left(0.45937, 0.20625)),
    (MouseButton::TiltRight, Place::right(0.51875, 0.20625)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48906, 0.20625)),
    (LightZone::Logo, Place::right(0.5, 0.8125)),
]);

pub const RIGHT_GLOW: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-glow.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.3875, 0.17188)),
    (MouseButton::Right, Place::right(0.5875, 0.17188)),
    (MouseButton::WheelUp, Place::left(0.4875, 0.14219)),
    (MouseButton::Middle, Place::left(0.4875, 0.19375)),
    (MouseButton::WheelDown, Place::left(0.4875, 0.24531)),
    (MouseButton::Dpi, Place::left(0.4875, 0.33125)),
    (MouseButton::Forward, Place::left(0.27813, 0.37812)),
    (MouseButton::Back, Place::left(0.28125, 0.48125)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.4875, 0.19375)),
    (LightZone::Logo, Place::right(0.5, 0.81875)),
    (LightZone::Left, Place::left(0.27813, 0.8)),
    (LightZone::Bottom, Place::right(0.49688, 0.95312)),
    (LightZone::Right, Place::right(0.73438, 0.79688)),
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
    (MouseButton::Left, Place::left(0.38906, 0.18125)),
    (MouseButton::Right, Place::right(0.58906, 0.18125)),
    (MouseButton::WheelUp, Place::left(0.48906, 0.15156)),
    (MouseButton::Middle, Place::left(0.48906, 0.20312)),
    (MouseButton::WheelDown, Place::left(0.48906, 0.25469)),
    (MouseButton::Dpi, Place::left(0.48906, 0.35313)),
    (MouseButton::Forward, Place::left(0.27187, 0.375)),
    (MouseButton::Back, Place::left(0.27187, 0.47187)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.48906, 0.20312)),
    (LightZone::Logo, Place::right(0.5, 0.8125)),
]);

pub const RIGHT_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.3875, 0.1875)),
    (MouseButton::Right, Place::right(0.59062, 0.1875)),
    (MouseButton::WheelUp, Place::left(0.49062, 0.15313)),
    (MouseButton::Middle, Place::left(0.49062, 0.20312)),
    (MouseButton::WheelDown, Place::left(0.49062, 0.25312)),
    (MouseButton::Forward, Place::left(0.29219, 0.39062)),
    (MouseButton::Back, Place::left(0.29219, 0.50938)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.49062, 0.20312)),
    (LightZone::Logo, Place::right(0.5125, 0.82031)),
]);

pub const RIGHT_TAPER: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-taper.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.18594)),
    (MouseButton::Right, Place::right(0.6, 0.18594)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15)),
    (MouseButton::Middle, Place::right(0.5, 0.20156)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25312)),
    (MouseButton::Forward, Place::left(0.30312, 0.41406)),
    (MouseButton::Back, Place::left(0.30469, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20156)),
    (LightZone::Logo, Place::right(0.52344, 0.82031)),
]);

pub const RIGHT_VEE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/right-vee.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.3875, 0.16562)),
    (MouseButton::Right, Place::right(0.5875, 0.16562)),
    (MouseButton::WheelUp, Place::left(0.4875, 0.13594)),
    (MouseButton::Middle, Place::left(0.4875, 0.1875)),
    (MouseButton::WheelDown, Place::left(0.4875, 0.23906)),
    (MouseButton::Dpi, Place::left(0.4875, 0.30938)),
    (MouseButton::Forward, Place::left(0.27813, 0.37812)),
    (MouseButton::Back, Place::left(0.28125, 0.48125)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.4875, 0.1875)),
    (LightZone::Logo, Place::right(0.5, 0.81875)),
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
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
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
    (MouseButton::Left, Place::left(0.39687, 0.19219)),
    (MouseButton::Right, Place::right(0.6, 0.19219)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15781)),
    (MouseButton::Middle, Place::right(0.5, 0.20781)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25781)),
    (MouseButton::Forward, Place::left(0.28437, 0.38281)),
    (MouseButton::Back, Place::left(0.28437, 0.49219)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20781)),
    (LightZone::Logo, Place::right(0.49922, 0.82031)),
]);

pub const ROUND_SWITCH: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/round-switch.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.20312)),
    (MouseButton::Right, Place::right(0.6, 0.20312)),
    (MouseButton::WheelUp, Place::right(0.5, 0.16719)),
    (MouseButton::Middle, Place::right(0.5, 0.21875)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27031)),
    (MouseButton::Dpi, Place::right(0.5, 0.37031)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.21875)),
    (LightZone::Logo, Place::right(0.49922, 0.82812)),
]);

pub const SHORT_FRAME: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/short-frame.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.32969)),
    (MouseButton::Right, Place::right(0.6, 0.32969)),
    (MouseButton::WheelUp, Place::right(0.5, 0.29375)),
    (MouseButton::Middle, Place::right(0.5, 0.34531)),
    (MouseButton::WheelDown, Place::right(0.5, 0.39687)),
    (MouseButton::Forward, Place::left(0.28437, 0.44219)),
    (MouseButton::Back, Place::left(0.28594, 0.54375)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.34531)),
    (LightZone::Logo, Place::right(0.5, 0.64844)),
]);

pub const SIDE_BANK: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-bank.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.425, 0.1875)),
    (MouseButton::Right, Place::right(0.63125, 0.19687)),
    (MouseButton::WheelUp, Place::right(0.52812, 0.16719)),
    (MouseButton::Middle, Place::right(0.52812, 0.21875)),
    (MouseButton::WheelDown, Place::right(0.52812, 0.27031)),
    (MouseButton::Dpi, Place::right(0.52812, 0.34375)),
    (MouseButton::TiltLeft, Place::right(0.49688, 0.21875)),
    (MouseButton::TiltRight, Place::right(0.55937, 0.21875)),
    (MouseButton::Forward, Place::left(0.3125, 0.44688)),
    (MouseButton::Back, Place::left(0.2875, 0.53125)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52812, 0.21875)),
    (LightZone::Logo, Place::right(0.54063, 0.8125)),
]);

pub const SIDE_CIRCLE: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-circle.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.375, 0.19687)),
    (MouseButton::Right, Place::right(0.57812, 0.19687)),
    (MouseButton::WheelUp, Place::left(0.47813, 0.1625)),
    (MouseButton::Middle, Place::left(0.47813, 0.2125)),
    (MouseButton::WheelDown, Place::left(0.47813, 0.2625)),
    (MouseButton::Dpi, Place::left(0.47813, 0.33281)),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.47813, 0.2125)),
    (LightZone::Logo, Place::right(0.51797, 0.82812)),
]);

pub const SIDE_KEYPAD: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-keypad.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.375, 0.19687)),
    (MouseButton::Right, Place::right(0.57812, 0.19687)),
    (MouseButton::WheelUp, Place::left(0.47813, 0.1625)),
    (MouseButton::Middle, Place::left(0.47813, 0.2125)),
    (MouseButton::WheelDown, Place::left(0.47813, 0.2625)),
    (MouseButton::Dpi, Place::left(0.47813, 0.33281)),
    (MouseButton::TiltLeft, Place::left(0.44844, 0.2125)),
    (MouseButton::TiltRight, Place::right(0.50781, 0.2125)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::left(0.32031, 0.37031),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::left(0.32031, 0.44062),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::left(0.32031, 0.51094),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::left(0.32031, 0.58125),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::left(0.28125, 0.36094),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::left(0.28125, 0.43125),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::left(0.28125, 0.50156),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::left(0.28125, 0.57188),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::left(0.24219, 0.35156),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::left(0.24219, 0.42188),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::left(0.24219, 0.49219),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::left(0.24219, 0.5625),
    ),
])
.zones(&[
    (LightZone::Wheel, Place::left(0.47813, 0.2125)),
    (LightZone::Logo, Place::right(0.51797, 0.82812)),
]);

pub const SIDE_KEYPAD_LEFT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/side-keypad-left.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.42188, 0.19687)),
    (MouseButton::Right, Place::right(0.625, 0.19687)),
    (MouseButton::WheelUp, Place::right(0.52187, 0.1625)),
    (MouseButton::Middle, Place::right(0.52187, 0.2125)),
    (MouseButton::WheelDown, Place::right(0.52187, 0.2625)),
    (MouseButton::Dpi, Place::right(0.52187, 0.33281)),
    (MouseButton::TiltLeft, Place::right(0.49219, 0.2125)),
    (MouseButton::TiltRight, Place::right(0.55156, 0.2125)),
    (
        MouseButton::Side {
            panel: 12,
            number: 1,
        },
        Place::right(0.67969, 0.37031),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 4,
        },
        Place::right(0.67969, 0.44062),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 7,
        },
        Place::right(0.67969, 0.51094),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 10,
        },
        Place::right(0.67969, 0.58125),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 2,
        },
        Place::right(0.71875, 0.36094),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 5,
        },
        Place::right(0.71875, 0.43125),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 8,
        },
        Place::right(0.71875, 0.50156),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 11,
        },
        Place::right(0.71875, 0.57188),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 3,
        },
        Place::right(0.75781, 0.35156),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 6,
        },
        Place::right(0.75781, 0.42188),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 9,
        },
        Place::right(0.75781, 0.49219),
    ),
    (
        MouseButton::Side {
            panel: 12,
            number: 12,
        },
        Place::right(0.75781, 0.5625),
    ),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52187, 0.2125)),
    (LightZone::Logo, Place::right(0.48047, 0.82812)),
]);

pub const SLIM_SPLIT: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/slim-split.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.18906)),
    (MouseButton::Right, Place::right(0.6, 0.18906)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15469)),
    (MouseButton::Middle, Place::right(0.5, 0.20469)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25469)),
    (MouseButton::Forward, Place::left(0.29844, 0.39687)),
    (MouseButton::Back, Place::left(0.29844, 0.50781)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20469)),
    (LightZone::Logo, Place::right(0.49922, 0.82031)),
]);

pub const SMALL_OVAL: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/small-oval.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.20938)),
    (MouseButton::Right, Place::right(0.6, 0.20938)),
    (MouseButton::WheelUp, Place::right(0.5, 0.17344)),
    (MouseButton::Middle, Place::right(0.5, 0.225)),
    (MouseButton::WheelDown, Place::right(0.5, 0.27656)),
    (MouseButton::Dpi, Place::right(0.5, 0.37656)),
    (MouseButton::Forward, Place::left(0.25938, 0.41406)),
    (MouseButton::Back, Place::left(0.26094, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.225)),
    (LightZone::Logo, Place::right(0.49922, 0.80469)),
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
    (MouseButton::Left, Place::left(0.4125, 0.19844)),
    (MouseButton::Right, Place::right(0.61562, 0.19844)),
    (MouseButton::WheelUp, Place::right(0.51562, 0.1625)),
    (MouseButton::Middle, Place::right(0.51562, 0.21406)),
    (MouseButton::WheelDown, Place::right(0.51562, 0.26562)),
    (MouseButton::TiltLeft, Place::left(0.48594, 0.21406)),
    (MouseButton::TiltRight, Place::right(0.54531, 0.21406)),
    (MouseButton::Dpi, Place::right(0.51562, 0.33594)),
    (MouseButton::Forward, Place::left(0.29531, 0.41406)),
    (MouseButton::Back, Place::left(0.29688, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.51562, 0.21406)),
    (LightZone::Logo, Place::right(0.50625, 0.81563)),
    (LightZone::Left, Place::left(0.30938, 0.55312)),
    (LightZone::Right, Place::right(0.69063, 0.55312)),
]);

pub const THUMB_REST: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/thumb-rest.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.425, 0.19844)),
    (MouseButton::Right, Place::right(0.62813, 0.19844)),
    (MouseButton::WheelUp, Place::right(0.52812, 0.1625)),
    (MouseButton::Middle, Place::right(0.52812, 0.21406)),
    (MouseButton::WheelDown, Place::right(0.52812, 0.26562)),
    (MouseButton::Dpi, Place::right(0.52812, 0.36562)),
    (MouseButton::Forward, Place::left(0.30156, 0.41406)),
    (MouseButton::Back, Place::left(0.30312, 0.51562)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.52812, 0.21406)),
    (LightZone::Logo, Place::right(0.53047, 0.82812)),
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
    (MouseButton::Left, Place::left(0.39687, 0.19062)),
    (MouseButton::Right, Place::right(0.6, 0.19062)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15625)),
    (MouseButton::Middle, Place::right(0.5, 0.20625)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25625)),
    (MouseButton::Dpi, Place::right(0.5, 0.33125)),
    (MouseButton::Forward, Place::left(0.26406, 0.35)),
    (MouseButton::Back, Place::left(0.25938, 0.46094)),
    (MouseButton::Sniper, Place::left(0.24531, 0.57031)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20625)),
    (LightZone::Logo, Place::right(0.50313, 0.875)),
]);

pub const WIDE_REAR: Artwork = Artwork::new(
    DeviceKind::Mouse,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/mice/wide-rear.svg")),
)
.catalogue()
.buttons(&[
    (MouseButton::Left, Place::left(0.39687, 0.1875)),
    (MouseButton::Right, Place::right(0.6, 0.1875)),
    (MouseButton::WheelUp, Place::right(0.5, 0.15313)),
    (MouseButton::Middle, Place::right(0.5, 0.20312)),
    (MouseButton::WheelDown, Place::right(0.5, 0.25312)),
    (MouseButton::Forward, Place::left(0.31094, 0.38906)),
    (MouseButton::Back, Place::left(0.31094, 0.50469)),
])
.zones(&[
    (LightZone::Wheel, Place::right(0.5, 0.20312)),
    (LightZone::Logo, Place::right(0.49922, 0.82031)),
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
