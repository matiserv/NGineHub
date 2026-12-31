//! Ilustracje stanowiska. Obudowa większości urządzeń to gotowy obraz z `art`,
//! a na płótnie nad nim powstaje tylko to, co świeci. Klawiatura, podkładka,
//! pasek i pamięć są w całości na płótnie, bo obracają się albo mają wiele diod.
use gpui::{
    AnyElement, Bounds, IntoElement, ObjectFit, ParentElement, PathBuilder, Pixels, Point, Styled,
    StyledImage, Window, canvas, div, fill, img, linear_color_stop, linear_gradient, point, px,
    rgb, size,
};
use ngine_core::layout::Element;
use std::f32::consts::TAU;

use crate::artwork::vector;

const BLACK: u32 = 0x0b0b0c;
const GLASS: u32 = 0x141517;
const BODY: u32 = 0x2b2c2f;
const STEEL: u32 = 0x4b4c50;
const EDGE: u32 = 0x6e7075;
const GOLD: u32 = 0xb08a48;

/// Obudowa bez świateł, we współrzędnych z `dimensions`. Na mapie i stronach
/// urządzeń obraz dostaje proporcje z `Element::size`, więc okręgi są w nim
/// spłaszczone tak, by po tej zmianie znowu były okrągłe.
pub(crate) fn base(element: Element) -> Option<&'static str> {
    Some(match element {
        Element::Mouse => include_str!("../art/mouse.svg"),
        Element::Headset => include_str!("../art/headset.svg"),
        Element::Microphone => include_str!("../art/microphone.svg"),
        Element::Monitor => include_str!("../art/monitor.svg"),
        Element::Case => include_str!("../art/case.svg"),
        Element::Motherboard => include_str!("../art/motherboard.svg"),
        Element::Gpu => include_str!("../art/gpu.svg"),
        Element::Fan => include_str!("../art/fan.svg"),
        Element::Speakers => include_str!("../art/speakers.svg"),
        Element::Wheel => include_str!("../art/wheel.svg"),
        Element::Gamepad => include_str!("../art/gamepad.svg"),
        Element::Keyboard | Element::Mousepad | Element::Ram | Element::Strip => return None,
    })
}

/// Ilustracja bez podpisu i bez własnego obszaru interakcji. Kolor w formacie RRGGBB.
pub fn device(element: Element, width: f32, height: f32, accent: u32) -> AnyElement {
    illuminated(element, width, height, accent, None, None)
}

/// Część rysunku klawiatury bez bloku numerycznego.
pub(crate) const TENKEYLESS: f32 = 181.5 / 220.0;

/// Klawiatura bez bloku numerycznego. Szerokość dotyczy samej obudowy TKL.
pub(crate) fn tenkeyless(
    width: f32,
    height: f32,
    accent: u32,
    keys: Option<Box<KeyGrid>>,
) -> AnyElement {
    draw(Element::Keyboard, true, (width, height), accent, keys, None)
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
    draw(element, false, (width, height), accent, keys, strip)
}

fn draw(
    element: Element,
    is_compact: bool,
    (width, height): (f32, f32),
    accent: u32,
    keys: Option<Box<KeyGrid>>,
    strip: Option<[u32; 24]>,
) -> AnyElement {
    let (width, height) = (width.max(0.0), height.max(0.0));
    // Koło ma zostać kołem także w niekwadratowym polu.
    let fit = if element == Element::Wheel {
        ObjectFit::Contain
    } else {
        ObjectFit::Fill
    };
    let picture = base(element).map(|source| {
        let (w, h) = dimensions(element);
        // Obraz powstaje w swoich proporcjach, a dopiero potem wypełnia pole.
        let wide = width.max(height * w / h);
        img(vector(source, wide, wide * h / w))
            .object_fit(fit)
            .absolute()
            .size_full()
    });
    let lights = canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let (mut w, h) = dimensions(element);
            if is_compact {
                w *= TENKEYLESS;
            }
            let (real_w, real_h) = element.size();
            let roundness = (real_w / w) / (real_h / h);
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
                roundness,
                led: accent & 0xffffff,
                keys: keys.as_deref(),
                strip: strip.as_ref(),
            };
            match element {
                Element::Keyboard => art.keyboard(!is_compact),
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
                Element::Gamepad => art.gamepad(),
            }
        },
    )
    .absolute()
    .size_full();
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .children(picture)
        .child(lights)
        .into_any_element()
}

// Wymiary rysunków w lokalnych współrzędnych przed dopasowaniem do stanowiska.
fn dimensions(element: Element) -> (f32, f32) {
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
        Element::Gamepad => (80.0, 55.0),
    }
}

pub(crate) enum Layer {
    Fill(Rect, f32, u32),
    Panel(Rect, f32, u32, u32, u32),
}

pub(crate) fn ram_layers(led: u32) -> [Layer; 7] {
    [
        Layer::Fill([0.8, 4.0, 5.0, 52.0], 0.3, GOLD),
        Layer::Fill([0.0, 31.0, 3.4, 1.8], 0.0, GLASS),
        Layer::Panel([2.6, 1.0, 11.8, 58.0], 1.0, STEEL, BODY, EDGE),
        Layer::Fill([4.6, 7.0, 4.2, 14.0], 0.6, 0x232426),
        Layer::Fill([4.6, 39.0, 4.2, 14.0], 0.6, 0x232426),
        Layer::Fill([10.2, 1.8, 3.6, 56.4], 1.2, BLACK),
        Layer::Fill([10.9, 2.6, 2.2, 54.8], 1.1, led),
    ]
}

struct Art<'a> {
    window: &'a mut Window,
    origin: Point<Pixels>,
    sx: f32,
    sy: f32,
    transpose: bool,
    scale: f32,
    /// Wysokość okręgu do jego szerokości we współrzędnych rysunku.
    roundness: f32,
    led: u32,
    keys: Option<&'a KeyGrid>,
    strip: Option<&'a [u32; 24]>,
}

type Rect = [f32; 4]; // x, y, szerokość, wysokość

fn darker(color: u32) -> u32 {
    let channel = |shift: u32| (((color >> shift) & 255) * 68 / 100) << shift;
    channel(16) | channel(8) | channel(0)
}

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

    /// Świecący pierścień. Idzie za obrazem także wtedy, gdy ten jest rozciągnięty.
    fn ring(&mut self, x: f32, y: f32, r: f32, width: f32, color: u32) {
        let points: Vec<_> = (0..=48)
            .map(|step| {
                let (s, c) = (TAU * step as f32 / 48.0).sin_cos();
                (x + r * c, y + r * self.roundness * s)
            })
            .collect();
        self.line(&points, width, color);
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

    fn keyboard(&mut self, full: bool) {
        let width = if full { 220.0 } else { 220.0 * TENKEYLESS };
        self.panel([0.0, 0.0, width, 50.0], 3.2, STEEL, BODY, EDGE);
        self.rect([2.4, 2.6, width - 4.8, 44.0], 1.8, GLASS);
        self.rect([9.0, 47.8, width - 18.0, 0.9], 0.45, self.led);
        if self.scale < 0.4 {
            for row in 0..3 {
                for col in 0..if full { 12 } else { 10 } {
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
            for col in 0..if full { 4 } else { 0 } {
                if row > 0 {
                    self.key(179.0 + col as f32 * 9.5, y, 1.0, false);
                }
            }
        }
        if !full {
            return;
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
        if self.scale > 0.73 {
            // Światło wychodzi spod kapturka, a jego wierzch zostaje ciemniejszy.
            self.rect([x, y, w, 5.8], 1.0, color);
            self.rect([x + 0.5, y + 0.3, w - 1.0, 4.7], 0.8, darker(color));
        } else {
            self.rect([x, y, w, 5.6], 1.0, color);
        }
    }

    fn mouse(&mut self) {
        for x in [13.4, 15.8] {
            self.rect([x, 7.6, 0.8, 8.4], 0.4, self.led);
        }
        self.ring(15.0, 36.0, 1.9, 0.75, self.led);
    }

    fn mousepad(&mut self) {
        self.rect([0.0, 0.0, 340.0, 100.0], 9.0, self.led);
        self.rect([1.6, 1.6, 336.8, 96.8], 7.6, BLACK);
        self.panel([3.0, 3.0, 334.0, 94.0], 6.4, 0x38393c, 0x202123, BODY);
        self.rect([22.0, 0.0, 30.0, 6.0], 2.0, BLACK);
        self.rect([24.0, 1.2, 26.0, 3.6], 1.4, STEEL);
        self.rect([33.0, 2.4, 8.0, 1.2], 0.6, self.led);
    }

    fn headset(&mut self) {
        for x in [5.0, 54.2] {
            self.rect([x, 38.0, 0.8, 14.8], 0.4, self.led);
        }
        self.rect([24.2, 65.4, 1.4, 1.4], 0.7, self.led);
    }

    fn microphone(&mut self) {
        self.rect([6.0, 24.8, 18.0, 0.9], 0.45, self.led);
        self.ring(15.0, 32.0, 3.25, 0.5, self.led);
    }

    fn monitor(&mut self) {
        // Tapeta w kolorze światła: dwie skośne smugi na ciemnym tle.
        let area = self.bounds([1.6, 1.6, 196.8, 77.6]);
        let gradient = linear_gradient(
            115.0,
            linear_color_stop(rgb(self.tint(48)), 0.0),
            linear_color_stop(rgb(self.tint(6)), 0.85),
        );
        self.window
            .paint_quad(fill(area, gradient).corner_radii(px(1.2 * self.scale)));
        self.polygon(
            &[(98.0, 1.6), (142.0, 1.6), (96.0, 79.2), (52.0, 79.2)],
            self.tint(30),
        );
        self.polygon(
            &[(150.0, 1.6), (164.0, 1.6), (118.0, 79.2), (104.0, 79.2)],
            self.tint(58),
        );
        self.rect([82.0, 83.4, 36.0, 1.0], 0.5, self.led);
    }

    fn case(&mut self) {
        self.rect([114.0, 12.6, 2.0, 190.0], 1.0, self.led);
        self.rect([6.0, 183.6, 105.0, 1.0], 0.5, self.tint(70));
        self.ring(103.0, 8.0, 3.6, 0.9, self.led);
    }

    fn motherboard(&mut self) {
        self.line(
            &[(6.6, 33.0), (6.6, 24.0), (15.4, 15.2), (15.4, 7.0)],
            0.9,
            self.led,
        );
        self.line(&[(53.6, 71.4), (72.8, 53.0)], 1.0, self.led);
        self.line(&[(58.0, 72.6), (73.6, 57.6)], 0.6, self.led);
    }

    fn gpu(&mut self) {
        for x in [18.0, 46.0, 74.0] {
            self.ring(x, 13.5, 12.9, 0.5, self.led);
        }
        self.rect([32.0, 25.0, 28.0, 0.7], 0.35, self.led);
    }

    fn ram(&mut self) {
        for layer in ram_layers(self.led) {
            match layer {
                Layer::Fill(area, radius, color) => self.rect(area, radius, color),
                Layer::Panel(area, radius, top, bottom, rim) => {
                    self.panel(area, radius, top, bottom, rim)
                }
            }
        }
    }

    fn fan(&mut self) {
        self.ring(15.0, 15.0, 13.2, 0.8, self.led);
    }

    fn strip(&mut self) {
        self.panel([0.0, 0.0, 240.0, 10.0], 2.4, STEEL, GLASS, STEEL);
        self.rect([2.4, 2.0, 235.2, 6.0], 1.6, BLACK);
        let count = (24.0 * self.sx).clamp(6.0, 24.0).round() as usize;
        let step = 232.0 / count as f32;
        for i in 0..count {
            self.rect(
                [4.0 + i as f32 * step, 2.8, step * 0.86, 4.4],
                1.2,
                self.strip
                    .map_or(self.led, |colors| colors[i * 23 / (count - 1)]),
            );
        }
    }

    fn speakers(&mut self) {
        for x in [9.5, 30.5] {
            for y in [28.0, 44.0] {
                self.ring(x, y, 6.8, 0.55, self.led);
            }
            self.rect([x - 1.8, 53.4, 3.6, 0.7], 0.35, self.led);
        }
    }

    fn wheel(&mut self) {
        self.rect([39.0, 1.6, 2.0, 6.6], 0.4, self.led);
        for i in 0..5 {
            self.rect([30.8 + i as f32 * 3.9, 23.7, 2.8, 1.2], 0.4, self.led);
        }
    }

    fn gamepad(&mut self) {
        self.rect([33.0, 9.9, 14.0, 0.8], 0.4, self.led);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_has_the_proportions_of_its_drawing() {
        for element in Element::ALL {
            let Some(source) = base(element) else {
                continue;
            };
            let (_, rest) = source.split_once("viewBox=\"0 0 ").unwrap();
            let (size, _) = rest.split_once('"').unwrap();
            let (w, h) = size.split_once(' ').unwrap();
            let (w, h): (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());
            assert_eq!((w / 10., h / 10.), dimensions(element), "{element:?}");
        }
    }
}
