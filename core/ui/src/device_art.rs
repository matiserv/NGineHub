//! Ilustracje stanowiska. Jeden canvas na urządzenie, bez tekstur i osobnych
//! elementów interfejsu dla klawiszy, diod czy łopatek wentylatora.
use gpui::{
    AnyElement, Bounds, IntoElement, PathBuilder, Pixels, Point, Styled, Window, canvas, fill,
    linear_color_stop, linear_gradient, point, px, rgb, size,
};
use ngine_core::layout::Element;
use std::f32::consts::TAU;

const BLACK: u32 = 0x090c10;
const GLASS: u32 = 0x151a21;
const BODY: u32 = 0x242b34;
const STEEL: u32 = 0x414c5b;
const EDGE: u32 = 0x606d7e;
const SILVER: u32 = 0xa2afbf;
const GOLD: u32 = 0xc4985a;

/// Ilustracja bez podpisu i bez własnego obszaru interakcji. Kolor w formacie RRGGBB.
pub fn device(element: Element, width: f32, height: f32, accent: u32) -> AnyElement {
    illuminated(element, width, height, accent, None, None)
}

pub(crate) type KeyGrid = [[u32; 22]; 6];

pub(crate) fn illuminated(
    element: Element,
    width: f32,
    height: f32,
    accent: u32,
    keys: Option<Box<KeyGrid>>,
    strip: Option<[u32; 24]>,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let (w, h) = dimensions(element);
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            // Strefy liniowe biegną wzdłuż dłuższej osi, jak w Layout::strip.
            let transpose = (element == Element::Strip && height > width)
                || (element == Element::Ram && width > height);
            let (mut sx, mut sy) = if transpose {
                (height / w, width / h)
            } else {
                (width / w, height / h)
            };
            let scale = sx.min(sy);
            if scale <= 0.0 || !scale.is_finite() {
                return;
            }
            let mut origin = bounds.origin;
            if element == Element::Wheel {
                sx = scale;
                sy = scale;
                origin.x += px((width - w * scale) / 2.0);
                origin.y += px((height - h * scale) / 2.0);
            }
            let mut art = Art {
                window,
                origin,
                sx,
                sy,
                transpose,
                scale,
                led: accent & 0xffffff,
                keys: keys.as_deref(),
                strip: strip.as_ref(),
            };
            match element {
                Element::Keyboard => art.keyboard(),
                Element::Mouse => art.mouse(),
                Element::Mousepad => art.mousepad(),
                Element::Headset => art.headset(),
                Element::Microphone => art.microphone(),
                Element::Monitor => art.monitor(),
                Element::Case => art.case(),
                Element::Motherboard => art.motherboard(),
                Element::Gpu => art.gpu(),
                Element::Ram => art.ram(),
                Element::Fan => art.fan(),
                Element::Strip => art.strip(),
                Element::Speakers => art.speakers(),
                Element::Wheel => art.wheel(),
            }
        },
    )
    .w(px(width.max(0.0)))
    .h(px(height.max(0.0)))
    .flex_none()
    .into_any_element()
}

// Wymiary rysunków w lokalnych współrzędnych przed dopasowaniem do stanowiska.
pub(crate) fn dimensions(element: Element) -> (f32, f32) {
    match element {
        Element::Keyboard => (220.0, 50.0),
        Element::Mouse => (30.0, 50.0),
        Element::Mousepad => (340.0, 100.0),
        Element::Headset => (60.0, 70.0),
        Element::Microphone => (30.0, 60.0),
        Element::Monitor => (200.0, 100.0),
        Element::Case => (120.0, 220.0),
        Element::Motherboard => (80.0, 80.0),
        Element::Gpu => (90.0, 30.0),
        Element::Ram => (15.0, 60.0),
        Element::Fan => (30.0, 30.0),
        Element::Strip => (240.0, 10.0),
        Element::Speakers => (40.0, 60.0),
        Element::Wheel => (80.0, 80.0),
    }
}

struct Art<'a> {
    window: &'a mut Window,
    origin: Point<Pixels>,
    sx: f32,
    sy: f32,
    transpose: bool,
    scale: f32,
    led: u32,
    keys: Option<&'a KeyGrid>,
    strip: Option<&'a [u32; 24]>,
}

type Rect = [f32; 4]; // x, y, szerokość, wysokość

impl Art<'_> {
    fn project(&self, x: f32, y: f32) -> (Pixels, Pixels) {
        let (x, y) = (px(x * self.sx), px(y * self.sy));
        if self.transpose { (y, x) } else { (x, y) }
    }

    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        let (dx, dy) = self.project(x, y);
        point(self.origin.x + dx, self.origin.y + dy)
    }

    fn bounds(&self, [x, y, w, h]: Rect) -> Bounds<Pixels> {
        let (width, height) = self.project(w, h);
        Bounds::new(self.at(x, y), size(width, height))
    }

    fn rect(&mut self, area: Rect, radius: f32, color: u32) {
        let shape = fill(self.bounds(area), rgb(color)).corner_radii(px(radius * self.scale));
        self.window.paint_quad(shape);
    }

    fn panel(&mut self, area: Rect, radius: f32, top: u32, bottom: u32, rim: u32) {
        let gradient = linear_gradient(
            150.0,
            linear_color_stop(rgb(top), 0.0),
            linear_color_stop(rgb(bottom), 1.0),
        );
        let shape = fill(self.bounds(area), gradient)
            .corner_radii(px(radius * self.scale))
            .border_color(rgb(rim))
            .border_widths(px(self.scale.clamp(0.6, 1.25)));
        self.window.paint_quad(shape);
    }

    fn disc(&mut self, x: f32, y: f32, r: f32, color: u32) {
        let center = self.at(x, y);
        let radius = px(r * self.scale);
        let origin = point(center.x - radius, center.y - radius);
        let bounds = Bounds::new(origin, size(radius * 2.0, radius * 2.0));
        self.window
            .paint_quad(fill(bounds, rgb(color)).corner_radii(radius));
    }

    fn path(&mut self, path: PathBuilder, color: u32) {
        if let Ok(path) = path.build() {
            self.window.paint_path(path, rgb(color));
        }
    }

    fn line(&mut self, points: &[(f32, f32)], width: f32, color: u32) {
        let mut path = PathBuilder::stroke(px((width * self.scale).max(0.65)));
        path.move_to(self.at(points[0].0, points[0].1));
        for &(x, y) in &points[1..] {
            path.line_to(self.at(x, y));
        }
        self.path(path, color);
    }

    fn polygon(&mut self, points: &[(f32, f32)], color: u32) {
        let mut path = PathBuilder::fill();
        path.move_to(self.at(points[0].0, points[0].1));
        for &(x, y) in &points[1..] {
            path.line_to(self.at(x, y));
        }
        path.close();
        self.path(path, color);
    }

    /// Odbicie światła LED w ciemnym materiale, bez kosztownego rozmycia.
    fn tint(&self, percent: u32) -> u32 {
        let channel = |shift: u32| {
            let base = (GLASS >> shift) & 255;
            let led = (self.led >> shift) & 255;
            ((base * (100 - percent) + led * percent) / 100) << shift
        };
        channel(16) | channel(8) | channel(0)
    }

    fn keyboard(&mut self) {
        self.panel([0.0, 0.0, 220.0, 50.0], 5.0, STEEL, GLASS, EDGE);
        self.rect([2.0, 2.0, 216.0, 45.0], 3.0, BLACK);
        self.rect([9.0, 47.0, 202.0, 1.5], 0.75, self.led);
        if self.scale < 0.4 {
            for row in 0..3 {
                for col in 0..12 {
                    let color = self.keys.map_or_else(
                        || if row == 0 && col == 0 { self.led } else { EDGE },
                        |keys| keys[row * 2][col * 21 / 11],
                    );
                    self.rect(
                        [5.0 + col as f32 * 17.7, 5.0 + row as f32 * 14.0, 13.0, 10.0],
                        2.0,
                        color,
                    );
                }
            }
            return;
        }
        // Główny blok, nawigacja i blok numeryczny. Szerokości w jednostkach klawisza.
        for row in 0..6 {
            let y = 4.0 + 7.0 * row as f32;
            let (first, count, last) = match row {
                0 => (1.0, 13, 1.0),
                1 => (1.0, 12, 2.0),
                2 => (1.5, 12, 1.5),
                3 => (1.75, 11, 2.25),
                4 => (2.25, 10, 2.75),
                _ => (0.0, 0, 0.0),
            };
            if row == 5 {
                for (x, span) in [
                    (0.0, 1.5),
                    (1.5, 1.25),
                    (2.75, 1.25),
                    (4.0, 6.0),
                    (10.0, 1.25),
                    (11.25, 1.25),
                    (12.5, 1.25),
                    (13.75, 1.25),
                ] {
                    self.key(4.0 + x * 9.5, y, span, span == 6.0);
                }
            } else {
                self.key(4.0, y, first, row == 0);
                for i in 0..count {
                    let x = 4.0 + (first + i as f32) * 9.5;
                    self.key(x, y, 1.0, matches!((row, i), (2, 1) | (3, 0..=2)));
                }
                self.key(4.0 + (15.0 - last) * 9.5, y, last, row == 3);
            }
            for col in 0..3 {
                if row < 3 || row == 5 || (row == 4 && col == 1) {
                    self.key(149.0 + col as f32 * 9.5, y, 1.0, row >= 4);
                }
            }
            for col in 0..4 {
                if row > 0 {
                    self.key(179.0 + col as f32 * 9.5, y, 1.0, false);
                }
            }
        }
        self.panel([180.0, 4.0, 23.0, 5.0], 1.5, BODY, BLACK, STEEL);
        self.rect([183.0, 6.0, 12.0, 1.5], 0.6, self.led);
        self.rect([206.0, 4.0, 9.0, 5.0], 2.0, EDGE);
    }

    fn key(&mut self, x: f32, y: f32, span: f32, lit: bool) {
        let w = span * 9.5 - 1.3;
        let color = if let Some(keys) = self.keys {
            let col = (((x + w / 2.) / 10.) as usize).min(21);
            let row = (((y - 4.) / 7.) as usize).min(5);
            keys[row][col]
        } else if lit {
            self.tint(65)
        } else {
            STEEL
        };
        self.rect([x, y, w, 5.6], 1.25, color);
        if self.scale > 0.73 {
            self.rect(
                [x + 1.7, y + 1.2, (w - 3.4).min(3.0), 1.4],
                0.5,
                if lit { self.led } else { self.tint(45) },
            );
        }
    }

    fn mouse(&mut self) {
        self.panel([1.0, 0.5, 28.0, 49.0], 13.5, STEEL, BLACK, EDGE);
        self.rect([3.0, 20.0, 24.0, 27.0], 12.0, self.led);
        self.panel([2.5, 16.0, 25.0, 29.0], 11.0, STEEL, BODY, BODY);
        self.rect([14.2, 1.0, 1.6, 15.0], 0.8, BLACK);
        self.rect([11.5, 6.0, 7.0, 13.0], 3.5, BLACK);
        self.rect([13.0, 7.5, 4.0, 9.5], 2.0, self.led);
        self.rect([13.0, 21.0, 4.0, 3.0], 1.5, EDGE);
        self.line(&[(11.0, 34.0), (15.0, 37.5), (19.0, 34.0)], 2.0, self.led);
        self.rect([0.5, 17.0, 1.8, 6.0], 0.8, SILVER);
    }

    fn mousepad(&mut self) {
        self.rect([0.0, 0.0, 340.0, 100.0], 12.0, self.led);
        self.panel([2.0, 2.0, 336.0, 96.0], 10.0, BODY, GLASS, self.tint(40));
        for x in [9.0, 17.0, 25.0] {
            self.line(&[(x, 87.0), (x + 17.0, 70.0)], 2.0, STEEL);
        }
        self.rect([11.0, 2.0, 23.0, 9.0], 3.0, BLACK);
        self.rect([16.0, 5.0, 6.0, 2.0], 1.0, self.led);
    }

    fn headset(&mut self) {
        for (inset, width, color) in [(0.0, 8.0, EDGE), (0.0, 5.0, BODY), (7.0, 3.0, STEEL)] {
            let mut band = PathBuilder::stroke(px(width * self.scale));
            band.move_to(self.at(6.0 + inset, 39.0));
            band.cubic_bezier_to(
                self.at(54.0 - inset, 39.0),
                self.at(1.0 + inset, -6.0 + inset),
                self.at(59.0 - inset, -6.0 + inset),
            );
            self.path(band, color);
        }
        for (cup, pad, rail) in [(1.0, 13.0, 4.0), (45.0, 39.0, 53.0)] {
            self.panel([pad, 33.0, 8.0, 26.0], 4.0, BODY, BLACK, STEEL);
            self.panel([cup, 31.0, 14.0, 29.0], 6.5, STEEL, GLASS, EDGE);
            self.rect([rail, 36.0, 3.0, 18.0], 1.5, self.led);
        }
        self.line(
            &[(8.0, 54.0), (11.0, 61.0), (19.0, 66.0), (27.0, 66.0)],
            2.5,
            SILVER,
        );
        self.rect([23.0, 63.0, 12.0, 6.0], 3.0, STEEL);
        self.disc(31.5, 66.0, 1.4, self.led);
    }

    fn microphone(&mut self) {
        self.rect([12.0, 40.0, 6.0, 17.0], 2.0, STEEL);
        self.panel([1.0, 54.0, 28.0, 5.0], 2.5, EDGE, BODY, EDGE);
        let mut arm = PathBuilder::stroke(px(3.0 * self.scale));
        arm.move_to(self.at(2.0, 24.0));
        arm.line_to(self.at(2.0, 34.0));
        arm.cubic_bezier_to(self.at(28.0, 34.0), self.at(2.0, 49.0), self.at(28.0, 49.0));
        arm.line_to(self.at(28.0, 24.0));
        self.path(arm, EDGE);
        self.panel([5.0, 0.5, 20.0, 40.0], 10.0, STEEL, GLASS, EDGE);
        self.rect([7.0, 2.5, 16.0, 22.0], 8.0, self.led);
        for i in 0..5 {
            self.rect([7.0, 8.0 + 3.0 * i as f32, 16.0, 1.5], 0.75, self.tint(22));
        }
        self.rect([5.5, 24.0, 19.0, 2.0], 1.0, BLACK);
        self.disc(15.0, 32.0, 4.0, EDGE);
        self.disc(15.0, 32.0, 2.8, BODY);
        self.disc(15.0, 30.0, 0.8, self.led);
    }

    fn monitor(&mut self) {
        self.panel([89.0, 76.0, 22.0, 22.0], 2.0, BLACK, EDGE, STEEL);
        self.panel([62.0, 94.0, 76.0, 5.0], 2.5, EDGE, BODY, EDGE);
        self.panel([0.0, 0.0, 200.0, 85.0], 5.0, BODY, BLACK, EDGE);
        self.panel([3.0, 3.0, 194.0, 76.0], 2.0, GLASS, self.tint(52), BLACK);
        // Warstwy gór i zachodzące słońce zastępują zewnętrzną tapetę.
        self.disc(140.0, 40.0, 23.0, self.tint(45));
        self.disc(140.0, 40.0, 18.0, self.led);
        self.polygon(
            &[
                (4.0, 59.0),
                (48.0, 23.0),
                (83.0, 48.0),
                (102.0, 38.0),
                (148.0, 62.0),
                (196.0, 33.0),
                (196.0, 78.0),
                (4.0, 78.0),
            ],
            self.tint(26),
        );
        self.polygon(
            &[
                (4.0, 52.0),
                (38.0, 67.0),
                (66.0, 48.0),
                (121.0, 70.0),
                (169.0, 48.0),
                (196.0, 60.0),
                (196.0, 78.0),
                (4.0, 78.0),
            ],
            GLASS,
        );
        self.rect([84.0, 81.0, 32.0, 1.8], 0.9, self.led);
        self.disc(191.0, 82.0, 1.0, SILVER);
    }

    fn case(&mut self) {
        for x in [8.0, 92.0] {
            self.rect([x, 211.0, 20.0, 8.0], 2.0, STEEL);
        }
        self.panel([0.0, 0.0, 120.0, 215.0], 6.0, STEEL, BODY, EDGE);
        // Szyba pozostawia miejsce na oddzielne elementy płyty, GPU i chłodzenia.
        self.panel([5.0, 16.0, 107.0, 193.0], 4.0, GLASS, BLACK, EDGE);
        self.rect([114.0, 12.0, 3.0, 190.0], 1.5, self.led);
        self.rect([10.0, 6.0, 34.0, 4.0], 2.0, GLASS);
        for x in [66.0, 80.0] {
            self.rect([x, 6.0, 10.0, 4.0], 1.0, BLACK);
        }
        self.disc(103.0, 8.0, 5.0, self.led);
        self.disc(103.0, 8.0, 3.0, BODY);
        for y in [22.0, 203.0] {
            for x in [11.0, 106.0] {
                self.disc(x, y, 1.8, EDGE);
            }
        }
        for y in [43.0, 50.0, 57.0, 64.0, 71.0, 78.0] {
            self.rect([88.0, y, 16.0, 2.5], 1.0, BODY);
        }
        self.rect([10.0, 184.0, 96.0, 2.0], 1.0, self.tint(60));
        self.rect([13.0, 191.0, 21.0, 7.0], 2.0, BODY);
    }

    fn motherboard(&mut self) {
        self.panel([0.0, 0.0, 80.0, 80.0], 3.0, BODY, GLASS, EDGE);
        self.panel([3.0, 5.0, 15.0, 35.0], 2.0, STEEL, BODY, EDGE);
        self.rect([20.0, 4.0, 31.0, 7.0], 1.5, STEEL);
        self.line(&[(6.0, 29.0), (14.0, 21.0), (14.0, 10.0)], 2.5, self.led);
        self.panel([22.0, 16.0, 28.0, 23.0], 2.0, EDGE, BODY, SILVER);
        self.rect([25.0, 18.5, 22.0, 18.0], 2.0, BLACK);
        self.panel([28.0, 21.0, 16.0, 13.0], 1.5, SILVER, EDGE, SILVER);
        for x in [55.0, 60.0, 65.0, 70.0] {
            self.rect([x, 6.0, 3.5, 38.0], 1.0, STEEL);
            self.rect([x, 9.0, 1.7, 32.0], 0.8, BLACK);
        }
        for y in [51.0, 61.0, 71.0] {
            self.rect([6.0, y, 39.0, 4.0], 0.7, EDGE);
            self.rect([9.0, y + 1.0, 33.0, 2.0], 0.5, BLACK);
        }
        self.panel([52.0, 51.0, 22.0, 23.0], 2.0, STEEL, BODY, EDGE);
        for y in [55.0, 60.0, 65.0] {
            self.line(&[(56.0, y + 5.0), (69.0, y)], 2.0, self.led);
        }
    }

    fn gpu(&mut self) {
        self.rect([12.0, 23.0, 37.0, 6.0], 0.5, GOLD);
        self.rect([2.0, 0.0, 3.0, 30.0], 1.0, SILVER);
        self.panel([4.0, 1.0, 85.0, 25.0], 4.0, STEEL, GLASS, EDGE);
        for x in [18.0, 46.0, 74.0] {
            self.rotor(x, 13.5, 11.5);
        }
    }

    fn ram(&mut self) {
        self.rect([0.5, 4.0, 6.0, 52.0], 0.5, GOLD);
        self.rect([0.0, 32.0, 4.0, 2.0], 0.0, BLACK);
        self.panel([3.0, 1.0, 11.5, 58.0], 2.0, STEEL, GLASS, EDGE);
        self.rect([10.5, 3.0, 3.5, 54.0], 1.75, self.led);
        for i in 0..6 {
            self.rect([5.0, 6.0 + i as f32 * 8.0, 4.0, 6.0], 0.5, BLACK);
        }
    }

    fn fan(&mut self) {
        self.panel([0.0, 0.0, 30.0, 30.0], 4.0, STEEL, BODY, EDGE);
        for x in [3.0, 27.0] {
            for y in [3.0, 27.0] {
                self.disc(x, y, 1.2, BLACK);
            }
        }
        self.rotor(15.0, 15.0, 13.0);
    }

    fn rotor(&mut self, x: f32, y: f32, r: f32) {
        self.disc(x, y, r, self.led);
        self.disc(x, y, r * 0.83, BLACK);
        if r * self.scale >= 6.0 {
            let mut blades = PathBuilder::fill();
            let center = self.at(x, y);
            for i in 0..7 {
                let angle = TAU * i as f32 / 7.0;
                let polar = |offset: f32, length: f32| {
                    let (s, c) = (angle + offset).sin_cos();
                    let radius = px(r * length * self.scale);
                    point(center.x + radius * c, center.y + radius * s)
                };
                blades.move_to(polar(0.0, 0.21));
                blades.curve_to(polar(0.43, 0.76), polar(0.7, 0.45));
                blades.curve_to(polar(-0.15, 0.71), polar(0.14, 0.83));
                blades.line_to(polar(-0.33, 0.21));
                blades.close();
            }
            self.path(blades, self.tint(37));
        }
        self.disc(x, y, r * 0.27, EDGE);
        self.disc(x, y, r * 0.18, BODY);
    }

    fn strip(&mut self) {
        self.panel([0.0, 0.0, 240.0, 10.0], 4.0, BODY, BLACK, EDGE);
        let count = (24.0 * self.sx).clamp(6.0, 24.0).round() as usize;
        let step = 232.0 / count as f32;
        for i in 0..count {
            self.rect(
                [4.0 + i as f32 * step, 2.0, step * 0.76, 6.0],
                1.5,
                self.strip
                    .map_or(self.led, |colors| colors[i * 23 / (count - 1)]),
            );
        }
    }

    fn speakers(&mut self) {
        for x in [9.5, 30.5] {
            self.panel([x - 9.0, 2.0, 18.0, 56.0], 4.0, STEEL, GLASS, EDGE);
            self.disc(x, 14.0, 5.0, BLACK);
            self.disc(x, 14.0, 2.7, EDGE);
            for y in [28.0, 44.0] {
                self.disc(x, y, 7.0, self.led);
                self.disc(x, y, 5.7, BLACK);
                self.disc(x, y, 3.0, STEEL);
            }
        }
    }

    fn wheel(&mut self) {
        for (r, color) in [(39.0, EDGE), (37.5, BODY), (29.0, STEEL), (27.5, BLACK)] {
            self.disc(40.0, 40.0, r, color);
        }
        self.rect([36.5, 1.5, 7.0, 10.5], 1.0, self.led);
        self.polygon(
            &[
                (8.0, 31.0),
                (72.0, 31.0),
                (68.0, 45.0),
                (50.0, 51.0),
                (46.0, 71.0),
                (34.0, 71.0),
                (30.0, 51.0),
                (12.0, 45.0),
            ],
            STEEL,
        );
        self.disc(40.0, 40.0, 15.0, EDGE);
        self.disc(40.0, 40.0, 13.0, BODY);
        self.disc(40.0, 40.0, 9.0, BLACK);
        for x in [18.0, 62.0] {
            self.disc(x, 36.0, 2.6, self.led);
            self.disc(x, 43.0, 2.6, BLACK);
        }
        for i in 0..5 {
            self.disc(31.0 + i as f32 * 4.5, 21.0, 1.4, self.led);
        }
        self.rect([38.0, 56.0, 4.0, 9.0], 2.0, BLACK);
    }
}
