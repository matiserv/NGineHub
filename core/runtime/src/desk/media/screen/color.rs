//! Średnia obszaru w świetle liniowym, jasne partie HDR i zapis do sRGB.
//! Same obliczenia, bez karty graficznej i pulpitu.
use crate::desk::media::{HEIGHT, PIXELS, WIDTH};
use std::ops::Range;
use std::sync::LazyLock;

/// Czwarta składowa jest zawsze zerem i dopełnia piksel do jednego rejestru.
type Light = [f32; 4];

const LUMA: Light = [0.2126, 0.7152, 0.0722, 0.];
/// Od tej jasności (biel SDR = 1) obraz HDR zaczyna się łagodnie zaginać.
/// Biel zwykłego okna traci przez to jeden stopień z 255.
const KNEE: f32 = 0.97;
/// Tyle przedziałów wystarcza, żeby każdy z 256 stopni sRGB wrócił do siebie.
const STEPS: usize = 1 << 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pixels {
    /// Zwykły pulpit, wartości sRGB.
    Bgra8,
    /// scRGB: wartości liniowe, 1,0 to 80 nitów.
    Half,
}

impl Pixels {
    pub fn size(self) -> usize {
        match self {
            Self::Bgra8 => 4,
            Self::Half => 8,
        }
    }
}

/// Obrót pulpitu względem powierzchni, zgodnie z ruchem wskazówek zegara.
/// Windows oddaje obraz zawsze w naturalnym położeniu matrycy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Turn {
    #[default]
    None,
    Right,
    Half,
    Left,
}

impl Turn {
    /// Rozmiar małego obrazu przed obróceniem.
    pub fn target(self) -> (usize, usize) {
        match self {
            Self::None | Self::Half => (WIDTH, HEIGHT),
            Self::Right | Self::Left => (HEIGHT, WIDTH),
        }
    }

    /// Skąd na powierzchni pochodzi punkt pulpitu.
    fn source(self, x: usize, y: usize) -> (usize, usize) {
        match self {
            Self::None => (x, y),
            Self::Right => (y, WIDTH - 1 - x),
            Self::Half => (WIDTH - 1 - x, HEIGHT - 1 - y),
            Self::Left => (HEIGHT - 1 - y, x),
        }
    }
}

struct Tables {
    linear: [f32; 256],
    code: Vec<u8>,
}

/// `powf` dla każdej diody 120 razy na sekundę kosztowałby więcej niż średnia.
static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    linear: std::array::from_fn(|code| {
        let value = code as f32 / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }),
    code: (0..=STEPS)
        .map(|step| {
            let light = step as f32 / STEPS as f32;
            let value = if light <= 0.0031308 {
                light * 12.92
            } else {
                1.055 * light.powf(1. / 2.4) - 0.055
            };
            (value * 255.).round() as u8
        })
        .collect(),
});

impl Tables {
    fn encode(&self, light: f32) -> u8 {
        // `round` bez SSE4.1 jest wywołaniem funkcji, a tu wystarcza obcięcie.
        self.code[(light.clamp(0., 1.) * STEPS as f32 + 0.5) as usize]
    }
}

/// Liczba 16-bitowa. Nieskończoność daje dużą, ale skończoną jasność, a wartość
/// nieokreślona czerń, więc jeden zły piksel nie psuje całej średniej.
#[inline(always)]
fn half(bits: u16) -> f32 {
    let size = u32::from(bits & 0x7fff);
    let size = if size > 0x7c00 { 0 } else { size };
    // Wykładnik f32 zaczyna się o 112 dalej. Mnożenie obejmuje też liczby
    // zdenormalizowane, czyli najciemniejsze.
    let value = f32::from_bits(size << 13) * f32::from_bits(0x7780_0000);
    f32::from_bits(value.to_bits() | u32::from(bits & 0x8000) << 16)
}

fn luma(color: Light) -> f32 {
    color
        .iter()
        .zip(LUMA)
        .map(|(value, part)| value * part)
        .sum()
}

fn from_bgra8(pixel: &[u8; 4], tables: &Tables) -> Light {
    let light = |i: usize| tables.linear[usize::from(pixel[i])];
    [light(2), light(1), light(0), 0.]
}

#[inline(always)]
fn from_half(pixel: &[u8; 8]) -> Light {
    let light = |i: usize| half(u16::from_le_bytes([pixel[i], pixel[i + 1]]));
    [light(0), light(2), light(4), 0.]
}

/// Barwy spoza sRGB mają ujemne składowe. Samo ich ucięcie rozjaśnia obraz,
/// więc przywracamy poprzednią jasność.
fn into_gamut(color: Light) -> Light {
    if color.iter().all(|value| *value >= 0.) {
        return color;
    }
    let inside = color.map(|value| value.max(0.));
    let (wanted, got) = (luma(color).max(0.), luma(inside));
    if got > wanted {
        inside.map(|value| value * wanted / got)
    } else {
        inside
    }
}

/// Jasne partie zbliżają się do pełnej jasności, ale jej nie przekraczają.
/// Wspólny mnożnik składowych zachowuje barwę, której ucięcie by nie zachowało.
fn roll_off(color: Light) -> Light {
    let top = color.into_iter().fold(0., f32::max);
    if top <= KNEE {
        return color;
    }
    let room = 1. - KNEE;
    let shown = 1. - room * (-(top - KNEE) / room).exp();
    color.map(|value| value * shown / top)
}

/// Piksele źródła, z których powstaje jeden punkt, i ich udziały.
struct Span {
    from: Range<usize>,
    shares: Vec<f32>,
}

fn spans(from: usize, to: usize) -> Vec<Span> {
    (0..to)
        .map(|i| {
            // W jednostkach 1/to piksela wszystkie granice są całkowite.
            let (start, end) = (i * from, (i + 1) * from);
            let range = start / to..end.div_ceil(to);
            let share = |x: usize| end.min((x + 1) * to) - start.max(x * to);
            Span {
                shares: range
                    .clone()
                    .map(|x| share(x) as f32 / from as f32)
                    .collect(),
                from: range,
            }
        })
        .collect()
}

fn add(sum: &mut Light, color: Light, share: f32) {
    // Zwykła pętla po czterech składowych: `from_fn` przy `opt-level = "s"`
    // zostaje osobną funkcją i liczy dwa razy dłużej.
    for (sum, value) in sum.iter_mut().zip(&color) {
        *sum += value * share;
    }
}

/// Zwęża wiersz źródła do szerokości klatki.
fn narrow<const N: usize>(
    row: &[u8],
    columns: &[Span],
    out: &mut [Light],
    light: impl Fn(&[u8; N]) -> Light,
) {
    let (pixels, _) = row.as_chunks::<N>();
    for (out, span) in out.iter_mut().zip(columns) {
        let mut sum = Light::default();
        for (pixel, share) in pixels[span.from.clone()].iter().zip(&span.shares) {
            add(&mut sum, light(pixel), *share);
        }
        *out = sum;
    }
}

/// Zmniejsza obraz o stałym rozmiarze i układzie do klatki 64 × 36.
pub(super) struct Reducer {
    pixels: Pixels,
    turn: Turn,
    width: usize,
    columns: Vec<Span>,
    rows: Vec<Span>,
    /// Wiersze źródła po zwężeniu, a potem gotowy mały obraz.
    narrow: Vec<Light>,
    small: Vec<Light>,
}

impl Reducer {
    pub fn new(pixels: Pixels, width: usize, height: usize, turn: Turn) -> Self {
        let (columns, rows) = turn.target();
        Self {
            pixels,
            turn,
            width,
            columns: spans(width, columns),
            rows: spans(height, rows),
            narrow: vec![Light::default(); columns * height],
            small: vec![Light::default(); columns * rows],
        }
    }

    /// `white` to biel SDR w jednostkach scRGB. Dotyczy tylko `Pixels::Half`.
    pub fn run(&mut self, bytes: &[u8], pitch: usize, white: f32) -> Vec<u8> {
        let tables = &*TABLES;
        let columns = self.columns.len();
        let rows = bytes.chunks(pitch);
        for (row, out) in rows.zip(self.narrow.chunks_exact_mut(columns)) {
            let row = &row[..self.width * self.pixels.size()];
            match self.pixels {
                Pixels::Bgra8 => {
                    narrow(row, &self.columns, out, |pixel| from_bgra8(pixel, tables));
                }
                Pixels::Half => narrow(row, &self.columns, out, from_half),
            }
        }
        for (out, span) in self.small.chunks_exact_mut(columns).zip(&self.rows) {
            out.fill(Light::default());
            for (y, share) in span.from.clone().zip(&span.shares) {
                for (out, color) in out.iter_mut().zip(&self.narrow[y * columns..]) {
                    add(out, *color, *share);
                }
            }
        }
        let mut rgba = vec![255; PIXELS];
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (column, row) = self.turn.source(i % WIDTH, i / WIDTH);
            let mut light = self.small[row * columns + column];
            if self.pixels == Pixels::Half {
                light = roll_off(into_gamut(light.map(|value| value / white)));
            }
            *pixel = [
                tables.encode(light[0]),
                tables.encode(light[1]),
                tables.encode(light[2]),
                255,
            ];
        }
        rgba
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Odwrotność `half` dla wartości, których używają testy.
    pub fn to_half(value: f32) -> [u8; 2] {
        let nearest = (0..0x7c00u16)
            .min_by(|a, b| {
                let far = |bits| (half(bits) - value.abs()).abs();
                far(*a).total_cmp(&far(*b))
            })
            .unwrap();
        let sign = if value < 0. { 0x8000 } else { 0 };
        (nearest | sign).to_le_bytes()
    }

    pub fn half_pixel(color: [f32; 3]) -> Vec<u8> {
        let mut bytes: Vec<u8> = color.into_iter().flat_map(to_half).collect();
        bytes.extend(to_half(1.));
        bytes
    }

    fn solid(pixels: Pixels, pixel: &[u8], white: f32) -> [u8; 3] {
        let (w, h) = (80, 45);
        let bytes = pixel.repeat(w * h);
        let out = Reducer::new(pixels, w, h, Turn::None).run(&bytes, w * pixels.size(), white);
        assert_eq!(out.len(), PIXELS);
        assert!(
            out.as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel == &out[..4])
        );
        [out[0], out[1], out[2]]
    }

    fn hdr(color: [f32; 3], white: f32) -> [u8; 3] {
        solid(Pixels::Half, &half_pixel(color), white)
    }

    pub fn linear(code: u8) -> f32 {
        TABLES.linear[usize::from(code)]
    }

    #[test]
    fn every_srgb_level_survives_the_round_trip_through_linear_light() {
        for code in 0..=255 {
            assert_eq!(TABLES.encode(linear(code)), code);
        }
        assert_eq!(solid(Pixels::Bgra8, &[3, 128, 250, 0], 1.), [250, 128, 3]);
    }

    #[test]
    fn half_floats_cover_dark_negative_and_broken_values() {
        for (bits, value) in [
            (0x0000, 0.),
            (0x0001, 2f32.powi(-24)),
            (0x3800, 0.5),
            (0x3c00, 1.),
            (0xc000, -2.),
            (0x7bff, 65504.),
            (0x7c00, 65536.),
            (0x7e00, 0.),
        ] {
            assert_eq!(half(bits), value, "{bits:04x}");
        }
    }

    #[test]
    fn spans_share_every_source_pixel_fairly() {
        for (from, to) in [(80, 64), (45, 36), (120, 64), (67, 36), (64, 64), (20, 64)] {
            let spans = spans(from, to);
            let mut used = vec![0.; from];
            for span in &spans {
                assert_eq!(span.from.len(), span.shares.len());
                assert!((span.shares.iter().sum::<f32>() - 1.).abs() < 1e-5);
                for (x, share) in span.from.clone().zip(&span.shares) {
                    assert!(*share > 0.);
                    used[x] += share;
                }
            }
            let fair = to as f32 / from as f32;
            assert!(used.iter().all(|used| (used - fair).abs() < 1e-4));
        }
    }

    #[test]
    fn fine_black_and_white_detail_averages_as_light_and_not_as_numbers() {
        let (w, h) = (128, 72);
        let bytes: Vec<u8> = (0..w * h)
            .flat_map(|i| [if (i % w + i / w) % 2 == 0 { 0 } else { 255 }; 4])
            .collect();
        let out = Reducer::new(Pixels::Bgra8, w, h, Turn::None).run(&bytes, w * 4, 1.);
        // Połowa światła to 188, a średnia z samych liczb dałaby 128.
        assert!(
            out.as_chunks()
                .0
                .iter()
                .all(|pixel| *pixel == [188, 188, 188, 255])
        );
    }

    #[test]
    fn row_padding_is_not_part_of_the_picture() {
        let (w, h, pitch) = (80, 45, 80 * 4 + 64);
        let mut bytes = vec![255; pitch * h];
        for row in bytes.chunks_exact_mut(pitch) {
            row[..w * 4].fill(40);
        }
        // Ostatni wiersz w pamięci karty nie musi mieć dopełnienia.
        bytes.truncate(pitch * (h - 1) + w * 4);
        let out = Reducer::new(Pixels::Bgra8, w, h, Turn::None).run(&bytes, pitch, 1.);
        assert!(
            out.as_chunks()
                .0
                .iter()
                .all(|pixel| *pixel == [40, 40, 40, 255])
        );
    }

    #[test]
    fn an_sdr_window_keeps_its_colours_when_hdr_is_on() {
        for white in [1., 2.5, 6.] {
            for color in [
                [0, 0, 0],
                [1, 2, 3],
                [12, 40, 90],
                [200, 30, 128],
                [240, 240, 240],
            ] {
                let shown = hdr(color.map(|code| linear(code) * white), white);
                for (shown, wanted) in shown.into_iter().zip(color) {
                    assert!(shown.abs_diff(wanted) <= 1, "{color:?} at {white}: {shown}");
                }
            }
            let [r, g, b] = hdr([white; 3], white);
            assert!(r == g && g == b && r >= 254, "{r}");
        }
    }

    #[test]
    fn highlights_rise_smoothly_and_keep_their_hue() {
        let mut last = 0.;
        for step in 0..400 {
            let level = step as f32 * 0.02;
            let [r, g, b, _] = roll_off([level, level * 0.5, level * 0.25, 0.]);
            assert!(r >= last && r <= 1. && r - last <= 0.0201, "{level}");
            assert!((g - r * 0.5).abs() < 1e-5 && (b - r * 0.25).abs() < 1e-5);
            last = r;
        }
        assert!(last > 0.99);
        // Ucięcie każdej składowej z osobna zmieniłoby pomarańczowy w biel.
        let [r, g, b] = hdr([12., 6., 1.5], 1.);
        assert!(r == 255 && (185..=190).contains(&g) && (97..=101).contains(&b));
    }

    #[test]
    fn a_dark_hdr_scene_stays_dark() {
        // 0,5 nita przy bieli 240 nitów.
        let [r, ..] = hdr([0.5 / 80.; 3], 240. / 80.);
        assert_eq!(r, 7);
        assert_eq!(hdr([0.; 3], 3.), [0; 3]);
    }

    #[test]
    fn colours_outside_srgb_lose_saturation_and_not_brightness() {
        let green = [-0.22, 1.04, -0.08, 0.];
        let inside = into_gamut(green);
        assert!(inside.iter().all(|value| *value >= 0.));
        assert!((luma(inside) - luma(green)).abs() < 1e-5);
        assert_eq!(into_gamut([0.1, 0.2, 0.3, 0.]), [0.1, 0.2, 0.3, 0.]);
        assert_eq!(into_gamut([-1., 0., 0.1, 0.]), [0.; 4]);
    }

    /// Każdy róg pulpitu ma inny kolor. Powierzchnię składamy wzorem
    /// z przykładu Microsoftu, czyli z położenia fragmentu na pulpicie.
    #[test]
    fn a_turned_monitor_is_shown_the_way_it_hangs() {
        let corner = |x: usize, y: usize, w: usize, h: usize| match (x < w / 2, y < h / 2) {
            (true, true) => [0, 0, 255, 255],
            (false, true) => [0, 255, 0, 255],
            (true, false) => [255, 0, 0, 255],
            (false, false) => [255; 4],
        };
        let (sw, sh) = (160, 90);
        for turn in [Turn::None, Turn::Right, Turn::Half, Turn::Left] {
            let mut bytes = Vec::new();
            for sy in 0..sh {
                for sx in 0..sw {
                    let (x, y, w, h) = match turn {
                        Turn::None => (sx, sy, sw, sh),
                        Turn::Right => (sh - 1 - sy, sx, sh, sw),
                        Turn::Half => (sw - 1 - sx, sh - 1 - sy, sw, sh),
                        Turn::Left => (sy, sw - 1 - sx, sh, sw),
                    };
                    bytes.extend(corner(x, y, w, h));
                }
            }
            let out = Reducer::new(Pixels::Bgra8, sw, sh, turn).run(&bytes, sw * 4, 1.);
            let at = |x: usize, y: usize| &out[(y * WIDTH + x) * 4..][..3];
            let (right, bottom) = (WIDTH - 1, HEIGHT - 1);
            assert_eq!(at(0, 0), [255, 0, 0], "{turn:?}");
            assert_eq!(at(right, 0), [0, 255, 0], "{turn:?}");
            assert_eq!(at(0, bottom), [0, 0, 255], "{turn:?}");
            assert_eq!(at(right, bottom), [255; 3], "{turn:?}");
        }
    }
}
