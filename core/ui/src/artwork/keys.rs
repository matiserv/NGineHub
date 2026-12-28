//! Shared passive enclosures. Integrations supply the matching names.
use super::{Artwork, DeviceKind, KeyBank, KeyLayout, Keys, Picture};

pub const KEY_COMPACT75_LAPTOP_LOW_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (786., 521.),
    Picture::Svg(include_str!("../../art/keys/compact75-laptop-low-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01145,
    y: 0.05566,
    width: 0.9771,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT75_LOW_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (786., 313.),
    Picture::Svg(include_str!("../../art/keys/compact75-low-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01145,
    y: 0.02875,
    width: 0.9771,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT75_PAD_RAIL_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1001., 349.),
    Picture::Svg(include_str!("../../art/keys/compact75-pad-rail-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01998,
    y: 0.09742,
    width: 0.76723,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT75_PAD_VENT_LOW_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (979., 333.),
    Picture::Svg(include_str!(
        "../../art/keys/compact75-pad-vent-low-flat.svg"
    )),
)
.catalogue()
.keys(Keys {
    x: 0.00919,
    y: 0.08709,
    width: 0.78447,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (794., 302.),
    Picture::Svg(include_str!("../../art/keys/compact-chin.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01637,
    y: 0.04305,
    width: 0.96725,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_LOW_SIDES: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (786., 265.),
    Picture::Svg(include_str!("../../art/keys/compact-low-sides.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01145,
    y: 0.03396,
    width: 0.9771,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_WIDE_SIDES: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (808., 287.),
    Picture::Svg(include_str!("../../art/keys/compact-wide-sides.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02475,
    y: 0.06969,
    width: 0.9505,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_DENSE_FLAT_RAIL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (938., 342.),
    Picture::Svg(include_str!("../../art/keys/dense-flat-rail.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01386,
    y: 0.09942,
    width: 0.97228,
    columns: 19.,
})
.layout(KeyLayout::Dense);

pub const KEY_EIGHTY_FLAT_WIDE_SIGNAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (856., 335.),
    Picture::Svg(include_str!("../../art/keys/eighty-flat-wide-signal.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02336,
    y: 0.0597,
    width: 0.95327,
    columns: 17.,
})
.layout(KeyLayout::Eighty);

pub const KEY_FULL_BANK_INLINE_ROLL_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1172., 350.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-inline-roll-chin.svg"),
        bank: KeyBank {
            x: 0.01706,
            y: 0.03714,
            width: 0.03754,
            height: 0.12286,
            step: 0.13714,
            labels: &["M1", "M2", "M3", "M4", "M5", "M6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06741,
    y: 0.03714,
    width: 0.9215,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_INLINE_ROLL_COMMAND_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1172., 350.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-inline-roll-command-chin.svg"),
        bank: KeyBank {
            x: 0.01706,
            y: 0.17429,
            width: 0.03754,
            height: 0.12286,
            step: 0.13714,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06741,
    y: 0.03714,
    width: 0.9215,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_MEDIA_PRO: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1172., 369.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-media-pro.svg"),
        bank: KeyBank {
            x: 0.01706,
            y: 0.16531,
            width: 0.03754,
            height: 0.11653,
            step: 0.13008,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06741,
    y: 0.16531,
    width: 0.9215,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 350.),
    Picture::Svg(include_str!("../../art/keys/full-chin.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.03714,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_DISPLAY_MEDIA_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1172., 369.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-display-media-bank.svg"),
        bank: KeyBank {
            x: 0.01706,
            y: 0.16531,
            width: 0.03754,
            height: 0.11653,
            step: 0.13008,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06741,
    y: 0.16531,
    width: 0.9215,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_FLAT_RAIL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 342.),
    Picture::Svg(include_str!("../../art/keys/full-flat-rail.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.09942,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_FLAT_RAIL_OLED: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 342.),
    Picture::Svg(include_str!("../../art/keys/full-flat-rail-oled.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.09942,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_INLINE_KNOB_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 321.),
    Picture::Svg(include_str!("../../art/keys/full-inline-knob-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.0405,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_INLINE_QUAD_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 321.),
    Picture::Svg(include_str!("../../art/keys/full-inline-quad-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.0405,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_INLINE_ROLL_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 350.),
    Picture::Svg(include_str!("../../art/keys/full-inline-roll-chin.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.03714,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_INLINE_ROLL_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 321.),
    Picture::Svg(include_str!("../../art/keys/full-inline-roll-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.0405,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_LAPTOP_LOW_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1098., 521.),
    Picture::Svg(include_str!("../../art/keys/full-laptop-low-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0082,
    y: 0.05566,
    width: 0.98361,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_LOW_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1098., 313.),
    Picture::Svg(include_str!("../../art/keys/full-low-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0082,
    y: 0.02875,
    width: 0.98361,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_CENTRE_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 369.),
    Picture::Svg(include_str!("../../art/keys/full-media-centre-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.16531,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 369.),
    Picture::Svg(include_str!("../../art/keys/full-media-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.16531,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_GLINE_BANK_LOW_RADIO: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1164., 365.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-media-gline-bank-low-radio.svg"),
        bank: KeyBank {
            x: 0.01375,
            y: 0.29863,
            width: 0.0378,
            height: 0.11781,
            step: 0.13151,
            labels: &["G1", "G2", "G3", "G4", "G5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06443,
    y: 0.16712,
    width: 0.92784,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_PRO: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 369.),
    Picture::Svg(include_str!("../../art/keys/full-media-pro.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.16531,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1120., 335.),
    Picture::Svg(include_str!("../../art/keys/full-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01786,
    y: 0.0597,
    width: 0.96429,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WIDE_BANK_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1186., 364.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-wide-bank-chin.svg"),
        bank: KeyBank {
            x: 0.02277,
            y: 0.05495,
            width: 0.0371,
            height: 0.11813,
            step: 0.13187,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07251,
    y: 0.05495,
    width: 0.91062,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WIDE_MEDIA_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1186., 376.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-wide-media-bank.svg"),
        bank: KeyBank {
            x: 0.02277,
            y: 0.16223,
            width: 0.0371,
            height: 0.11436,
            step: 0.12766,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07251,
    y: 0.16223,
    width: 0.91062,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WIDE_SCREW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1120., 335.),
    Picture::Svg(include_str!("../../art/keys/full-wide-screw.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01786,
    y: 0.0597,
    width: 0.96429,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_HAND: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (396., 510.),
    Picture::Svg(include_str!("../../art/keys/hand.svg")),
)
.catalogue();

pub const KEY_KNOB75_LOW_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (810., 313.),
    Picture::Svg(include_str!("../../art/keys/knob75-low-knob.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01111,
    y: 0.02875,
    width: 0.97778,
    columns: 16.5,
})
.layout(KeyLayout::Knob75);

pub const KEY_KNOB75_WIDE_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (832., 335.),
    Picture::Svg(include_str!("../../art/keys/knob75-wide-knob.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02404,
    y: 0.0597,
    width: 0.95192,
    columns: 16.5,
})
.layout(KeyLayout::Knob75);

pub const KEY_KNOB96_FLAT_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1010., 321.),
    Picture::Svg(include_str!("../../art/keys/knob96-flat-knob.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01287,
    y: 0.0405,
    width: 0.97426,
    columns: 20.5,
})
.layout(KeyLayout::Knob96);

pub const KEY_KNOB96_WIDE_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1024., 335.),
    Picture::Svg(include_str!("../../art/keys/knob96-wide-knob.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01953,
    y: 0.0597,
    width: 0.96094,
    columns: 20.5,
})
.layout(KeyLayout::Knob96);

pub const KEY_MEDIATKL_FLAT_RAIL_OLED: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 342.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-flat-rail-oled.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.09942,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MEDIATKL_INLINE_KNOB_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 321.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-inline-knob-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.0405,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MEDIATKL_INLINE_ROLL_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 321.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-inline-roll-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.0405,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MINI_FLAT_STRAP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (746., 273.),
    Picture::Svg(include_str!("../../art/keys/mini-flat-strap.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01743,
    y: 0.04762,
    width: 0.96515,
    columns: 15.,
})
.layout(KeyLayout::Mini);

pub const KEY_MINI_LOW_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (738., 265.),
    Picture::Svg(include_str!("../../art/keys/mini-low-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0122,
    y: 0.03396,
    width: 0.97561,
    columns: 15.,
})
.layout(KeyLayout::Mini);

pub const KEY_MINI_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (760., 287.),
    Picture::Svg(include_str!("../../art/keys/mini-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02632,
    y: 0.06969,
    width: 0.94737,
    columns: 15.,
})
.layout(KeyLayout::Mini);

pub const KEY_NUM: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (258., 379.),
    Picture::Svg(include_str!("../../art/keys/num.svg")),
)
.catalogue();

pub const KEY_NUM_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (326., 382.),
    Picture::Svg(include_str!("../../art/keys/num-knob.svg")),
)
.catalogue();

pub const KEY_NUM_SIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (332., 328.),
    Picture::Svg(include_str!("../../art/keys/num-side.svg")),
)
.catalogue();

pub const KEY_SCREEN75_WIDE_DISPLAY75: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (832., 335.),
    Picture::Svg(include_str!("../../art/keys/screen75-wide-display75.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02404,
    y: 0.0597,
    width: 0.95192,
    columns: 16.5,
})
.layout(KeyLayout::Screen75);

pub const KEY_SPLIT75: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1001., 344.),
    Picture::Svg(include_str!("../../art/keys/split75.svg")),
)
.catalogue();

pub const KEY_TENKEYLESS_FLAT_LOW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 313.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-flat-low.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.02875,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_MEDIA_CENTRE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 369.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-media-centre.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.16531,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_MEDIA_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 369.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-media-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.16531,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_MEDIA_GLINE_LOW_RADIO: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 365.),
    Picture::Svg(include_str!(
        "../../art/keys/tenkeyless-media-gline-low-radio.svg"
    )),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.16712,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_RAIL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 342.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-rail.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.09942,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_WIDE_SCREW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (916., 335.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-wide-screw.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02183,
    y: 0.0597,
    width: 0.95633,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_THREE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (280., 150.),
    Picture::Svg(include_str!("../../art/keys/three.svg")),
)
.catalogue();
