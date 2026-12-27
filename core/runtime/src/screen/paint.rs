use super::{Display, Frame, Kind, Layout, Widget, luminance, media, telemetry};
use crate::{config::Rgb, desk::SyncClock, layout::Element};
use fontdue::{
    Font,
    layout::{CoordinateSystem, Layout as Glyphs, TextStyle},
};
use image::{GrayImage, RgbImage, RgbaImage};
use std::sync::{Arc, OnceLock};

#[derive(Default)]
pub struct Renderer {
    files: media::Sources,
    clock: Option<SyncClock>,
    previous: Option<Scene>,
    output: Frame,
    #[cfg(test)]
    pub(super) updates: u64,
    labels: std::collections::BTreeMap<(u32, u32, String), GrayImage>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}
fn rect(widget: &Widget, width: u32, height: u32) -> Rect {
    let axis = |p: u16, n: u16, total: u32| {
        let start = p as u32 * total / 1000;
        let end = ((p as u32 + n as u32) * total / 1000)
            .max(start + 1)
            .min(total);
        (start, end - start)
    };
    let (x, w) = axis(widget.x, widget.width, width);
    let (y, h) = axis(widget.y, widget.height, height);
    Rect { x, y, w, h }
}
pub(super) fn size(widget: &Widget, width: u32, height: u32) -> (u32, u32) {
    let area = rect(widget, width, height);
    (area.w, area.h)
}

struct Scene {
    background: [u8; 3],
    picture: RgbImage,
    layers: Vec<Layer>,
    finish: (Display, u16, u8, (i32, i32)),
}
struct Layer {
    area: Rect,
    content: Content,
}
enum Content {
    Text(String, [u8; 3], bool),
    Media(Option<Arc<RgbaImage>>),
    Strip(Vec<[u8; 3]>),
}
impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        self.area == other.area
            && match (&self.content, &other.content) {
                (Content::Text(a, b, c), Content::Text(x, y, z)) => a == x && b == y && c == z,
                (Content::Strip(a), Content::Strip(b)) => a == b,
                (Content::Media(Some(a)), Content::Media(Some(b))) => Arc::ptr_eq(a, b),
                (Content::Media(None), Content::Media(None)) => true,
                _ => false,
            }
    }
}
impl Rect {
    fn union(self, b: Self) -> Self {
        let x = self.x.min(b.x);
        let y = self.y.min(b.y);
        Self {
            x,
            y,
            w: (self.x + self.w).max(b.x + b.w) - x,
            h: (self.y + self.h).max(b.y + b.h) - y,
        }
    }
    fn overlap(self, b: Self) -> Option<Self> {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        let right = (self.x + self.w).min(b.x + b.w);
        let bottom = (self.y + self.h).min(b.y + b.h);
        (x < right && y < bottom).then(|| Self {
            x,
            y,
            w: right - x,
            h: bottom - y,
        })
    }
    fn pixels(self, image: &mut RgbImage, paint: impl Fn(u32, u32, &mut [u8; 3])) {
        for y in self.y..self.y + self.h {
            for x in self.x..self.x + self.w {
                paint(x, y, &mut image.get_pixel_mut(x, y).0);
            }
        }
    }
}

pub(super) fn shift(minutes: u64) -> (i32, i32) {
    let route = [
        (0, 0),
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    route[(minutes % route.len() as u64) as usize]
}

impl Renderer {
    /// The caller decides when to claim an enabled display. Rendering a
    /// disabled layout is useful in the editor and never writes to hardware.
    pub fn render(&mut self, layout: &Layout, display: Display) -> Frame {
        if !display.valid() || !layout.valid() {
            return Frame::default();
        }
        let (w, h) = if matches!(layout.rotation, 90 | 270) {
            (display.height, display.width)
        } else {
            (display.width, display.height)
        };
        if super::notice::blank(layout.blank_after) {
            self.files.retain(&[], w, h);
            self.clock = None;
            self.previous = None;
            return Frame {
                width: display.width,
                height: display.height,
                rgb: vec![0; (w * h * 3) as usize],
            };
        }
        let offset = if layout.burn_in_shift {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            shift(time.as_secs() / 60)
        } else {
            (0, 0)
        };
        let snapshot = telemetry::Snapshot::current(&layout.widgets);
        let sync = if layout.widgets.iter().any(|a| a.kind == Kind::Rgb) {
            self.clock.get_or_insert_with(Default::default).frame()
        } else {
            self.clock = None;
            None
        };
        self.files.retain(&layout.widgets, w, h);
        let mut layers = Vec::with_capacity(layout.widgets.len() + 1);
        for widget in &layout.widgets {
            let area = rect(widget, w, h);
            let content = match widget.kind {
                Kind::Media => Content::Media(self.files.frame(&widget.text, area.w, area.h)),
                Kind::Rgb => {
                    let live = (!widget.text.is_empty())
                        .then(|| crate::live::latest(&widget.text))
                        .flatten();
                    let colors = live
                        .map(|f| {
                            f.zones
                                .into_iter()
                                .chain(f.keys.into_iter().map(|(_, c)| c))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let strip = sync.as_ref().map(|s| s.sampler(Element::Strip, None));
                    Content::Strip(
                        (0..area.w)
                            .map(|i| {
                                let pos = (i as f32 + 0.5) / area.w as f32;
                                let Rgb(r, g, b) = colors
                                    .get((pos * colors.len() as f32) as usize)
                                    .copied()
                                    .or_else(|| strip.as_ref().map(|sampler| sampler.strip(pos)))
                                    .unwrap_or_else(|| {
                                        let [r, g, b] = widget.color;
                                        Rgb(r, g, b)
                                    });
                                [r, g, b]
                            })
                            .collect(),
                    )
                }
                _ => Content::Text(snapshot.value(widget), widget.color, false),
            };
            layers.push(Layer { area, content });
        }
        if layout.notifications
            && let Some(message) = super::notice::current()
        {
            let width = if display.round { (w * 4 / 5).max(1) } else { w };
            let height = if h <= 40 { h } else { (h / 4).max(24) };
            let y = if display.round || h <= 40 {
                (h - height) / 2
            } else {
                h - height
            };
            layers.push(Layer {
                area: Rect {
                    x: (w - width) / 2,
                    y,
                    w: width,
                    h: height,
                },
                content: Content::Text(message, [255; 3], true),
            });
        }
        let finish_key = (display, layout.rotation, layout.brightness, offset);
        let mut scene = self.previous.take().unwrap_or_else(|| Scene {
            background: layout.background,
            picture: RgbImage::new(0, 0),
            layers: vec![],
            finish: finish_key,
        });
        let mut dirty: Option<Rect> = None;
        if scene.background != layout.background || scene.picture.dimensions() != (w, h) {
            scene.picture = RgbImage::from_pixel(w, h, image::Rgb(layout.background));
            scene.background = layout.background;
            dirty = Some(Rect { x: 0, y: 0, w, h });
        } else {
            for n in 0..scene.layers.len().max(layers.len()) {
                let (before, after) = (scene.layers.get(n), layers.get(n));
                if before == after {
                    continue;
                }
                for layer in before.into_iter().chain(after) {
                    dirty = Some(dirty.map_or(layer.area, |a| a.union(layer.area)));
                }
            }
            if let Some(area) = dirty {
                area.pixels(&mut scene.picture, |_, _, p| *p = layout.background);
            }
        }
        // Recompose only damaged pixels. Reapply intersecting layers in
        // their original order so transparent media and text still overlap.
        if let Some(area) = dirty {
            for layer in &layers {
                if let Some(clip) = area.overlap(layer.area) {
                    self.draw(&mut scene.picture, layer, clip);
                }
            }
            scene.layers = layers;
        }
        if dirty.is_some() || scene.finish != finish_key {
            scene.finish = finish_key;
            self.output = finish(scene.picture.clone(), layout, display, offset);
            #[cfg(test)]
            {
                self.updates += 1;
            }
        }
        self.previous = Some(scene);
        self.output.clone()
    }

    fn draw(&mut self, canvas: &mut RgbImage, layer: &Layer, clip: Rect) {
        let area = layer.area;
        let centered = |w, h| Rect {
            x: area.x + area.w.saturating_sub(w) / 2,
            y: area.y + area.h.saturating_sub(h) / 2,
            w,
            h,
        };
        match &layer.content {
            Content::Media(Some(picture)) => {
                let bounds = centered(picture.width(), picture.height());
                if let Some(region) = clip.overlap(bounds) {
                    region.pixels(canvas, |x, y, dst| {
                        let p = picture.get_pixel(x - bounds.x, y - bounds.y);
                        blend(dst, [p[0], p[1], p[2]], p[3]);
                    });
                }
            }
            Content::Media(None) => {}
            Content::Strip(colors) => {
                clip.pixels(canvas, |x, _, p| *p = colors[(x - area.x) as usize])
            }
            Content::Text(text, color, opaque) => {
                if *opaque {
                    clip.pixels(canvas, |_, _, p| *p = [0; 3]);
                }
                let key = (area.w, area.h, text.clone());
                if !self.labels.contains_key(&key) {
                    if self.labels.len() >= 64
                        || self
                            .labels
                            .values()
                            .map(|m| m.as_raw().len())
                            .sum::<usize>()
                            > 4 * 1024 * 1024
                    {
                        self.labels.clear();
                    }
                    if let Some(mask) = mask(text, area.w, area.h) {
                        self.labels.insert(key.clone(), mask);
                    }
                }
                if let Some(mask) = self.labels.get(&key) {
                    let bounds = centered(mask.width(), mask.height());
                    if let Some(region) = clip.overlap(bounds) {
                        region.pixels(canvas, |x, y, dst| {
                            blend(dst, *color, mask.get_pixel(x - bounds.x, y - bounds.y)[0])
                        });
                    }
                }
            }
        }
    }
    pub fn media_failed(&self, path: &str) -> bool {
        self.files.failed(path)
    }
}
fn blend(dst: &mut [u8; 3], src: [u8; 3], alpha: u8) {
    let a = alpha as u16;
    for (d, s) in dst.iter_mut().zip(src) {
        *d = ((*d as u16 * (255 - a) + s as u16 * a + 127) / 255) as u8;
    }
}

fn finish(canvas: RgbImage, layout: &Layout, d: Display, offset: (i32, i32)) -> Frame {
    let mut image = match layout.rotation {
        90 => image::imageops::rotate90(&canvas),
        180 => image::imageops::rotate180(&canvas),
        270 => image::imageops::rotate270(&canvas),
        _ => canvas,
    };
    if offset != (0, 0) {
        let mut moved = RgbImage::new(d.width, d.height);
        image::imageops::replace(&mut moved, &image, offset.0.into(), offset.1.into());
        image = moved;
    }
    if d.round || d.mono || layout.brightness != 100 {
        const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        for (x, y, p) in image.enumerate_pixels_mut() {
            let dx = 2 * x as i32 + 1 - d.width as i32;
            let dy = 2 * y as i32 + 1 - d.height as i32;
            if d.round && dx * dx + dy * dy > (d.width.min(d.height) as i32).pow(2) {
                p.0 = [0; 3];
                continue;
            }
            for c in &mut p.0 {
                *c = ((*c as u16 * layout.brightness as u16 + 50) / 100) as u8;
            }
            if d.mono {
                let threshold = BAYER[y as usize % 4][x as usize % 4] * 16 + 8;
                p.0 = [if luminance(&p.0) >= threshold { 255 } else { 0 }; 3];
            }
        }
    }
    Frame {
        width: d.width,
        height: d.height,
        rgb: image.into_raw(),
    }
}

fn system_font() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        #[cfg(windows)]
        let paths = {
            let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
            [
                dir.join("segoeuib.ttf"),
                dir.join("arialbd.ttf"),
                dir.join("consolab.ttf"),
            ]
        };
        #[cfg(not(windows))]
        let paths = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        paths
            .into_iter()
            .find_map(|path| Font::from_bytes(std::fs::read(path).ok()?, Default::default()).ok())
    })
    .as_ref()
}

fn mask(text: &str, w: u32, h: u32) -> Option<GrayImage> {
    let text = text
        .chars()
        .filter(|&c| !c.is_control() || c == '\n')
        .take(240)
        .collect::<String>();
    if text.trim().is_empty() {
        return None;
    }
    let Some(font) = system_font() else {
        return Some(fallback(&text, w, h));
    };
    let mut glyphs = Glyphs::new(CoordinateSystem::PositiveYDown);
    let bounds = |g: &Glyphs| {
        let mut box_ = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in g.glyphs().iter().filter(|a| a.width > 0 && a.height > 0) {
            box_.0 = box_.0.min(p.x);
            box_.1 = box_.1.min(p.y);
            box_.2 = box_.2.max(p.x + p.width as f32);
            box_.3 = box_.3.max(p.y + p.height as f32);
        }
        box_
    };
    glyphs.append(&[font], &TextStyle::new(&text, 48., 0));
    let (a, b, c, d) = bounds(&glyphs);
    if c <= a || d <= b {
        return None;
    }
    let px = (48. * (w as f32 / (c - a)).min(h as f32 / (d - b)) * 0.94).clamp(2., 512.);
    glyphs.reset(&Default::default());
    glyphs.append(&[font], &TextStyle::new(&text, px, 0));
    let (left, top, right, bottom) = bounds(&glyphs);
    let mut mask = GrayImage::new(w.min((right - left) as u32), h.min((bottom - top) as u32));
    for g in glyphs
        .glyphs()
        .iter()
        .filter(|g| g.width != 0 && g.height != 0)
    {
        let ox = (g.x - left) as u32;
        let oy = (g.y - top) as u32;
        if ox >= mask.width() || oy >= mask.height() {
            continue;
        }
        let (_, gray) = font.rasterize_config(g.key);
        for (n, &v) in gray.iter().enumerate() {
            let x = ox + (n % g.width) as u32;
            let y = oy + (n / g.width) as u32;
            if let Some(p) = mask.get_pixel_mut_checked(x, y) {
                p[0] = p[0].max(v);
            }
        }
    }
    Some(mask)
}

/// Keep small status labels readable on a minimal Linux system without
/// desktop fonts. Use the same Central European bitmap set as ngine-oled.
pub(super) fn fallback(text: &str, w: u32, h: u32) -> GrayImage {
    use embedded_graphics::{
        mono_font::{MonoTextStyle, iso_8859_2::FONT_6X10},
        pixelcolor::BinaryColor,
        prelude::*,
        text::{Baseline, Text},
    };
    struct Bitmap(GrayImage);
    impl OriginDimensions for Bitmap {
        fn size(&self) -> Size {
            Size::new(self.0.width(), self.0.height())
        }
    }
    impl DrawTarget for Bitmap {
        type Color = BinaryColor;
        type Error = std::convert::Infallible;
        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            for Pixel(p, color) in pixels {
                if let Some(pixel) = self.0.get_pixel_mut_checked(p.x as u32, p.y as u32) {
                    pixel[0] = if color.is_on() { 255 } else { 0 };
                }
            }
            Ok(())
        }
    }
    let clean = text.replace(['–', '—'], "-");
    let width = clean
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1)
        .max(1) as u32
        * 6;
    let height = clean.lines().count().max(1) as u32 * 10;
    let mut image = Bitmap(GrayImage::new(width, height));
    let style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let _ = Text::with_baseline(&clean, Point::zero(), style, Baseline::Top).draw(&mut image);
    let factor = (w as f32 / width as f32).min(h as f32 / height as f32);
    let output = |length: u32| (length as f32 * factor).round().max(1.) as u32;
    image::imageops::resize(
        &image.0,
        output(width),
        output(height),
        image::imageops::FilterType::Nearest,
    )
}
