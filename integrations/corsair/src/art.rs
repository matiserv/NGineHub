//! Geometry and passive artwork only. The hub paints the keys.
use ngine_ui::{
    DeviceKind,
    artwork::{Artwork, KeyBank, Keys, Picture},
};

const W: f32 = 24.75;
const H: f32 = 9.15;
const TOP: f32 = 1.18;
pub const ALL: &[Artwork] = &[Artwork::new(
    DeviceKind::Keyboard,
    &["K55 RGB"],
    (W, H),
    Picture::Keyboard {
        shell: include_str!("k55.svg"),
        bank: KeyBank {
            x: 0.38 / W,
            y: TOP / H,
            width: 0.95 / W,
            height: 0.9 / H,
            step: 1. / H,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.33,
        },
    },
)
.keys(Keys {
    x: 1.9 / W,
    y: TOP / H,
    width: 22.5 / W,
    columns: 22.5,
})];
