//! Autorskie piktogramy okna i zasobnika. Współrzędne liczymy od środka ikony.
//! Ten sam renderer działa w build.rs bez zależności od bibliotek systemowych.

type Color = [u8; 3];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Hub,
    Steel,
    Hyper,
    Microphone,
    Life,
    Giga,
    Gain,
    Raze,
    Gene,
    Dark,
    Nubi,
    Asus,
    Cors,
}

impl Badge {
    pub const fn accent(self) -> u32 {
        match self {
            Self::Hub => 0xff6b2c,
            Self::Steel => 0xff783e,
            Self::Hyper | Self::Microphone => 0xf45878,
            Self::Life => 0x48c4f4,
            Self::Giga => 0x9b94ff,
            Self::Gain => 0x6fd59c,
            Self::Raze => 0x62d84e,
            Self::Gene => 0xf04438,
            Self::Dark => 0xe3b64b,
            Self::Nubi => 0x3fd0c2,
            Self::Asus => 0xe05adf,
            Self::Cors => 0xf2e14c,
        }
    }

    pub fn rgba(self, size: u32, connected: bool, muted: bool) -> Vec<u8> {
        let [_, r, g, b] = self.accent().to_be_bytes();
        let accent = if connected {
            [r, g, b]
        } else {
            [112, 121, 135]
        };
        let highlight = accent.map(|c| c + (255 - c) / 2);
        let shade = accent.map(|c| (c as u16 * 3 / 4) as u8);
        let surface = [23, 25, 30];
        render(size, |x, y| {
            if muted {
                let badge = (x - 0.275).hypot(y - 0.275);
                if badge <= 0.215 {
                    return Some(if (x - 0.275).abs() <= 0.13 && (y - 0.275).abs() <= 0.045 {
                        [255; 3]
                    } else {
                        [218, 26, 53]
                    });
                }
                if badge < 0.255 {
                    return Some(surface);
                }
            }
            if self == Self::Hub {
                if !rounded(x, y, 0.48, 0.48, 0.16) {
                    return None;
                }
                return Some(
                    if !rounded(x.abs() - 0.16, y.abs() - 0.16, 0.125, 0.125, 0.04) {
                        surface
                    } else if x > 0.0 && y < 0.0 {
                        accent
                    } else {
                        [238, 241, 247]
                    },
                );
            }

            // Wszystkie monogramy powstały na siatce 32 × 32. Cienki obrys
            // oddziela jasne fragmenty od białego paska zadań.
            let (u, v) = ((x + 0.5) * 32., (y + 0.5) * 32.);
            if self.contains(u, v) {
                return Some(if self == Self::Microphone && v > 18. {
                    [224, 229, 239]
                } else if v + 0.38 * u < 13. {
                    highlight
                } else if v + 0.55 * u > 32. {
                    shade
                } else {
                    accent
                });
            }
            let d = if size < 32 { 1.15 } else { 0.8 };
            (self.contains(u - d, v)
                || self.contains(u + d, v)
                || self.contains(u, v - d)
                || self.contains(u, v + d))
            .then_some(surface)
        })
    }

    fn contains(self, x: f32, y: f32) -> bool {
        let path: &[(u8, u8)] = match self {
            Self::Hub => return false,
            Self::Steel => &[
                (30, 3),
                (24, 9),
                (10, 9),
                (10, 13),
                (23, 13),
                (28, 18),
                (28, 23),
                (22, 29),
                (2, 29),
                (8, 23),
                (21, 23),
                (21, 19),
                (9, 19),
                (3, 13),
                (3, 9),
                (9, 3),
            ],
            Self::Hyper => &[
                (8, 3),
                (15, 3),
                (13, 13),
                (21, 13),
                (23, 3),
                (30, 3),
                (24, 29),
                (17, 29),
                (19, 19),
                (11, 19),
                (9, 29),
                (2, 29),
            ],
            Self::Microphone => {
                let x = (x - 16.).abs();
                let arc = x.hypot((y - 13.).max(0.));
                return rounded(x, y - 10., 4.7, 8.1, 4.7)
                    || (y >= 11. && (7.4..10.9).contains(&arc))
                    || (x < 1.9 && (22.0..28.0).contains(&y))
                    || (x < 6.5 && (26.5..30.0).contains(&y));
            }
            Self::Life => {
                if (x - 21.).hypot(y - 15.) < 3.9 {
                    return true;
                }
                &[
                    (5, 3),
                    (12, 3),
                    (12, 19),
                    (15, 22),
                    (29, 22),
                    (29, 29),
                    (12, 29),
                    (5, 22),
                ]
            }
            Self::Giga => &[
                (29, 3),
                (29, 9),
                (12, 9),
                (9, 12),
                (9, 21),
                (11, 23),
                (22, 23),
                (22, 19),
                (15, 19),
                (15, 13),
                (29, 13),
                (29, 29),
                (8, 29),
                (2, 23),
                (2, 10),
                (9, 3),
            ],
            Self::Gain => &[
                (30, 4),
                (25, 10),
                (14, 10),
                (9, 16),
                (12, 23),
                (19, 23),
                (21, 19),
                (14, 19),
                (18, 14),
                (30, 14),
                (23, 29),
                (8, 29),
                (2, 16),
                (11, 4),
            ],
            Self::Raze => &[
                (4, 3),
                (24, 3),
                (29, 8),
                (29, 14),
                (22, 20),
                (30, 29),
                (21, 29),
                (13, 18),
                (13, 15),
                (21, 15),
                (22, 14),
                (22, 10),
                (21, 9),
                (11, 9),
                (11, 25),
                (4, 30),
            ],
            Self::Gene => {
                // Okrągłe G odróżnia znak od kanciastych GigaNgine i GainNgnie.
                let radius = (x - 16.).hypot(y - 16.);
                let opening = x > 16. && (9.5..15.).contains(&y);
                let bar = (16.0..29.0).contains(&x) && (15.0..20.5).contains(&y);
                return ((7.0..13.2).contains(&radius) && !opening) || bar;
            }
            // Powrót do pierwszego punktu łączy obrys z otworem litery D.
            Self::Dark => &[
                (4, 3),
                (18, 3),
                (29, 12),
                (29, 20),
                (18, 29),
                (4, 29),
                (4, 3),
                (11, 10),
                (11, 22),
                (16, 22),
                (22, 18),
                (22, 14),
                (16, 10),
                (11, 10),
            ],
            Self::Nubi => &[
                (3, 29),
                (3, 3),
                (10, 3),
                (22, 18),
                (22, 3),
                (29, 3),
                (29, 29),
                (22, 29),
                (10, 14),
                (10, 29),
            ],
            Self::Asus => &[
                (2, 29),
                (12, 3),
                (20, 3),
                (30, 29),
                (22, 29),
                (20, 23),
                (12, 23),
                (14, 17),
                (18, 17),
                (16, 11),
                (10, 29),
            ],
            // Ścięte końce odróżniają literę C od G z GainNgnie.
            Self::Cors => &[
                (29, 3),
                (24, 10),
                (13, 10),
                (9, 14),
                (9, 18),
                (13, 22),
                (24, 22),
                (29, 29),
                (10, 29),
                (2, 21),
                (2, 11),
                (10, 3),
            ],
        };
        // Przecięcia poziomej półprostej z obrysem znaku.
        let (mut a, mut b) = path[path.len() - 1];
        let mut inside = false;
        for &(c, d) in path {
            if (b as f32 > y) != (d as f32 > y) {
                let t = (y - b as f32) / (d as f32 - b as f32);
                if x < a as f32 + t * (c as f32 - a as f32) {
                    inside = !inside;
                }
            }
            (a, b) = (c, d);
        }
        inside
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> bool {
    let edge = |d: f32, half: f32| (d.abs() - half + radius).max(0.0);
    edge(x, w).hypot(edge(y, h)) <= radius
}

fn render(size: u32, paint: impl Fn(f32, f32) -> Option<Color>) -> Vec<u8> {
    let mut image = Vec::with_capacity((size * size * 4) as usize);
    let at = |p: u32, s: u32| (p as f32 + (s as f32 + 0.5) / 4.0) / size as f32 - 0.5;
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut hits) = ([0u32; 3], 0);
            for sample in 0..16 {
                if let Some(color) = paint(at(x, sample % 4), at(y, sample / 4)) {
                    hits += 1;
                    for (total, part) in sum.iter_mut().zip(color) {
                        *total += u32::from(part);
                    }
                }
            }
            image.extend(sum.map(|value| (value / hits.max(1)) as u8));
            image.push((hits * 255 / 16) as u8);
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::Badge::*;

    #[test]
    fn small_icons_remain_distinct_without_color_and_show_mute() {
        let mut seen = std::collections::HashSet::new();
        for app in [
            Steel, Hyper, Microphone, Life, Giga, Gain, Raze, Gene, Dark, Nubi, Asus, Cors,
        ] {
            let offline = app.rgba(16, false, false);
            let active = app.rgba(16, true, false);
            assert_eq!(active.len(), 16 * 16 * 4);
            assert_ne!(active, offline);
            assert!(seen.insert(offline));
            assert_ne!(active, app.rgba(16, true, true));
        }
    }
}
