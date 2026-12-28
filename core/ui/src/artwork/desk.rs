//! Passive enclosures for desktop hardware. Integrations choose the family.
//! Anchors describe positions only. The driver determines available controls.
//! Perimeter anchors follow logical zone order. Where no physical origin is
//! specified they run clockwise from the top left.

use super::{Artwork, Picture, Place};
use crate::DeviceKind;
use ngine_core::device::LightZone;

pub const AIR_COOLER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (475., 533.),
    Picture::Svg(include_str!("../../art/desk/air-cooler.svg")),
)
.catalogue();

pub const ANGLE_TOWER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (504., 620.),
    Picture::Svg(include_str!("../../art/desk/angle-tower.svg")),
)
.catalogue();

pub const BOARD_COMPACT: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/desk/board-compact.svg")),
)
.catalogue();

pub const BOARD_COMPACT_PAIR: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/desk/board-compact-pair.svg")),
)
.catalogue();

pub const BOARD_COMPACT_REAR: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 640.),
    Picture::Svg(include_str!("../../art/desk/board-compact-rear.svg")),
)
.catalogue();

pub const BOARD_FULL: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 790.),
    Picture::Svg(include_str!("../../art/desk/board-full.svg")),
)
.catalogue();

pub const BOARD_FULL_REAR: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 790.),
    Picture::Svg(include_str!("../../art/desk/board-full-rear.svg")),
)
.catalogue();

pub const BOARD_LONG: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 790.),
    Picture::Svg(include_str!("../../art/desk/board-long.svg")),
)
.catalogue();

pub const BOARD_LONG_PAIR: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 790.),
    Picture::Svg(include_str!("../../art/desk/board-long-pair.svg")),
)
.catalogue();

pub const BOARD_SILVER: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 790.),
    Picture::Svg(include_str!("../../art/desk/board-silver.svg")),
)
.catalogue();

pub const BOARD_SMALL: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (455., 455.),
    Picture::Svg(include_str!("../../art/desk/board-small.svg")),
)
.catalogue();

pub const BOARD_SOCKET: Artwork = Artwork::new(
    DeviceKind::Motherboard,
    &[],
    (640., 790.),
    Picture::Svg(include_str!("../../art/desk/board-socket.svg")),
)
.catalogue();

pub const CHARGE_PUCK: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 354.),
    Picture::Svg(include_str!("../../art/desk/charge-puck.svg")),
)
.catalogue();

pub const COMPACT_PC: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (673., 372.),
    Picture::Svg(include_str!("../../art/desk/compact-pc.svg")),
)
.catalogue()
.zones(&[(LightZone::Extra(1), Place::inside(0.8900, 0.8333))]);

pub const COOLING_TRAY: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (630., 432.),
    Picture::Svg(include_str!("../../art/desk/cooling-tray.svg")),
)
.catalogue()
.zones(&[(LightZone::Extra(1), Place::inside(0.4968, 0.9375))]);

pub const CORD_HOLDER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 478.),
    Picture::Svg(include_str!("../../art/desk/cord-holder.svg")),
)
.catalogue();

pub const DUAL_FAN: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (480., 355.),
    Picture::Svg(include_str!("../../art/desk/dual-fan.svg")),
)
.catalogue();

pub const DUAL_HUB: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (405., 337.),
    Picture::Svg(include_str!("../../art/desk/dual-hub.svg")),
)
.catalogue();

pub const DUAL_SHELL: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (480., 355.),
    Picture::Svg(include_str!("../../art/desk/dual-shell.svg")),
)
.catalogue();

pub const EXTERNAL_CASE: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (692., 405.),
    Picture::Svg(include_str!("../../art/desk/external-case.svg")),
)
.catalogue();

pub const FAN_HUB: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (613., 337.),
    Picture::Svg(include_str!("../../art/desk/fan-hub.svg")),
)
.catalogue();

pub const GLASS_PC: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (504., 620.),
    Picture::Svg(include_str!("../../art/desk/glass-pc.svg")),
)
.catalogue();

pub const GLASS_TOWER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (504., 620.),
    Picture::Svg(include_str!("../../art/desk/glass-tower.svg")),
)
.catalogue();

pub const HAND_DOCK: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (824., 655.),
    Picture::Svg(include_str!("../../art/desk/hand-dock.svg")),
)
.catalogue()
.zones(&[(LightZone::Extra(1), Place::inside(0.2706, 0.7637))]);

pub const HYBRID_LONG: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (746., 618.),
    Picture::Svg(include_str!("../../art/desk/hybrid-long.svg")),
)
.catalogue();

pub const HYBRID_SHORT: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (746., 618.),
    Picture::Svg(include_str!("../../art/desk/hybrid-short.svg")),
)
.catalogue();

pub const LAMPS: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (561., 447.),
    Picture::Svg(include_str!("../../art/desk/lamps.svg")),
)
.catalogue();

pub const LIGHT_KIT: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (591., 380.),
    Picture::Svg(include_str!("../../art/desk/light-kit.svg")),
)
.catalogue();

pub const LIQUID_COOLER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (601., 539.),
    Picture::Svg(include_str!("../../art/desk/liquid-cooler.svg")),
)
.catalogue();

pub const LIQUID_COOLER_LONG: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (801., 539.),
    Picture::Svg(include_str!("../../art/desk/liquid-cooler-long.svg")),
)
.catalogue();

pub const MAGNETIC_DOCK: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 421.),
    Picture::Svg(include_str!("../../art/desk/magnetic-dock.svg")),
)
.catalogue();

pub const MINI_HUB: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (405., 337.),
    Picture::Svg(include_str!("../../art/desk/mini-hub.svg")),
)
.catalogue();

pub const MONITOR: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (736., 552.),
    Picture::Svg(include_str!("../../art/desk/monitor.svg")),
)
.catalogue();

pub const MONITOR_RING: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (736., 552.),
    Picture::Svg(include_str!("../../art/desk/monitor-ring.svg")),
)
.catalogue();

pub const MONITOR_SHELF: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (760., 240.),
    Picture::Svg(include_str!("../../art/desk/monitor-shelf.svg")),
)
.catalogue()
.zones(&[(LightZone::Extra(1), Place::inside(0.5000, 0.5083))]);

pub const MONITOR_WIDE: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (900., 552.),
    Picture::Svg(include_str!("../../art/desk/monitor-wide.svg")),
)
.catalogue();

pub const MUG: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 640.),
    Picture::Svg(include_str!("../../art/desk/mug.svg")),
)
.catalogue();

pub const NODE_BOARD: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (613., 337.),
    Picture::Svg(include_str!("../../art/desk/node-board.svg")),
)
.catalogue();

pub const NOTEBOOK_STAND: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (630., 432.),
    Picture::Svg(include_str!("../../art/desk/notebook-stand.svg")),
)
.catalogue();

pub const PAD_3XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 453.),
    Picture::Svg(include_str!("../../art/desk/pad-3xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5220, 0.1567)),
    (LightZone::Extra(2), Place::inside(0.5220, 0.9514)),
]);

pub const PAD_4XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 562.),
    Picture::Svg(include_str!("../../art/desk/pad-4xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5220, 0.1263)),
    (LightZone::Extra(2), Place::inside(0.5220, 0.9609)),
]);

pub const PAD_5XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 466.),
    Picture::Svg(include_str!("../../art/desk/pad-5xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5220, 0.1524)),
    (LightZone::Extra(2), Place::inside(0.5220, 0.9528)),
]);

pub const PAD_BAR: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 565.),
    Picture::Svg(include_str!("../../art/desk/pad-bar.svg")),
)
.catalogue();

pub const PAD_BAR_XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 412.),
    Picture::Svg(include_str!("../../art/desk/pad-bar-xl.svg")),
)
.catalogue();

pub const PAD_CHARGE: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 565.),
    Picture::Svg(include_str!("../../art/desk/pad-charge.svg")),
)
.catalogue();

pub const PAD_CLOTH: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 580.),
    Picture::Svg(include_str!("../../art/desk/pad-cloth.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5280, 0.1224)),
    (LightZone::Extra(2), Place::inside(0.5280, 0.9621)),
]);

pub const PAD_CORD: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 531.),
    Picture::Svg(include_str!("../../art/desk/pad-cord.svg")),
)
.catalogue();

pub const PAD_CORD_3XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 450.),
    Picture::Svg(include_str!("../../art/desk/pad-cord-3xl.svg")),
)
.catalogue();

pub const PAD_CORD_XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 338.),
    Picture::Svg(include_str!("../../art/desk/pad-cord-xl.svg")),
)
.catalogue();

pub const PAD_CORNER: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 427.),
    Picture::Svg(include_str!("../../art/desk/pad-corner.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::inside(0.0250, 0.5609)),
    (LightZone::Right, Place::inside(0.9762, 0.5609)),
    (LightZone::Logo, Place::inside(0.9310, 0.1522)),
]);

pub const PAD_CORNER_3XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 484.),
    Picture::Svg(include_str!("../../art/desk/pad-corner-3xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::inside(0.0250, 0.5537)),
    (LightZone::Right, Place::inside(0.9762, 0.5537)),
    (LightZone::Logo, Place::inside(0.9310, 0.1343)),
]);

pub const PAD_DOCK: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (440., 421.),
    Picture::Svg(include_str!("../../art/desk/pad-dock.svg")),
)
.catalogue()
.zones(&[
    // The rear corners are occluded. Select them at the ends of the light guide.
    (LightZone::Extra(1), Place::inside(0.3864, 0.9121)),
    (LightZone::Extra(2), Place::inside(0.1568, 0.9050)),
    (LightZone::Extra(3), Place::inside(0.8432, 0.9050)),
    (LightZone::Extra(4), Place::inside(0.6136, 0.9121)),
]);

pub const PAD_FRAME: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 604.),
    Picture::Svg(include_str!("../../art/desk/pad-frame.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.0439, 0.1308)),
    (LightZone::Extra(2), Place::inside(0.2148, 0.1209)),
    (LightZone::Extra(3), Place::inside(0.4055, 0.1209)),
    (LightZone::Extra(4), Place::inside(0.5961, 0.1209)),
    (LightZone::Extra(5), Place::inside(0.7867, 0.1209)),
    (LightZone::Extra(6), Place::inside(0.9576, 0.1308)),
    (LightZone::Extra(7), Place::inside(0.9667, 0.2828)),
    (LightZone::Extra(8), Place::inside(0.9667, 0.4563)),
    (LightZone::Extra(9), Place::inside(0.9667, 0.6298)),
    (LightZone::Extra(10), Place::inside(0.9667, 0.8033)),
    (LightZone::Extra(11), Place::inside(0.9576, 0.9503)),
    (LightZone::Extra(12), Place::inside(0.7867, 0.9603)),
    (LightZone::Extra(13), Place::inside(0.5961, 0.9603)),
    (LightZone::Extra(14), Place::inside(0.4055, 0.9603)),
    (LightZone::Extra(15), Place::inside(0.2148, 0.9603)),
    (LightZone::Extra(16), Place::inside(0.0439, 0.9503)),
    (LightZone::Extra(17), Place::inside(0.0348, 0.8033)),
    (LightZone::Extra(18), Place::inside(0.0348, 0.6298)),
    (LightZone::Extra(19), Place::inside(0.0348, 0.4563)),
    (LightZone::Extra(20), Place::inside(0.0348, 0.2828)),
]);

pub const PAD_HARD: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 531.),
    Picture::Svg(include_str!("../../art/desk/pad-hard.svg")),
)
.catalogue();

pub const PAD_HUB_XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 457.),
    Picture::Svg(include_str!("../../art/desk/pad-hub-xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5006, 0.1554)),
    (LightZone::Extra(2), Place::inside(0.5006, 0.9519)),
]);

pub const PAD_OFFSET: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 531.),
    Picture::Svg(include_str!("../../art/desk/pad-offset.svg")),
)
.catalogue();

pub const PAD_PERIMETER: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 547.),
    Picture::Svg(include_str!("../../art/desk/pad-perimeter.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.9667, 0.1645)),
    (LightZone::Extra(2), Place::inside(0.9667, 0.3560)),
    (LightZone::Extra(3), Place::inside(0.9667, 0.5475)),
    (LightZone::Extra(4), Place::inside(0.9667, 0.7390)),
    (LightZone::Extra(5), Place::inside(0.9667, 0.9305)),
    (LightZone::Extra(6), Place::inside(0.8184, 0.9580)),
    (LightZone::Extra(7), Place::inside(0.6596, 0.9580)),
    (LightZone::Extra(8), Place::inside(0.5008, 0.9580)),
    (LightZone::Extra(9), Place::inside(0.3419, 0.9580)),
    (LightZone::Extra(10), Place::inside(0.1831, 0.9580)),
    (LightZone::Extra(11), Place::inside(0.0348, 0.9305)),
    (LightZone::Extra(12), Place::inside(0.0348, 0.7390)),
    (LightZone::Extra(13), Place::inside(0.0348, 0.5475)),
    (LightZone::Extra(14), Place::inside(0.0348, 0.3560)),
    (LightZone::Extra(15), Place::inside(0.0348, 0.1645)),
]);

pub const PAD_RIGID: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 565.),
    Picture::Svg(include_str!("../../art/desk/pad-rigid.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.0985, 0.1398)),
    (LightZone::Extra(2), Place::inside(0.3783, 0.1292)),
    (LightZone::Extra(3), Place::inside(0.6778, 0.1292)),
    (LightZone::Extra(4), Place::inside(0.9576, 0.1398)),
    (LightZone::Extra(5), Place::inside(0.9667, 0.4029)),
    (LightZone::Extra(6), Place::inside(0.9667, 0.6891)),
    (LightZone::Extra(7), Place::inside(0.9576, 0.9469)),
    (LightZone::Extra(8), Place::inside(0.6778, 0.9575)),
    (LightZone::Extra(9), Place::inside(0.3783, 0.9575)),
    (LightZone::Extra(10), Place::inside(0.0985, 0.9469)),
    (LightZone::Extra(11), Place::inside(0.0894, 0.6891)),
    (LightZone::Extra(12), Place::inside(0.0894, 0.4029)),
]);

pub const PAD_SOFT: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 575.),
    Picture::Svg(include_str!("../../art/desk/pad-soft.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::inside(0.0848, 0.5452)),
    (LightZone::Right, Place::inside(0.9712, 0.5452)),
]);

pub const PAD_SOFT_XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 423.),
    Picture::Svg(include_str!("../../art/desk/pad-soft-xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Left, Place::inside(0.0667, 0.5615)),
    (LightZone::Right, Place::inside(0.9774, 0.5615)),
]);

pub const PAD_WOVEN: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 539.),
    Picture::Svg(include_str!("../../art/desk/pad-woven.svg")),
)
.catalogue();

pub const PAD_WOVEN_LARGE: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (660., 548.),
    Picture::Svg(include_str!("../../art/desk/pad-woven-large.svg")),
)
.catalogue();

pub const PAD_WOVEN_XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 407.),
    Picture::Svg(include_str!("../../art/desk/pad-woven-xl.svg")),
)
.catalogue();

pub const PAD_XL: Artwork = Artwork::new(
    DeviceKind::Mousepad,
    &[],
    (840., 337.),
    Picture::Svg(include_str!("../../art/desk/pad-xl.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5220, 0.2107)),
    (LightZone::Extra(2), Place::inside(0.5220, 0.9347)),
]);

pub const PANELS: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (694., 436.),
    Picture::Svg(include_str!("../../art/desk/panels.svg")),
)
.catalogue();

pub const PIN_DOCK: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 421.),
    Picture::Svg(include_str!("../../art/desk/pin-dock.svg")),
)
.catalogue();

pub const PORT_DOCK: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (618., 180.),
    Picture::Svg(include_str!("../../art/desk/port-dock.svg")),
)
.catalogue();

pub const PUMP_DISPLAY: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (450., 450.),
    Picture::Svg(include_str!("../../art/desk/pump-display.svg")),
)
.catalogue();

pub const REMOTE: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (282., 495.),
    Picture::Svg(include_str!("../../art/desk/remote.svg")),
)
.catalogue();

pub const RESERVOIR: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (360., 612.),
    Picture::Svg(include_str!("../../art/desk/reservoir.svg")),
)
.catalogue();

pub const RGB_HUB: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (613., 337.),
    Picture::Svg(include_str!("../../art/desk/rgb-hub.svg")),
)
.catalogue();

pub const RGB_TABLE: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (790., 524.),
    Picture::Svg(include_str!("../../art/desk/rgb-table.svg")),
)
.catalogue();

pub const STAND_FLAT: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 640.),
    Picture::Svg(include_str!("../../art/desk/stand-flat.svg")),
)
.catalogue();

pub const STAND_RECT: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 640.),
    Picture::Svg(include_str!("../../art/desk/stand-rect.svg")),
)
.catalogue()
.zones(&[
    (LightZone::Extra(1), Place::inside(0.5000, 0.7188)),
    (LightZone::Extra(2), Place::inside(0.8341, 0.7250)),
    (LightZone::Extra(3), Place::inside(0.8659, 0.7984)),
    (LightZone::Extra(4), Place::inside(0.8841, 0.9281)),
    (LightZone::Logo, Place::inside(0.6386, 0.2437)),
    (LightZone::Extra(6), Place::inside(0.5000, 0.9281)),
    (LightZone::Extra(7), Place::inside(0.1159, 0.9281)),
    (LightZone::Extra(8), Place::inside(0.1295, 0.7984)),
    (LightZone::Extra(9), Place::inside(0.1659, 0.7250)),
]);

pub const STAND_ROUND: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 640.),
    Picture::Svg(include_str!("../../art/desk/stand-round.svg")),
)
.catalogue();

pub const STRIPS: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (641., 429.),
    Picture::Svg(include_str!("../../art/desk/strips.svg")),
)
.catalogue();

pub const SUPER_TOWER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (577., 620.),
    Picture::Svg(include_str!("../../art/desk/super-tower.svg")),
)
.catalogue();

pub const SYSTEM_HUB: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (438., 428.),
    Picture::Svg(include_str!("../../art/desk/system-hub.svg")),
)
.catalogue();

pub const TOWER: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (504., 620.),
    Picture::Svg(include_str!("../../art/desk/tower.svg")),
)
.catalogue();

pub const TOWERS: Artwork = Artwork::new(
    DeviceKind::Strip,
    &[],
    (440., 640.),
    Picture::Svg(include_str!("../../art/desk/towers.svg")),
)
.catalogue();

pub const TRI_FAN: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (690., 355.),
    Picture::Svg(include_str!("../../art/desk/tri-fan.svg")),
)
.catalogue();

pub const TRI_FRAME: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (690., 355.),
    Picture::Svg(include_str!("../../art/desk/tri-frame.svg")),
)
.catalogue();

pub const TRI_METAL: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (690., 355.),
    Picture::Svg(include_str!("../../art/desk/tri-metal.svg")),
)
.catalogue();

pub const TRI_SHELL: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (690., 355.),
    Picture::Svg(include_str!("../../art/desk/tri-shell.svg")),
)
.catalogue();

pub const TRI_SILVER: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (690., 355.),
    Picture::Svg(include_str!("../../art/desk/tri-silver.svg")),
)
.catalogue();

pub const TRI_SLIM: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (690., 355.),
    Picture::Svg(include_str!("../../art/desk/tri-slim.svg")),
)
.catalogue();

pub const WATER_BLOCK: Artwork = Artwork::new(
    DeviceKind::Gpu,
    &[],
    (591., 355.),
    Picture::Svg(include_str!("../../art/desk/water-block.svg")),
)
.catalogue();

pub const WHEEL_DARK: Artwork = Artwork::new(
    DeviceKind::Wheel,
    &[],
    (620., 620.),
    Picture::Svg(include_str!("../../art/desk/wheel-dark.svg")),
)
.catalogue();

pub const WHEEL_DIAL: Artwork = Artwork::new(
    DeviceKind::Wheel,
    &[],
    (728., 620.),
    Picture::Svg(include_str!("../../art/desk/wheel-dial.svg")),
)
.catalogue();

pub const WHEEL_PAIR: Artwork = Artwork::new(
    DeviceKind::Wheel,
    &[],
    (620., 620.),
    Picture::Svg(include_str!("../../art/desk/wheel-pair.svg")),
)
.catalogue();

pub const WHEEL_SIX: Artwork = Artwork::new(
    DeviceKind::Wheel,
    &[],
    (620., 620.),
    Picture::Svg(include_str!("../../art/desk/wheel-six.svg")),
)
.catalogue();
