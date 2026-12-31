//! Transparent OSD cards. Pixel glyphs come from the same compositor as
//! ScreenNGine. Redrawing a chart keeps the static labels in a bounded cache.
use crate::widgets::{ACCENT, CARD, CHAT, GOOD, TEXT, TEXT_DIM, TRACK};
use image::{GrayImage, Rgba, RgbaImage};
use ngine_core::{osd::Layout, screen::label_mask};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Plot {
    #[default]
    None,
    Balance(i16),
    Chart(Vec<Option<f32>>),
    Pair(String),
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    pub label: String,
    pub value: String,
    pub color: u32,
    pub plot: Plot,
}
impl Line {
    pub fn new(name: impl AsRef<str>, value: impl AsRef<str>, color: u32) -> Self {
        fn shorten(s: &str, n: usize) -> String {
            let mut chars = s.chars().filter(|c| !c.is_control());
            let mut out: String = chars.by_ref().take(n).collect();
            if chars.next().is_some() {
                out.push('…');
            }
            out
        }
        Self {
            label: shorten(name.as_ref(), 25),
            value: shorten(value.as_ref(), 23),
            color,
            plot: Plot::None,
        }
    }
}
const WIDTH: u32 = 328;
const TOP: u32 = 36;
const STEP: u32 = 26;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Panel {
    pub title: &'static str,
    pub lines: Vec<Line>,
    opacity: u8,
    contrast: bool,
}

impl Panel {
    pub fn new(layout: &Layout) -> Self {
        Self {
            title: "NGineHub",
            lines: vec![],
            opacity: layout.opacity,
            contrast: layout.contrast,
        }
    }
    pub fn size(&self) -> [u32; 2] {
        let extra = self
            .lines
            .iter()
            .filter(|v| matches!(v.plot, Plot::Balance(_)))
            .count() as u32;
        [WIDTH, TOP + 8 + self.lines.len() as u32 * STEP + extra * 12]
    }
}

#[derive(Default)]
pub(super) struct Painter {
    masks: HashMap<(String, u32, u32), GrayImage>,
}
fn rgb(color: u32, alpha: u8) -> Rgba<u8> {
    let [_, r, g, b] = color.to_be_bytes();
    Rgba([r, g, b, alpha])
}

struct Canvas<'a> {
    painter: &'a mut Painter,
    pixels: RgbaImage,
    scale: f32,
}
impl Canvas<'_> {
    fn px(&self, n: u32) -> u32 {
        (n as f32 * self.scale).round() as u32
    }
    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) {
        let (x, y, w, h) = (self.px(x), self.px(y), self.px(w).max(1), self.px(h).max(1));
        for j in y..(y + h).min(self.pixels.height()) {
            for i in x..(x + w).min(self.pixels.width()) {
                self.pixels.put_pixel(i, j, rgb(color, 255))
            }
        }
    }
    fn text(&mut self, s: &str, span: [u32; 2], mid: u32, h: u32, color: u32, right: bool) {
        let (from, to, mid) = (self.px(span[0]), self.px(span[1]), self.px(mid));
        let (w, h) = (to.saturating_sub(from).max(1), self.px(h).max(1));
        let key = (s.to_owned(), w, h);
        let mask = match self.painter.masks.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let Some(m) = label_mask(s, w, h) else { return };
                e.insert(m)
            }
        };
        let x = if right {
            to.saturating_sub(mask.width())
        } else {
            from
        };
        let y = mid.saturating_sub(mask.height() / 2);
        let c = rgb(color, 255);
        for (u, v, gray) in mask.enumerate_pixels() {
            let a = u16::from(gray[0]);
            if a == 0 {
                continue;
            }
            if let Some(p) = self.pixels.get_pixel_mut_checked(x + u, y + v) {
                for i in 0..4 {
                    p[i] = ((u16::from(p[i]) * (255 - a) + u16::from(c[i]) * a) / 255) as u8;
                }
            }
        }
    }
    fn chart(&mut self, y: u32, values: &[Option<f32>], color: u32) {
        let count = values.len().max(2) - 1;
        let mut previous: Option<(i32, i32)> = None;
        let stroke = self.px(2).max(1);
        for (i, sample) in values.iter().enumerate() {
            let Some(v) = sample else {
                previous = None;
                continue;
            };
            let x = (self.scale
                * (132. + 104. * (count + i + 1 - values.len()) as f32 / count as f32))
                .round() as i32;
            let y = (self.scale * (y as f32 + 8. - 16. * v.clamp(0., 1.))).round() as i32;
            let (last_x, last_y) = previous.unwrap_or((x, y));
            let steps = (x - last_x).abs().max((y - last_y).abs()).max(1);
            for j in 0..=steps {
                let left = (last_x + (x - last_x) * j / steps).max(0) as u32;
                let top = (last_y + (y - last_y) * j / steps).max(0) as u32;
                for u in left..(left + stroke).min(self.pixels.width()) {
                    for v in top..(top + stroke).min(self.pixels.height()) {
                        self.pixels.put_pixel(u, v, rgb(color, 255));
                    }
                }
            }
            previous = Some((x, y));
        }
    }
}

impl Painter {
    pub fn draw(&mut self, panel: &Panel, w: u32, h: u32) -> RgbaImage {
        if self.masks.len() > 160 {
            self.masks.clear();
        }
        let base = if panel.contrast { 0x030405 } else { CARD };
        let alpha = (u16::from(panel.opacity) * 255 / 100) as u8;
        let mut canvas = Canvas {
            painter: self,
            pixels: RgbaImage::from_pixel(w, h, rgb(base, alpha)),
            scale: w as f32 / WIDTH as f32,
        };
        let radius = canvas.px(12).min(w / 2).min(h / 2);
        for y in 0..radius {
            for x in 0..radius {
                let d = ((radius - x) as f32 - 0.5).hypot((radius - y) as f32 - 0.5);
                let a = (alpha as f32 * (radius as f32 + 0.5 - d).clamp(0., 1.)) as u8;
                for (u, v) in [
                    (x, y),
                    (w - x - 1, y),
                    (x, h - y - 1),
                    (w - x - 1, h - y - 1),
                ] {
                    canvas.pixels.put_pixel(u, v, rgb(base, a));
                }
            }
        }
        canvas.rect(14, 12, 4, 12, ACCENT);
        canvas.text(panel.title, [26, 312], 18, 12, ACCENT, false);
        canvas.rect(14, 34, 300, 1, TRACK);
        let mut y = TOP + STEP / 2;
        for line in &panel.lines {
            let (left, right) = match line.plot {
                Plot::Chart(_) => (124, 244),
                Plot::Pair(_) => (116, 225),
                _ => (163, 170),
            };
            canvas.text(
                &line.label,
                [14, left],
                y,
                13,
                if panel.contrast { 0xffffff } else { 0xbec5ce },
                false,
            );
            let ink = if panel.contrast && line.color == TEXT_DIM {
                TEXT
            } else {
                line.color
            };
            canvas.text(&line.value, [right, 314], y, 14, ink, true);
            match &line.plot {
                Plot::Pair(first) => canvas.text(first, [122, 214], y, 14, GOOD, true),
                Plot::Chart(values) => canvas.chart(y, values, ink),
                Plot::Balance(n) => {
                    let x = (164. + 1.47 * f32::from(*n)).round() as u32;
                    canvas.rect(16, y + 16, 148, 4, ACCENT);
                    canvas.rect(164, y + 16, 148, 4, CHAT);
                    canvas.rect(x - 3, y + 13, 6, 10, TEXT);
                    y += 12;
                }
                Plot::None => {}
            }
            y += STEP;
        }
        canvas.pixels
    }
}
