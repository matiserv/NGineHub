//! Autorskie piktogramy okna i zasobnika. Każda integracja ma jeden wzorzec SVG.
//! Ten sam renderer działa w build.rs bez zależności od bibliotek systemowych.

type Color = [u8; 3];

pub const HUB_ICON: &str = include_str!("../../../docs/images/nginehub.svg");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    Pads,
    Rgb,
}

impl Badge {
    /// Ikona marki o danym identyfikatorze integracji.
    pub fn of_brand(id: &str) -> Self {
        match id {
            "steelngine" => Self::Steel,
            "audiongine" => Self::Microphone,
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
            "pads" => Self::Pads,
            "rgbngine" => Self::Rgb,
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
            Self::Pads => 0xff9ecb,
            Self::Rgb => 0x47d7bf,
        }
    }

    /// Wspólne źródło dla paneli, skrótów i zasobnika.
    pub fn svg(self) -> &'static str {
        match self {
            Self::Hub => HUB_ICON,
            Self::Steel => include_str!("../badges/steelngine.svg"),
            Self::Life => include_str!("../badges/lifengine.svg"),
            Self::Hyper => include_str!("../badges/hyperngine.svg"),
            Self::Giga => include_str!("../badges/gigabyte.svg"),
            Self::Gain => include_str!("../badges/gainward.svg"),
            Self::Raze => include_str!("../badges/razer.svg"),
            Self::Nubi => include_str!("../badges/nubi.svg"),
            Self::Dark => include_str!("../badges/dark.svg"),
            Self::Gene => include_str!("../badges/genesis.svg"),
            Self::Asus => include_str!("../badges/asus.svg"),
            Self::Cors => include_str!("../badges/corsair.svg"),
            Self::Lumi => include_str!("../badges/network.svg"),
            Self::Woot => include_str!("../badges/wooting.svg"),
            Self::Qmk => include_str!("../badges/via.svg"),
            Self::Roc => include_str!("../badges/roccat.svg"),
            Self::Endo => include_str!("../badges/endorfy.svg"),
            Self::Cool => include_str!("../badges/coolermaster.svg"),
            Self::Myst => include_str!("../badges/msi.svg"),
            Self::Aim => include_str!("../badges/aim.svg"),
            Self::Pads => include_str!("../badges/pads.svg"),
            Self::Rgb => include_str!("../badges/rgbngine.svg"),
            Self::Microphone => include_str!("../badges/microphone.svg"),
        }
    }

    fn state_svg(self, size: u32, connected: bool, muted: bool) -> std::borrow::Cow<'static, str> {
        let mut svg = std::borrow::Cow::Borrowed(self.svg());
        // Krawędź ma w oryginale 3 jednostki na 192. Na małych ikonach
        // zachowaj przynajmniej 1,25 piksela bez zmiany rozmiaru litery.
        if size < 80 {
            let width = (240. / size as f32).min(16.);
            svg = std::borrow::Cow::Owned(svg.replacen(
                "stroke-width=\"3\"",
                &format!("stroke-width=\"{width}\""),
                1,
            ));
        }
        if !connected {
            svg = std::borrow::Cow::Owned(
                svg.replace("#201311", "#191617")
                    .replace("#a64e2b", "#847775")
                    .replace("#A64E2B", "#847775")
                    .replace("#ff6b2c", "#bdb5b1")
                    .replace("#FF6B2C", "#bdb5b1"),
            );
        }
        if muted {
            // Przy 16 px minus musi pozostać szerszy niż jeden piksel.
            const MUTE: &str = r##"<path d="M132 113h36l17 17v36l-17 17h-36l-17-17v-36Z" fill="#d8243c" stroke="#181213" stroke-width="7"/><path d="M129 148h42" stroke="#fff" stroke-width="15"/>"##;
            let source = svg.to_mut();
            let at = source.rfind("</svg>").expect("badge SVG");
            source.insert_str(at, MUTE);
        }
        svg
    }

    pub fn rgba(self, size: u32, connected: bool, muted: bool) -> Vec<u8> {
        use resvg::{tiny_skia, usvg};
        if size == 0 {
            return Vec::new();
        }
        let svg = self.state_svg(size, connected, muted);
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("badge SVG");
        let scale = size as f32 / tree.size().width();
        let mut pixels = tiny_skia::Pixmap::new(size, size).expect("badge size");
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        // Ikony Windows i zasobnik oczekują kanałów RGB bez premultiplikacji.
        pixels
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect()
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
        _ if charging => [255, 107, 44],
        0..=10 => [255, 98, 89],
        11..=20 => [255, 171, 97],
        _ => [245, 245, 247],
    };
    let surface = [32, 19, 17];
    if digits {
        return number(size, percent, color, surface);
    }
    let top = 0.345 - 0.61 * f32::from(percent) / 100.;
    // Po bokach błyskawicy zostają paski poziomu także przy 16 × 16 px.
    let half_width = if charging { 0.32 } else { 0.27 };
    render(size, |x, y| {
        if rounded(x, y + 0.42, 0.12, 0.06, 0.03) {
            return Some(color);
        }
        let body = |shrink: f32| rounded(x, y - 0.04, half_width - shrink, 0.42 - shrink, 0.08);
        if !body(0.) {
            return None;
        }
        if !body(0.075) {
            return Some(color);
        }
        let filled = body(0.115) && y >= top;
        // Ta sama granica wypełnienia przechodzi przez błyskawicę.
        if charging && bolt(x / 0.8, (y - 0.04) / 0.86) {
            return Some(if filled { surface } else { [255; 3] });
        }
        Some(if filled { color } else { surface })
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
    fn badge_rim_survives_small_sizes_on_both_horizontal_edges() {
        for app in [Hub, Life, Giga, Gain, Raze, Roc] {
            for size in [16, 18, 20, 24, 26, 32, 40, 48, 64] {
                let rgba = app.rgba(size, true, false);
                let rim = |y: u32| {
                    let at = ((y * size + size / 2) * 4) as usize;
                    rgba[at] >= 100 && rgba[at + 3] >= 140
                };
                let edge = size / 5;
                assert!((0..edge).any(rim), "{app:?} top at {size}");
                assert!((size - edge..size).any(rim), "{app:?} bottom at {size}");
            }
        }
    }

    #[test]
    fn charge_level_crosses_the_bolt_at_tray_sizes() {
        for size in [16, 20, 24, 32, 48, 64] {
            let sample = |percent: u8, x: f32, y: f32| {
                let rgba = super::battery(size, percent, true, false);
                let at = |v: f32| (v * size as f32) as usize;
                rgba[(at(y) * size as usize + at(x)) * 4]
            };
            // Jasna i ciemna część pioruna zamieniają się wraz z poziomem.
            assert!(sample(25, 0.5, 0.5) > sample(75, 0.5, 0.5));
            assert!(sample(50, 0.5, 0.42) > sample(50, 0.5, 0.62));
            assert!(sample(25, 0.66, 0.5) < sample(75, 0.66, 0.5));
        }
    }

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
            Hub, Steel, Hyper, Microphone, Life, Giga, Gain, Raze, Gene, Dark, Nubi, Asus, Cors,
            Lumi, Woot, Qmk, Roc, Endo, Cool, Myst, Aim, Rgb,
        ] {
            let offline = app.rgba(16, false, false);
            let active = app.rgba(16, true, false);
            assert_eq!(active.len(), 16 * 16 * 4);
            assert_ne!(active, offline);
            assert!(seen.insert(offline));
            for connected in [true, false] {
                let muted = app.rgba(16, connected, true);
                let pixel = |x: usize, y: usize| &muted[(y * 16 + x) * 4..][..4];
                // Biały minus i czerwone tło są widoczne też po rozłączeniu.
                assert!(pixel(12, 12)[1] > 220, "{app:?}");
                assert!(pixel(12, 11)[0] > 180 && pixel(12, 11)[1] < 100, "{app:?}");
            }
        }
    }
}
