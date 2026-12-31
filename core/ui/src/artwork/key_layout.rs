//! Approximate ANSI geometry for passive illustrations. This does not assign
//! key codes, report positions, or permissions to an attached device.
use ngine_core::keys::KEYS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLayout {
    Standard,
    Full,
    Tenkeyless,
    MediaTkl,
    IsoTkl,
    DialTkl,
    /// Full with narrow gaps in the top row, a dial above Backspace and four keys
    /// above the number pad.
    DialFull,
    Mini,
    Compact,
    Compact75,
    Knob65,
    Knob75,
    Spaced75,
    Screen75,
    Eighty,
    Dense,
    Knob96,
    /// Knob96 without the top row of the number pad, where a display or a roller sits.
    Screen96,
    /// Knob96 with four keys above the number pad, as on 1800 boards.
    Spaced96,
    Southpaw,
}

#[derive(Debug)]
pub(crate) struct Cap {
    pub x: f32,
    pub row: u8,
    pub width: f32,
    pub height: f32,
}

impl KeyLayout {
    pub(super) fn rows(self) -> u8 {
        match self {
            Self::Mini | Self::Compact | Self::Knob65 => 5,
            _ => 6,
        }
    }

    pub(super) fn caps(self, columns: f32) -> Vec<Cap> {
        use KeyLayout::*;
        let traditional = matches!(
            self,
            Standard | Full | Tenkeyless | MediaTkl | IsoTkl | DialTkl | DialFull
        );
        let short = self.rows() == 5;
        let pad_left = self == Southpaw;
        let offset = if pad_left { 4.5 } else { 0. };
        let mut caps = Vec::with_capacity(108);
        let mut add = |x: f32, row: u8, width: f32, height: f32| {
            if x + width / 2. <= columns + 0.01 {
                caps.push(Cap {
                    x,
                    row,
                    width,
                    height,
                });
            }
        };
        for key in &KEYS {
            if traditional {
                if self == IsoTkl && matches!(key.hid, 40 | 49 | 225) {
                    continue;
                }
                if self == DialTkl && key.row == 0 && key.hid != 41 {
                    add(key.x - 0.75, 0, key.width, 1.);
                    continue;
                }
                if self == DialFull && key.row == 0 && key.hid != 41 {
                    // The gaps shrink from 1 and 0.5 to 0.25 of a key.
                    let group = f32::from((key.hid - 58) / 4);
                    add(key.x - 0.75 - 0.25 * group, 0, key.width, 1.);
                    continue;
                }
                let height = if matches!(key.hid, 87 | 88) { 2. } else { 1. };
                add(key.x, key.row, key.width, height);
            } else if key.x < 15. && key.row > 0 {
                // Compact boards give the right end of the last two rows to arrows.
                if self != Mini && (key.row == 5 && key.x > 10. || key.hid == 229) {
                    continue;
                }
                add(offset + key.x, key.row - u8::from(short), key.width, 1.);
            }
        }
        if traditional {
            if self == IsoTkl {
                add(14.25, 2, 1.5, 2.);
                add(13.125, 3, 0.75, 1.);
                add(0.625, 4, 1.25, 1.);
                add(1.75, 4, 1., 1.);
            }
            if self == DialFull {
                for x in [19., 20., 21., 22.] {
                    add(x, 0, 1., 1.);
                }
            }
            if !matches!(self, Standard | MediaTkl) {
                for x in [15.75, 16.75, 17.75] {
                    add(x, 0, 1., 1.);
                }
            }
            return caps;
        }
        if self == Eighty {
            // Esc, three groups of four function keys and Mode, with gaps.
            add(0.5, 0, 1., 1.);
            for group in 0..3 {
                for n in 0..4 {
                    add(1.75 + group as f32 * 4.25 + n as f32, 0, 1., 1.);
                }
            }
            add(14.25, 0, 1., 1.);
            for row in 0..3 {
                for x in [15.5, 16.5] {
                    add(x, row, 1., 1.);
                }
            }
            add(13.375, 4, 2.25, 1.);
            add(15.5, 4, 1., 1.);
            for n in 0..3 {
                add(10.625 + 1.25 * n as f32, 5, 1.25, 1.);
                add(14.5 + n as f32, 5, 1., 1.);
            }
            return caps;
        }
        if !short {
            let count = if self == Screen75 { 13 } else { 15 };
            for n in 0..count {
                add(offset + n as f32 + 0.5, 0, 1., 1.);
            }
        }
        if self != Mini {
            let last = if short { 4 } else { 5 };
            add(offset + 13.125, last - 1, 1.75, 1.);
            add(offset + 14.5, last - 1, 1., 1.);
            for n in 10u8..16 {
                add(offset + f32::from(n) + 0.5, last, 1., 1.);
            }
            if matches!(self, Southpaw | Knob96 | Screen96 | Spaced96) {
                for row in 1..4 {
                    add(offset + 15.5, row, 1., 1.);
                }
            }
            if matches!(self, Dense | Knob96 | Screen96 | Spaced96 | Southpaw) {
                let start = if pad_left { 0. } else { columns - 4. };
                for row in 0..6 {
                    for col in 0..4 {
                        let gap = if self == Dense { 0 } else { 1 };
                        let knob = row == 0
                            && ((pad_left && col == 0)
                                || (self == Knob96 && col == 3)
                                || self == Screen96);
                        if knob || (row == 5 && col == gap) || (col == 3 && matches!(row, 3 | 5)) {
                            continue;
                        }
                        let w = if row == 5 && col == 0 { 2. } else { 1. };
                        let h = if col == 3 && matches!(row, 2 | 4) {
                            2.
                        } else {
                            1.
                        };
                        add(start + col as f32 + w / 2., row, w, h);
                    }
                }
            } else {
                let knob = matches!(self, Knob65 | Knob75 | Spaced75 | Screen75);
                let end = last - u8::from(matches!(self, Spaced75 | Knob65));
                for row in u8::from(knob)..end {
                    add(columns - 0.5, row, 1., 1.);
                }
            }
        }
        caps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn faces_fit_the_case_without_overlaps() {
        use KeyLayout::*;
        for (layout, w, h) in [
            (Full, 22.5, 6),
            (Tenkeyless, 18.25, 6),
            (Mini, 15., 5),
            (Compact, 16., 5),
            (Compact75, 16., 6),
            (Knob65, 16.5, 5),
            (Knob75, 16.5, 6),
            (Dense, 19., 6),
            (Knob96, 20.5, 6),
            (Screen96, 20.5, 6),
            (Spaced96, 20.5, 6),
            (Southpaw, 20.5, 6),
            (IsoTkl, 18.25, 6),
            (DialFull, 22.5, 6),
            (DialTkl, 18.25, 6),
            (MediaTkl, 18.25, 6),
            (Spaced75, 16.5, 6),
            (Screen75, 16.5, 6),
            (Eighty, 17., 6),
        ] {
            let caps = layout.caps(w);
            match layout {
                Full => assert_eq!(caps.len(), 104),
                Tenkeyless => assert_eq!(caps.len(), 87),
                DialFull => {
                    // Esc, F1–F12, the dial, three keys and four keys. Measured on photos.
                    let top: Vec<_> = caps.iter().filter(|k| k.row == 0).collect();
                    assert_eq!((caps.len(), top.len()), (108, 20));
                    for x in [0.5, 1.75, 6., 10.25, 13.25, 15.75, 19., 22.] {
                        assert!(top.iter().any(|k| k.x == x), "{x}");
                    }
                    assert!(top.iter().all(|k| (k.x - 14.5).abs() >= 1.));
                }
                Mini => assert_eq!(caps.len(), 61),
                Eighty => {
                    assert_eq!(caps.len(), 84);
                    assert!(caps.iter().any(|k| k.x == 15.5 && k.row == 4));
                }
                Southpaw => assert!(caps.iter().any(|k| k.x < 4. && k.height == 2.)),
                Screen96 => assert!(caps.iter().all(|k| k.row > 0 || k.x < 16.)),
                Spaced96 => {
                    assert_eq!(caps.iter().filter(|k| k.row == 0 && k.x > 16.).count(), 4);
                }
                _ => {}
            }
            for (i, a) in caps.iter().enumerate() {
                assert!(a.x >= a.width / 2. && a.x + a.width / 2. <= w);
                assert!(a.row + a.height as u8 <= h);
                for b in &caps[..i] {
                    assert!(
                        a.row + a.height as u8 <= b.row
                            || b.row + b.height as u8 <= a.row
                            || (a.x - b.x).abs() >= (a.width + b.width) / 2.,
                        "{layout:?}: {a:?} overlaps {b:?}"
                    );
                }
            }
        }
    }
}
