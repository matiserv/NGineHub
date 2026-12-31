//! Passive controller enclosures. Integrations choose the family. The live
//! test view and every control come from the connected driver.

use super::{Artwork, Picture, Place};
use crate::DeviceKind;
use ngine_core::device::LightZone;

/// Half with the stick above the buttons, rail on the right.
pub const HALF_LEFT: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (200., 560.),
    Picture::Svg(include_str!("../../art/pads/half-left.svg")),
)
.catalogue();

/// Half with the buttons above the stick, rail on the left.
pub const HALF_RIGHT: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (200., 560.),
    Picture::Svg(include_str!("../../art/pads/half-right.svg")),
)
.catalogue();

/// Offset sticks, two system buttons.
pub const OFFSET: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/gamepad.svg")),
)
.catalogue();

/// Offset sticks, four small round buttons and four player lights.
pub const OFFSET_FOUR: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/pads/offset-four.svg")),
)
.catalogue();

/// Offset sticks around a small display.
pub const OFFSET_PANEL: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/pads/offset-panel.svg")),
)
.catalogue();

/// Level sticks above two square touch surfaces.
pub const QUAD_TOUCH: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/pads/quad-touch.svg")),
)
.catalogue();

/// Two round touch surfaces, one stick.
pub const ROUND_TOUCH: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/pads/round-touch.svg")),
)
.catalogue();

/// Level sticks, a flat touch surface and a light bar on the front edge.
pub const TWIN_BAR: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/pads/twin-bar.svg")),
)
.catalogue()
.zones(&[(LightZone::Top, Place::right(0.5, 0.19))]);

/// Two-tone shell, level sticks and a wide touch surface lit along its sides.
pub const TWIN_TOUCH: Artwork = Artwork::new(
    DeviceKind::Gamepad,
    &[],
    (800., 550.),
    Picture::Svg(include_str!("../../art/pads/twin-touch.svg")),
)
.catalogue()
.zones(&[(LightZone::Top, Place::right(0.672, 0.3))]);
