//! Shared passive enclosures. Integrations supply the matching names.
use super::{Artwork, DeviceKind, KeyBank, KeyLayout, Keys, Picture};

pub const KEY_COMPACT75_FRAME: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (800., 322.),
    Picture::Svg(include_str!("../../art/keys/compact75-frame.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02,
    y: 0.04969,
    width: 0.96,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT75_LOOP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (802., 314.),
    Picture::Svg(include_str!("../../art/keys/compact75-loop.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02868,
    y: 0.03822,
    width: 0.95761,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT75_LOW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (786., 306.),
    Picture::Svg(include_str!("../../art/keys/compact75-low.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01145,
    y: 0.02941,
    width: 0.9771,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT75_STRIP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (786., 337.),
    Picture::Svg(include_str!("../../art/keys/compact75-strip.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01145,
    y: 0.11276,
    width: 0.9771,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COMPACT_BEVEL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (796., 293.),
    Picture::Svg(include_str!("../../art/keys/compact-bevel.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01759,
    y: 0.05119,
    width: 0.96482,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (790., 301.),
    Picture::Svg(include_str!("../../art/keys/compact-chin.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01392,
    y: 0.03654,
    width: 0.97215,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_EDGE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (782., 258.),
    Picture::Svg(include_str!("../../art/keys/compact-edge.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.00895,
    y: 0.03101,
    width: 0.9821,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_LOOP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (802., 266.),
    Picture::Svg(include_str!("../../art/keys/compact-loop.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02868,
    y: 0.04511,
    width: 0.95761,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_LOW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (786., 258.),
    Picture::Svg(include_str!("../../art/keys/compact-low.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01145,
    y: 0.03488,
    width: 0.9771,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_STRIP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (784., 286.),
    Picture::Svg(include_str!("../../art/keys/compact-strip.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0102,
    y: 0.12587,
    width: 0.97959,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COMPACT_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (806., 280.),
    Picture::Svg(include_str!("../../art/keys/compact-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02357,
    y: 0.06786,
    width: 0.95285,
    columns: 16.,
})
.layout(KeyLayout::Compact);

pub const KEY_COUCH_PAD_PLUS: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1120., 435.),
    Picture::Svg(include_str!("../../art/keys/couch-pad-plus.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01964,
    y: 0.21379,
    width: 0.68571,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_COUCH_PAD: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1028., 350.),
    Picture::Svg(include_str!("../../art/keys/couch-pad.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01654,
    y: 0.11429,
    width: 0.74708,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_DENSE_CORNERS: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (992., 392.),
    Picture::Svg(include_str!("../../art/keys/dense-corners.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.04032,
    y: 0.13265,
    width: 0.91935,
    columns: 19.,
})
.layout(KeyLayout::Dense);

pub const KEY_EIGHTY_SIGNAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (854., 329.),
    Picture::Svg(include_str!("../../art/keys/eighty-signal.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02225,
    y: 0.05775,
    width: 0.9555,
    columns: 17.,
})
.layout(KeyLayout::Eighty);

pub const KEY_FULL_BADGE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1104., 316.),
    Picture::Svg(include_str!("../../art/keys/full-badge.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01087,
    y: 0.05063,
    width: 0.97826,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BAND: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1112., 338.),
    Picture::Svg(include_str!("../../art/keys/full-band.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01439,
    y: 0.04142,
    width: 0.97122,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_LINE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1198., 510.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-line.svg"),
        bank: KeyBank {
            x: 0.02755,
            y: 0.23529,
            width: 0.03589,
            height: 0.08235,
            step: 0.09412,
            labels: &["G1", "G2", "G3", "G4", "G5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07679,
    y: 0.14118,
    width: 0.9015,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_ARC: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1198., 510.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-arc.svg"),
        bank: KeyBank {
            x: 0.02755,
            y: 0.23529,
            width: 0.03589,
            height: 0.08235,
            step: 0.09412,
            labels: &["G1", "G2", "G3", "G4", "G5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07679,
    y: 0.14118,
    width: 0.9015,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_METAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1190., 378.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-metal.svg"),
        bank: KeyBank {
            x: 0.02437,
            y: 0.29101,
            width: 0.03613,
            height: 0.11111,
            step: 0.12698,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07395,
    y: 0.16402,
    width: 0.90756,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_MIXER: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1214., 498.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-mixer.svg"),
        bank: KeyBank {
            x: 0.03377,
            y: 0.25301,
            width: 0.03542,
            height: 0.08434,
            step: 0.09639,
            labels: &["G1", "G2", "G3", "G4", "G5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.08237,
    y: 0.15663,
    width: 0.88962,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1172., 316.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-roll.svg"),
        bank: KeyBank {
            x: 0.01706,
            y: 0.04114,
            width: 0.03669,
            height: 0.13291,
            step: 0.1519,
            labels: &["M1", "M2", "M3", "M4", "M5", "M6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06741,
    y: 0.04114,
    width: 0.9215,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_ROLL_DIAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1172., 316.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-roll-dial.svg"),
        bank: KeyBank {
            x: 0.01706,
            y: 0.19304,
            width: 0.03669,
            height: 0.13291,
            step: 0.1519,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06741,
    y: 0.04114,
    width: 0.9215,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BANK_WAVE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1206., 396.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-bank-wave.svg"),
        bank: KeyBank {
            x: 0.03068,
            y: 0.17172,
            width: 0.03566,
            height: 0.10606,
            step: 0.12121,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.0796,
    y: 0.17172,
    width: 0.89552,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_BEVEL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1108., 343.),
    Picture::Svg(include_str!("../../art/keys/full-bevel.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01264,
    y: 0.04373,
    width: 0.97473,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 356.),
    Picture::Svg(include_str!("../../art/keys/full-chin.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.03371,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CHIN_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1176., 362.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-chin-bank.svg"),
        bank: KeyBank {
            x: 0.01871,
            y: 0.17127,
            width: 0.03656,
            height: 0.11602,
            step: 0.1326,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.06888,
    y: 0.03867,
    width: 0.91837,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CHIN_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 356.),
    Picture::Svg(include_str!("../../art/keys/full-chin-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.03371,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CURVE_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1236., 458.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-curve-bank.svg"),
        bank: KeyBank {
            x: 0.03317,
            y: 0.22707,
            width: 0.03479,
            height: 0.0917,
            step: 0.1048,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.08091,
    y: 0.22707,
    width: 0.87379,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CURVE_PAIR: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1250., 458.),
    Picture::Svg(include_str!("../../art/keys/full-curve-pair.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0912,
    y: 0.22707,
    width: 0.864,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_CURVE_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1286., 458.),
    Picture::Svg(include_str!("../../art/keys/full-curve-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.11664,
    y: 0.22707,
    width: 0.83981,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_DOCKED: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1118., 351.),
    Picture::Svg(include_str!("../../art/keys/full-docked.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0161,
    y: 0.05128,
    width: 0.96601,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_ERGO: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1128., 504.),
    Picture::Svg(include_str!("../../art/keys/full-ergo.svg")),
)
.catalogue();

pub const KEY_FULL_FLARE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1120., 368.),
    Picture::Svg(include_str!("../../art/keys/full-flare.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01786,
    y: 0.15761,
    width: 0.96429,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1098., 306.),
    Picture::Svg(include_str!("../../art/keys/full-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0082,
    y: 0.02941,
    width: 0.98361,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_FRAME: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 314.),
    Picture::Svg(include_str!("../../art/keys/full-frame.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.0414,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_GRID: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1128., 398.),
    Picture::Svg(include_str!("../../art/keys/full-grid.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02128,
    y: 0.16583,
    width: 0.95745,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1104., 317.),
    Picture::Svg(include_str!("../../art/keys/full-knob.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01087,
    y: 0.04416,
    width: 0.97826,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_KNOB_PLATE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 327.),
    Picture::Svg(include_str!("../../art/keys/full-knob-plate.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.05199,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_LCD_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1236., 458.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-lcd-bank.svg"),
        bank: KeyBank {
            x: 0.03317,
            y: 0.22707,
            width: 0.03479,
            height: 0.0917,
            step: 0.1048,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.08091,
    y: 0.22707,
    width: 0.87379,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_LCD_COLOUR: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1250., 560.),
    Picture::Svg(include_str!("../../art/keys/full-lcd-colour.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0912,
    y: 0.36786,
    width: 0.864,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_LCD_FLUSH: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1286., 488.),
    Picture::Svg(include_str!("../../art/keys/full-lcd-flush.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.11664,
    y: 0.29508,
    width: 0.83981,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_LCD_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1286., 578.),
    Picture::Svg(include_str!("../../art/keys/full-lcd-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.11664,
    y: 0.38754,
    width: 0.83981,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MATRIX: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1110., 364.),
    Picture::Svg(include_str!("../../art/keys/full-matrix.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01351,
    y: 0.15934,
    width: 0.97297,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_CENTRE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1114., 362.),
    Picture::Svg(include_str!("../../art/keys/full-media-centre.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01526,
    y: 0.1547,
    width: 0.96948,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_LIGHT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 363.),
    Picture::Svg(include_str!("../../art/keys/full-media-light.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.16529,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_PLATE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1112., 380.),
    Picture::Svg(include_str!("../../art/keys/full-media-plate.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01439,
    y: 0.18947,
    width: 0.97122,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_ROUND: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1108., 358.),
    Picture::Svg(include_str!("../../art/keys/full-media-round.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01264,
    y: 0.15642,
    width: 0.97473,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_STRIP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 363.),
    Picture::Svg(include_str!("../../art/keys/full-media-strip.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.15978,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_MEDIA_TOP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1132., 493.),
    Picture::Svg(include_str!("../../art/keys/full-media-top.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02297,
    y: 0.11765,
    width: 0.95406,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_NOTCH_REST: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1122., 478.),
    Picture::Svg(include_str!("../../art/keys/full-notch-rest.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01872,
    y: 0.04393,
    width: 0.96257,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_OLED: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1098., 315.),
    Picture::Svg(include_str!("../../art/keys/full-oled.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0082,
    y: 0.04762,
    width: 0.98361,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_ORBIT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1248., 422.),
    Picture::Svg(include_str!("../../art/keys/full-orbit.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.06731,
    y: 0.109,
    width: 0.86538,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_PALM: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1134., 512.),
    Picture::Svg(include_str!("../../art/keys/full-palm.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02381,
    y: 0.10156,
    width: 0.95238,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_PLATE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1102., 316.),
    Picture::Svg(include_str!("../../art/keys/full-plate.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.00998,
    y: 0.04114,
    width: 0.98004,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_PLATE_BADGE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 327.),
    Picture::Svg(include_str!("../../art/keys/full-plate-badge.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.05199,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_QUAD: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1102., 310.),
    Picture::Svg(include_str!("../../art/keys/full-quad.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.00998,
    y: 0.03548,
    width: 0.98004,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_QUAD_ROUND: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1102., 312.),
    Picture::Svg(include_str!("../../art/keys/full-quad-round.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.00998,
    y: 0.03526,
    width: 0.98004,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_RAIL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1104., 334.),
    Picture::Svg(include_str!("../../art/keys/full-rail.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01087,
    y: 0.1018,
    width: 0.97826,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_RAIL_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 345.),
    Picture::Svg(include_str!("../../art/keys/full-rail-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.12754,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_REST: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1148., 476.),
    Picture::Svg(include_str!("../../art/keys/full-rest.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02962,
    y: 0.06303,
    width: 0.94077,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1098., 306.),
    Picture::Svg(include_str!("../../art/keys/full-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0082,
    y: 0.02941,
    width: 0.98361,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_ROLL_BADGE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1106., 315.),
    Picture::Svg(include_str!("../../art/keys/full-roll-badge.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01175,
    y: 0.0381,
    width: 0.97649,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_ROLL_FRAME: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1112., 332.),
    Picture::Svg(include_str!("../../art/keys/full-roll-frame.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01439,
    y: 0.04217,
    width: 0.97122,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_SLIM: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1098., 328.),
    Picture::Svg(include_str!("../../art/keys/full-slim.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0082,
    y: 0.09146,
    width: 0.98361,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_THUMB_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1234., 434.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-thumb-bank.svg"),
        bank: KeyBank {
            x: 0.04133,
            y: 0.23502,
            width: 0.03485,
            height: 0.09677,
            step: 0.1106,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.08914,
    y: 0.12442,
    width: 0.8752,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_TOP_DIAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1128., 364.),
    Picture::Svg(include_str!("../../art/keys/full-top-dial.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02128,
    y: 0.14835,
    width: 0.95745,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_TOUCH: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1116., 328.),
    Picture::Svg(include_str!("../../art/keys/full-touch.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01613,
    y: 0.05488,
    width: 0.96774,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_TWIN_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1290., 474.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-twin-bank.svg"),
        bank: KeyBank {
            x: 0.03643,
            y: 0.23207,
            width: 0.03333,
            height: 0.08861,
            step: 0.10127,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.08217,
    y: 0.1308,
    width: 0.83721,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WEDGE_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1194., 364.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-wedge-bank.svg"),
        bank: KeyBank {
            x: 0.02596,
            y: 0.06593,
            width: 0.03601,
            height: 0.11538,
            step: 0.13187,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07538,
    y: 0.06593,
    width: 0.90452,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WEDGE_ROW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1240., 480.),
    Picture::Svg(include_str!("../../art/keys/full-wedge-row.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.09839,
    y: 0.15833,
    width: 0.87097,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1120., 330.),
    Picture::Svg(include_str!("../../art/keys/full-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01786,
    y: 0.06061,
    width: 0.96429,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_FULL_WINGS_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1238., 468.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/full-wings-bank.svg"),
        bank: KeyBank {
            x: 0.04281,
            y: 0.18803,
            width: 0.03473,
            height: 0.08974,
            step: 0.10256,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.09047,
    y: 0.08547,
    width: 0.87237,
    columns: 22.5,
})
.layout(KeyLayout::Full);

pub const KEY_KNOB65_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (828., 278.),
    Picture::Svg(include_str!("../../art/keys/knob65-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02174,
    y: 0.06475,
    width: 0.95652,
    columns: 16.5,
})
.layout(KeyLayout::Knob65);

pub const KEY_KNOB75_BEVEL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (820., 341.),
    Picture::Svg(include_str!("../../art/keys/knob75-bevel.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01707,
    y: 0.04399,
    width: 0.96585,
    columns: 16.5,
})
.layout(KeyLayout::Knob75);

pub const KEY_KNOB75_LOW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (814., 314.),
    Picture::Svg(include_str!("../../art/keys/knob75-low.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01351,
    y: 0.03822,
    width: 0.97297,
    columns: 16.5,
})
.layout(KeyLayout::Knob75);

pub const KEY_KNOB75_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (828., 326.),
    Picture::Svg(include_str!("../../art/keys/knob75-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02174,
    y: 0.05521,
    width: 0.95652,
    columns: 16.5,
})
.layout(KeyLayout::Knob75);

pub const KEY_KNOB96_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1020., 326.),
    Picture::Svg(include_str!("../../art/keys/knob96-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01765,
    y: 0.05521,
    width: 0.96471,
    columns: 20.5,
})
.layout(KeyLayout::Knob96);

pub const KEY_LAPTOP_MACRO: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (992., 655.),
    Picture::Svg(include_str!("../../art/keys/laptop-macro.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.1129,
    y: 0.09466,
    width: 0.77419,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_LAPTOP_NUMPAD: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1024., 645.),
    Picture::Svg(include_str!("../../art/keys/laptop-numpad.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.05469,
    y: 0.09612,
    width: 0.89062,
    columns: 19.,
})
.layout(KeyLayout::Dense);

pub const KEY_LAPTOP_KEYS_TOUCH: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1100., 710.),
    Picture::Svg(include_str!("../../art/keys/laptop-keys-touch.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.04182,
    y: 0.30282,
    width: 0.69818,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_LAPTOP_SIDE_PAD: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1054., 502.),
    Picture::Svg(include_str!("../../art/keys/laptop-side-pad.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02846,
    y: 0.12749,
    width: 0.72865,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_LAPTOP_SPEAKERS: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (944., 623.),
    Picture::Svg(include_str!("../../art/keys/laptop-speakers.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.09322,
    y: 0.09952,
    width: 0.81356,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_LAPTOP_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1120., 694.),
    Picture::Svg(include_str!("../../art/keys/laptop-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.15714,
    y: 0.08934,
    width: 0.68571,
    columns: 16.,
})
.layout(KeyLayout::Compact75);

pub const KEY_MEDIATKL_KNOB: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 309.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-knob.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.03236,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MEDIATKL_KNOB_PLATE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (898., 320.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-knob-plate.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01225,
    y: 0.04375,
    width: 0.9755,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MEDIATKL_OLED: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 315.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-oled.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.04762,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MEDIATKL_RAIL_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (900., 344.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-rail-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01333,
    y: 0.12791,
    width: 0.97333,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_MEDIATKL_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 309.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.03236,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MEDIATKL_SCREEN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (916., 330.),
    Picture::Svg(include_str!("../../art/keys/mediatkl-screen.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02183,
    y: 0.06061,
    width: 0.95633,
    columns: 18.25,
})
.layout(KeyLayout::MediaTkl);

pub const KEY_MINI_BAND: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (752., 298.),
    Picture::Svg(include_str!("../../art/keys/mini-band.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02128,
    y: 0.04698,
    width: 0.95745,
    columns: 15.,
})
.layout(KeyLayout::Mini);

pub const KEY_MINI_LOOP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (754., 266.),
    Picture::Svg(include_str!("../../art/keys/mini-loop.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0305,
    y: 0.04511,
    width: 0.95491,
    columns: 15.,
})
.layout(KeyLayout::Mini);

pub const KEY_MINI_LOW: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (736., 258.),
    Picture::Svg(include_str!("../../art/keys/mini-low.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01087,
    y: 0.03101,
    width: 0.97826,
    columns: 15.,
})
.layout(KeyLayout::Mini);

pub const KEY_MINI_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (744., 267.),
    Picture::Svg(include_str!("../../art/keys/mini-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01613,
    y: 0.04494,
    width: 0.96774,
    columns: 15.,
})
.layout(KeyLayout::Mini);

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

pub const KEY_PAD_COMMAND: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (420., 620.),
    Picture::Svg(include_str!("../../art/keys/pad-command.svg")),
)
.catalogue();

pub const KEY_PAD_GAMEBOARD: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (480., 690.),
    Picture::Svg(include_str!("../../art/keys/pad-gameboard.svg")),
)
.catalogue();

pub const KEY_PAD_ORBWEAVER: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (450., 600.),
    Picture::Svg(include_str!("../../art/keys/pad-orbweaver.svg")),
)
.catalogue();

pub const KEY_PAD_TARTARUS: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (430., 560.),
    Picture::Svg(include_str!("../../art/keys/pad-tartarus.svg")),
)
.catalogue();

pub const KEY_PAD_FIFTEEN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (430., 540.),
    Picture::Svg(include_str!("../../art/keys/pad-fifteen.svg")),
)
.catalogue();

pub const KEY_PAD_TARTARUS_CLASSIC: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (430., 510.),
    Picture::Svg(include_str!("../../art/keys/pad-tartarus-classic.svg")),
)
.catalogue();

pub const KEY_SCREEN75_DIAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (818., 318.),
    Picture::Svg(include_str!("../../art/keys/screen75-dial.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01589,
    y: 0.04403,
    width: 0.96822,
    columns: 16.5,
})
.layout(KeyLayout::Screen75);

pub const KEY_SCREEN75_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (818., 337.),
    Picture::Svg(include_str!("../../art/keys/screen75-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01589,
    y: 0.10089,
    width: 0.96822,
    columns: 16.5,
})
.layout(KeyLayout::Screen75);

pub const KEY_SCREEN75_SIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (830., 323.),
    Picture::Svg(include_str!("../../art/keys/screen75-side.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02048,
    y: 0.04954,
    width: 0.95422,
    columns: 16.5,
})
.layout(KeyLayout::Screen75);

pub const KEY_SCREEN96_BADGE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1020., 328.),
    Picture::Svg(include_str!("../../art/keys/screen96-badge.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01765,
    y: 0.05488,
    width: 0.96471,
    columns: 20.5,
})
.layout(KeyLayout::Screen96);

pub const KEY_SCREEN96_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1078., 328.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/screen96-bank.svg"),
        bank: KeyBank {
            x: 0.01948,
            y: 0.06707,
            width: 0.03989,
            height: 0.12805,
            step: 0.14634,
            labels: &["G1", "G2", "G3", "G4", "G5", "G6"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07421,
    y: 0.06707,
    width: 0.9128,
    columns: 20.5,
})
.layout(KeyLayout::Screen96);

pub const KEY_SCREEN96_DIAL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1012., 328.),
    Picture::Svg(include_str!("../../art/keys/screen96-dial.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01383,
    y: 0.06098,
    width: 0.97233,
    columns: 20.5,
})
.layout(KeyLayout::Screen96);

pub const KEY_SCREEN96_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1006., 315.),
    Picture::Svg(include_str!("../../art/keys/screen96-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01093,
    y: 0.0381,
    width: 0.97813,
    columns: 20.5,
})
.layout(KeyLayout::Screen96);

pub const KEY_SCREEN96_SIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1024., 324.),
    Picture::Svg(include_str!("../../art/keys/screen96-side.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01758,
    y: 0.05247,
    width: 0.96094,
    columns: 20.5,
})
.layout(KeyLayout::Screen96);

pub const KEY_SCREEN96_TOUCH: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1004., 313.),
    Picture::Svg(include_str!("../../art/keys/screen96-touch.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.00996,
    y: 0.03834,
    width: 0.98008,
    columns: 20.5,
})
.layout(KeyLayout::Screen96);

pub const KEY_SCREEN_PAD_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1208., 352.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/screen-pad-bank.svg"),
        bank: KeyBank {
            x: 0.02732,
            y: 0.22159,
            width: 0.0356,
            height: 0.11932,
            step: 0.13636,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07616,
    y: 0.08523,
    width: 0.72517,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_SCREEN_PAD_REST: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1208., 430.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/screen-pad-rest.svg"),
        bank: KeyBank {
            x: 0.02732,
            y: 0.1814,
            width: 0.0356,
            height: 0.09767,
            step: 0.11163,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.07616,
    y: 0.06977,
    width: 0.72517,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_SPACED75_SCREEN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (826., 325.),
    Picture::Svg(include_str!("../../art/keys/spaced75-screen.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02058,
    y: 0.05231,
    width: 0.95884,
    columns: 16.5,
})
.layout(KeyLayout::Spaced75);

pub const KEY_SPACED96_BEVEL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1012., 341.),
    Picture::Svg(include_str!("../../art/keys/spaced96-bevel.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01383,
    y: 0.04399,
    width: 0.97233,
    columns: 20.5,
})
.layout(KeyLayout::Spaced96);

pub const KEY_SPACED96_FRAME: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1006., 318.),
    Picture::Svg(include_str!("../../art/keys/spaced96-frame.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01093,
    y: 0.04403,
    width: 0.97813,
    columns: 20.5,
})
.layout(KeyLayout::Spaced96);

pub const KEY_SPACED96_SIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1026., 318.),
    Picture::Svg(include_str!("../../art/keys/spaced96-side.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02924,
    y: 0.04403,
    width: 0.95906,
    columns: 20.5,
})
.layout(KeyLayout::Spaced96);

pub const KEY_SPLIT75: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (945., 392.),
    Picture::Svg(include_str!("../../art/keys/split75.svg")),
)
.catalogue();

pub const KEY_SPLIT75_WHEEL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (925., 612.),
    Picture::Svg(include_str!("../../art/keys/split75-wheel.svg")),
)
.catalogue();

pub const KEY_TENKEYLESS_BADGE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (896., 309.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-badge.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01116,
    y: 0.0356,
    width: 0.97768,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_BEVEL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (904., 343.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-bevel.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01549,
    y: 0.04373,
    width: 0.96903,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_CHIN: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (902., 356.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-chin.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01441,
    y: 0.03371,
    width: 0.97118,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_CHIN_MAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1354., 362.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-chin-mat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.0096,
    y: 0.03315,
    width: 0.64697,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_FLAT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 306.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-flat.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.02941,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_FRAME: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (900., 316.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-frame.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01333,
    y: 0.04114,
    width: 0.97333,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_MEDIA_LEFT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (910., 362.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-media-left.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01868,
    y: 0.1547,
    width: 0.96264,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_MEDIA_SOFT: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (908., 362.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-media-soft.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01762,
    y: 0.14917,
    width: 0.96476,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_NOTCH: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (974., 460.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-notch.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.06982,
    y: 0.08261,
    width: 0.89938,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_SLIM_RAIL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (894., 333.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-slim-rail.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01007,
    y: 0.1021,
    width: 0.97987,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_SLIM_ROLL: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (898., 356.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-slim-roll.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01225,
    y: 0.15169,
    width: 0.9755,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_STRIP: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (896., 338.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-strip.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.01116,
    y: 0.11243,
    width: 0.97768,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_WIDE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (916., 330.),
    Picture::Svg(include_str!("../../art/keys/tenkeyless-wide.svg")),
)
.catalogue()
.keys(Keys {
    x: 0.02183,
    y: 0.06061,
    width: 0.95633,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_TENKEYLESS_WINGS_BANK: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (1034., 468.),
    Picture::Keyboard {
        shell: include_str!("../../art/keys/tenkeyless-wings-bank.svg"),
        bank: KeyBank {
            x: 0.05126,
            y: 0.18803,
            width: 0.04159,
            height: 0.08974,
            step: 0.10256,
            labels: &["M1", "M2", "M3", "M4", "M5"],
            zone_end: 0.1,
        },
    },
)
.catalogue()
.keys(Keys {
    x: 0.10832,
    y: 0.08547,
    width: 0.8472,
    columns: 18.25,
})
.layout(KeyLayout::Tenkeyless);

pub const KEY_THREE: Artwork = Artwork::new(
    DeviceKind::Keyboard,
    &[],
    (280., 210.),
    Picture::Svg(include_str!("../../art/keys/three.svg")),
)
.catalogue();
