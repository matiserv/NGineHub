//! Autorskie piktogramy okna i zasobnika. Współrzędne liczymy od środka ikony.
//! Ten sam renderer działa w build.rs bez zależności od bibliotek systemowych.

type Color = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    Lumi,
    Woot,
    Qmk,
    Roc,
    Endo,
    Cool,
    Myst,
    Aim,
}

impl Badge {
    /// Ikona marki o danym identyfikatorze integracji.
    pub fn of_brand(id: &str) -> Self {
        match id {
            "steelngine" => Self::Steel,
            "lifengine" => Self::Life,
            "hyperngine" => Self::Hyper,
            "gigabyte" => Self::Giga,
            "gainward" => Self::Gain,
            "razer" => Self::Raze,
            "nubi" => Self::Nubi,
            "dark" => Self::Dark,
            "genesis" => Self::Gene,
            "asus" => Self::Asus,
            "corsair" => Self::Cors,
            "network" => Self::Lumi,
            "wooting" => Self::Woot,
            "via" => Self::Qmk,
            "roccat" => Self::Roc,
            "endorfy" => Self::Endo,
            "coolermaster" => Self::Cool,
            "msi" => Self::Myst,
            "aim" => Self::Aim,
            _ => Self::Hub,
        }
    }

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
            Self::Lumi => 0xffc857,
            Self::Woot => 0xffd23f,
            Self::Qmk => 0x5fb3ff,
            Self::Roc => 0x4fc3dc,
            Self::Endo => 0xe9e4d8,
            Self::Cool => 0xa678f0,
            Self::Myst => 0xff4b4b,
            Self::Aim => 0xb6e35a,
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
            // Żarówka z gwintem.
            Self::Lumi => {
                let d = (x - 16.).abs();
                return d.hypot(y - 12.) < 10.
                    || (d < 5. && (20.0..24.0).contains(&y))
                    || (d < 5. && (25.5..29.5).contains(&y));
            }
            Self::Woot => &[
                (1, 4),
                (8, 4),
                (11, 18),
                (14, 8),
                (18, 8),
                (21, 18),
                (24, 4),
                (31, 4),
                (25, 29),
                (19, 29),
                (16, 18),
                (13, 29),
                (7, 29),
            ],
            // Klawisz z literą Q: ramka, kropka i ogonek.
            Self::Qmk => {
                let radius = (x - 15.).hypot(y - 15.);
                let tail = (x - y).abs() < 4.4 && x > 18. && x + y < 57.;
                return (6.6..13.).contains(&radius) || tail;
            }
            Self::Roc => &[
                (4, 3),
                (29, 3),
                (29, 16),
                (21, 20),
                (30, 29),
                (21, 29),
                (12, 19),
                (12, 14),
                (22, 14),
                (22, 9),
                (11, 9),
                (11, 29),
                (4, 29),
            ],
            Self::Endo => &[
                (4, 3),
                (28, 3),
                (25, 9),
                (11, 9),
                (11, 13),
                (24, 13),
                (22, 19),
                (11, 19),
                (11, 23),
                (28, 23),
                (25, 29),
                (4, 29),
            ],
            // Wentylator: trzy łopatki wokół piasty.
            Self::Cool => {
                let (dx, dy) = (x - 16., y - 16.);
                let radius = dx.hypot(dy);
                let turn = (dy.atan2(dx) + radius * 0.09) / std::f32::consts::TAU * 3.;
                return radius < 3.6 || (radius < 13.6 && turn.rem_euclid(1.) < 0.56);
            }
            Self::Myst => &[
                (2, 29),
                (6, 3),
                (13, 3),
                (16, 14),
                (19, 3),
                (26, 3),
                (30, 29),
                (23, 29),
                (21, 13),
                (18, 25),
                (14, 25),
                (11, 13),
                (9, 29),
            ],
            // Celownik.
            Self::Aim => {
                let (dx, dy) = ((x - 16.).abs(), (y - 16.).abs());
                let radius = dx.hypot(dy);
                let cross = dx.min(dy) < 1.9 && (6.5..14.8).contains(&radius);
                return (8.6..12.2).contains(&radius) || cross || radius < 2.6;
            }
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

/// Bateria urządzenia obok zegara: poziom w obudowie albo same cyfry.
pub fn battery(size: u32, percent: u8, charging: bool, digits: bool) -> Vec<u8> {
    let percent = percent.min(100);
    let color = match percent {
        _ if charging => [98, 214, 138],
        0..=10 => [240, 78, 70],
        11..=20 => [242, 184, 75],
        _ => [238, 241, 247],
    };
    let surface = [23, 25, 30];
    if digits {
        return number(size, percent, color, surface);
    }
    render(size, |x, y| {
        // Błyskawica zasłania środek, więc ładowanie widać także bez koloru.
        if charging {
            let near = |grow: f32| bolt(x / (1. + grow), y / (1. + grow));
            if near(0.) {
                return Some([255; 3]);
            }
            if near(0.45) {
                return Some(surface);
            }
        }
        if rounded(x, y + 0.42, 0.12, 0.06, 0.03) {
            return Some(color);
        }
        let body = |shrink: f32| rounded(x, y - 0.04, 0.27 - shrink, 0.42 - shrink, 0.08);
        if !body(0.) {
            return None;
        }
        if !body(0.075) {
            return Some(color);
        }
        let top = 0.345 - 0.61 * f32::from(percent) / 100.;
        Some(if body(0.115) && y >= top {
            color
        } else {
            surface
        })
    })
}

fn bolt(x: f32, y: f32) -> bool {
    let upper =
        (-0.26..=0.04).contains(&y) && x <= 0.1 - 0.2 * (y + 0.26) && x >= -0.02 - 0.5 * (y + 0.26);
    let lower =
        (-0.04..=0.26).contains(&y) && x >= -0.1 + 0.2 * (0.26 - y) && x <= 0.02 + 0.5 * (0.26 - y);
    upper || lower
}

/// Cyfry z siatki 3 × 5, rozciągnięte na całą ikonę.
fn number(size: u32, percent: u8, color: Color, surface: Color) -> Vec<u8> {
    const DIGITS: [[u8; 5]; 10] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 2, 2, 2],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
    ];
    let text = percent.to_string();
    let columns = text.len() as f32 * 4. - 1.;
    // Trzy cyfry są węższe, jedna nie rozciąga się na całą szerokość.
    let cell = (0.94 / columns.max(7.), 0.86 / 5.);
    render(size, |x, y| {
        let hit = |x: f32, y: f32| {
            let column = x / cell.0 + columns / 2.;
            let row = y / cell.1 + 2.5;
            if column < 0. || column >= columns || !(0. ..5.).contains(&row) {
                return false;
            }
            let (column, row) = (column as usize, row as usize);
            let digit = usize::from(text.as_bytes()[column / 4] - b'0');
            column % 4 < 3 && DIGITS[digit][row] >> (2 - column % 4) & 1 == 1
        };
        if hit(x, y) {
            return Some(color);
        }
        // Ciemna obwódka utrzymuje cyfry na jasnym pasku zadań.
        let edge = 1. / size as f32;
        [(edge, 0.), (-edge, 0.), (0., edge), (0., -edge)]
            .iter()
            .any(|(dx, dy)| hit(x + dx, y + dy))
            .then_some(surface)
    })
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
    fn battery_icons_differ_by_level_and_charging() {
        for digits in [false, true] {
            let icon = |percent, charging| super::battery(16, percent, charging, digits);
            let all = [
                icon(5, false),
                icon(50, false),
                icon(100, false),
                icon(50, true),
            ];
            for (n, one) in all.iter().enumerate() {
                assert_eq!(one.len(), 16 * 16 * 4);
                assert!(all[n + 1..].iter().all(|other| other != one));
            }
        }
    }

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
