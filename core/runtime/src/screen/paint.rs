mod effects;
use super::{Display, Frame, Kind, Layout, Widget, luminance, media, telemetry};
use crate::{config::Rgb, desk::SyncClock, layout::Element};
use effects::{Effects, Graphic};
use fontdue::{
    Font,
    layout::{CoordinateSystem, Layout as Glyphs, TextStyle},
};
use image::{GrayImage, RgbImage, RgbaImage};
use std::sync::{Arc, OnceLock};

#[derive(Default)]
pub struct Renderer {
    pub(super) files: media::Sources,
    effects: Effects,
    readings: telemetry::Snapshot,
    #[cfg(any(windows, target_os = "linux"))]
    batteries:
        std::collections::HashMap<String, (std::time::Instant, Option<crate::device::Battery>)>,
    clock: Option<SyncClock>,
    previous: Option<Scene>,
    output: Frame,
    #[cfg(test)]
    pub(super) updates: u64,
    labels: std::collections::BTreeMap<(u32, u32, bool, String), GrayImage>,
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
    Graphic(Graphic, [u8; 3]),
}
impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        self.area == other.area
            && match (&self.content, &other.content) {
                (Content::Text(a, b, c), Content::Text(x, y, z)) => a == x && b == y && c == z,
                (Content::Strip(a), Content::Strip(b)) => a == b,
                (Content::Graphic(a, c), Content::Graphic(b, d)) => a == b && c == d,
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

/// Skąd biorą się dane widżetów.
#[derive(Clone, Copy)]
enum Input<'a> {
    /// Wspólne czujniki tego procesu.
    Local,
    /// Migawka właściciela urządzenia.
    Live(&'a crate::oled::Live, super::Feeds),
    /// Stałe wartości do galerii widżetów.
    Example(&'a crate::oled::Live),
}

/// Miejsce na brakującą cyfrę.
const BLANK: char = '\u{2007}';

/// Uzupełnia pierwszą liczbę do trzech cyfr. „CPU 5%” i „CPU 100%” zajmują
/// wtedy tyle samo miejsca, więc napis nie zmienia rozmiaru ani położenia.
fn steady(text: &str) -> String {
    let Some(at) = text.find(|c: char| c.is_ascii_digit()) else {
        return text.to_owned();
    };
    let digits = text[at..].chars().take_while(char::is_ascii_digit).count();
    let blanks = 3usize.saturating_sub(digits);
    let mut out = text[..at].to_owned();
    out.extend(std::iter::repeat_n(BLANK, blanks));
    out + &text[at..]
}

impl Renderer {
    /// The caller decides when to claim an enabled display. Rendering a
    /// disabled layout is useful in the editor and never writes to hardware.
    pub fn render(&mut self, layout: &Layout, display: Display) -> Frame {
        self.render_page(layout, display, layout.active_page)
    }

    /// Render a thumbnail or an alternate page without selecting it.
    pub fn render_page(&mut self, layout: &Layout, display: Display, index: usize) -> Frame {
        self.compose(layout, display, index, Input::Local)
    }

    /// Ten sam przebieg rysowania z istniejącą migawką od właściciela
    /// urządzenia. Brak lub nieświeże dane nie uruchamiają dodatkowych odczytów.
    pub fn render_live(
        &mut self,
        layout: &Layout,
        display: Display,
        live: &crate::oled::Live,
        feeds: super::Feeds,
    ) -> Frame {
        self.compose(
            layout,
            display,
            layout.active_page,
            Input::Live(live, feeds),
        )
    }

    /// Wygląd widżetów w galerii, także tych, których danych teraz brakuje.
    pub fn render_example(&mut self, layout: &Layout, display: Display) -> Frame {
        let live = crate::oled::Live::example();
        self.compose(layout, display, layout.active_page, Input::Example(&live))
    }

    fn compose(&mut self, layout: &Layout, display: Display, index: usize, input: Input) -> Frame {
        let Some(page) = layout.page(index) else {
            return Frame::default();
        };
        if !display.valid() || !layout.valid_display() || !page.valid() {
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
        let source = match input {
            Input::Live(live, feeds) => Some((live, feeds)),
            _ => None,
        };
        let example = matches!(input, Input::Example(_));
        self.readings = match input {
            Input::Example(live) => telemetry::Snapshot::example(live),
            _ => telemetry::Snapshot::current(page.widgets, source),
        };
        let snapshot = &self.readings;
        if let Some((live, feeds)) = source {
            self.effects.keys = if feeds.keys { live.keys } else { 0 };
        }
        if let Input::Example(live) = input {
            self.effects.prepare_example(live);
        } else if page
            .widgets
            .iter()
            .any(|w| matches!(w.kind, Kind::Instrument(_)))
        {
            let sound =
                |w: &Widget| matches!(w.kind, Kind::Instrument(super::Instrument::Spectrum(_)));
            let sound = page.widgets.iter().any(sound);
            self.effects.prepare(source, snapshot, sound);
        }
        let sync = if !example && page.widgets.iter().any(|a| a.kind == Kind::Rgb) {
            self.clock.get_or_insert_with(Default::default).frame()
        } else {
            self.clock = None;
            None
        };
        self.files.retain(page.widgets, w, h);
        let mut layers = Vec::with_capacity(page.widgets.len() + 1);
        let instant = std::time::Instant::now();
        #[cfg(any(windows, target_os = "linux"))]
        self.batteries
            .retain(|_, (at, _)| at.elapsed() < std::time::Duration::from_secs(1));
        for widget in page.widgets {
            let area = rect(widget, w, h);
            // Czarne napisy na odwróconej stronie pozostają czarne.
            // Kolorowy tusz na panelu mono ma pełny kontrast.
            let ink = if display.mono && widget.color != [0; 3] {
                [255; 3]
            } else {
                widget.color
            };
            let content = match widget.kind {
                #[cfg(any(windows, target_os = "linux"))]
                Kind::Instrument(super::Instrument::Battery) if !widget.text.is_empty() => {
                    let (_, battery) = self
                        .batteries
                        .entry(widget.text.clone())
                        .or_insert_with(|| (instant, telemetry::battery(&widget.text)));
                    match *battery {
                        Some(value) => Content::Graphic(Graphic::Battery(value), ink),
                        None => Content::Text("—".into(), ink, false),
                    }
                }
                // Kolorowy ekran ma dość pikseli na zwykłe, gładkie pismo.
                Kind::Instrument(item) if !display.mono && widget.kind.is_text() => {
                    let text = self.effects.reading(item, snapshot);
                    Content::Text(text.map_or("—".into(), |t| steady(&t)), ink, false)
                }
                Kind::Instrument(_)
                | Kind::Gradient
                | Kind::Aurora
                | Kind::Motion(_)
                | Kind::Analog
                | Kind::Binary
                | Kind::Calendar
                | Kind::Moon
                | Kind::TrackBar
                | Kind::CpuGraph => match self.effects.graphic(widget.kind, snapshot, instant) {
                    Some(effect) => Content::Graphic(effect, ink),
                    None => {
                        let label = Effects::graph_metric(widget.kind)
                            .map(|m| steady(&snapshot.value(&Widget::new(m.kind()))))
                            .unwrap_or_else(|| "—".into());
                        Content::Text(label, ink, false)
                    }
                },
                Kind::Media if example && widget.text.is_empty() => {
                    Content::Media(Some(Arc::new(sample_picture(area.w, area.h))))
                }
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
                                        if example { Rgb::hue(pos) } else { Rgb(r, g, b) }
                                    });
                                [r, g, b]
                            })
                            .collect(),
                    )
                }
                Kind::TrackTime if display.mono && area.w <= 60 => {
                    // Na wąskim polu OLED mieści się tylko bieżąca chwila.
                    let text = snapshot.value(widget);
                    let now = text.split(" / ").next().unwrap_or_default();
                    Content::Text(now.to_owned(), ink, false)
                }
                kind if telemetry::Metric::from_kind(kind).is_some() => {
                    Content::Text(steady(&snapshot.value(widget)), ink, false)
                }
                _ => Content::Text(snapshot.value(widget), ink, false),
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
        // A one-bit panel cannot dim a text pixel. Apply image brightness
        // before composing the foreground, so letters keep their strokes.
        let exposure = if display.mono { layout.brightness } else { 100 };
        let background = shade(page.background, exposure);
        let finish_key = (display, layout.rotation, layout.brightness, offset);
        let mut scene = self.previous.take().unwrap_or_else(|| Scene {
            background,
            picture: RgbImage::new(0, 0),
            layers: vec![],
            finish: finish_key,
        });
        let mut dirty: Option<Rect> = None;
        if scene.background != background
            || scene.picture.dimensions() != (w, h)
            || scene.finish.0.mono != display.mono
            || (display.mono && scene.finish.2 != layout.brightness)
        {
            scene.picture = RgbImage::from_pixel(w, h, image::Rgb(background));
            scene.background = background;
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
                area.pixels(&mut scene.picture, |_, _, p| *p = background);
            }
        }
        // Recompose only damaged pixels. Reapply intersecting layers in
        // their original order so transparent media and text still overlap.
        if let Some(area) = dirty {
            for layer in &layers {
                if let Some(clip) = area.overlap(layer.area) {
                    self.draw(&mut scene.picture, layer, clip, display.mono, exposure);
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

    fn draw(&mut self, canvas: &mut RgbImage, layer: &Layer, clip: Rect, mono: bool, exposure: u8) {
        let area = layer.area;
        let centered = |w, h| Rect {
            x: area.x + area.w.saturating_sub(w) / 2,
            y: area.y + area.h.saturating_sub(h) / 2,
            w,
            h,
        };
        match &layer.content {
            Content::Graphic(effect @ Graphic::Graph(metric, _), ink)
                if area.w >= 100 && area.h >= 22 =>
            {
                let label_area = Rect {
                    w: area.w * 43 / 100,
                    h: (area.h * 2 / 3).clamp(10, 32),
                    ..area
                };
                let label_area = Rect {
                    y: area.y + (area.h - label_area.h) / 2,
                    ..label_area
                };
                let inset = (area.h / 6).min(12);
                let graph = Rect {
                    x: area.x + area.w / 2,
                    y: area.y + inset,
                    w: area.w - area.w / 2,
                    h: area.h - 2 * inset,
                };
                if let Some(region) = clip.overlap(label_area) {
                    let text = steady(&self.readings.value(&Widget::new(metric.kind())));
                    let label = Layer {
                        area: label_area,
                        content: Content::Text(text, *ink, false),
                    };
                    self.draw(canvas, &label, region, mono, exposure);
                }
                if let Some(region) = clip.overlap(graph) {
                    self.effects.draw(*effect, *ink, canvas, graph, region);
                }
            }
            Content::Graphic(effect, ink) => self.effects.draw(*effect, *ink, canvas, area, clip),
            Content::Media(Some(picture)) => {
                let bounds = centered(picture.width(), picture.height());
                if let Some(region) = clip.overlap(bounds) {
                    region.pixels(canvas, |x, y, dst| {
                        let p = picture.get_pixel(x - bounds.x, y - bounds.y);
                        blend(dst, shade([p[0], p[1], p[2]], exposure), p[3]);
                    });
                }
            }
            Content::Media(None) => {}
            Content::Strip(colors) => clip.pixels(canvas, |x, _, p| {
                *p = shade(colors[(x - area.x) as usize], exposure)
            }),
            Content::Text(text, color, opaque) => {
                if *opaque {
                    clip.pixels(canvas, |_, _, p| *p = [0; 3]);
                }
                let key = (area.w, area.h, mono, text.clone());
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
                    if let Some(mask) = text_mask(text, area.w, area.h, mono) {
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
    /// Opcjonalny licznik aktywności z silnika. Renderer sam nie śledzi
    /// klawiatury ani nie przechowuje kodów klawiszy.
    pub fn set_key_activity(&mut self, count: u32) {
        self.effects.keys = count;
    }
    /// Inspector values come from the composed frame, including missing sensors.
    pub fn layer_reading(&self, index: usize, kind: Kind) -> Option<String> {
        let layer = self.previous.as_ref()?.layers.get(index)?;
        match &layer.content {
            Content::Text(text, _, _) => {
                let shown = text.chars().filter(|c| *c != BLANK).take(64);
                Some(shown.map(|c| if c == '\n' { ' ' } else { c }).collect())
            }
            Content::Graphic(Graphic::Battery(b), _) => Some(format!("{}%", b.percent)),
            Content::Graphic(Graphic::Progress(p, n), _) if *n > 0 => {
                Some(format!("{:.0}%", 100. * f64::from(*p) / f64::from(*n)))
            }
            Content::Graphic(_, _) => {
                let sensor = match kind {
                    Kind::CpuGraph => Kind::CpuLoad,
                    Kind::Instrument(item) => item.local()?,
                    _ => return None,
                };
                self.readings
                    .reading(telemetry::Metric::from_kind(sensor)?)
                    .map(|r| r.text)
            }
            _ => None,
        }
    }
    /// One-shot previews and transfers must wait for every asynchronous source.
    pub fn media_ready(&self) -> bool {
        self.files.ready()
    }
    pub fn media_failed(&self, path: &str) -> bool {
        self.files.failed(path)
    }
}

/// Przykładowe zdjęcie dla kafelka z multimediami: słońce nad wzgórzami.
fn sample_picture(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let sun = ((u - 0.7) * w as f32).hypot((v - 0.32) * h as f32) < h as f32 * 0.15;
        let near = v > 0.72 + 0.12 * (u * 5. + 0.6).sin();
        let far = v > 0.55 + 0.1 * (u * 7. + 2.).sin();
        let [r, g, b] = match (near, far, sun) {
            (true, ..) => [24, 74, 68],
            (_, true, _) => [58, 120, 110],
            (_, _, true) => [255, 226, 150],
            _ => [(120. + 110. * v) as u8, 128, (190. - 60. * v) as u8],
        };
        image::Rgba([r, g, b, 255])
    })
}

fn shade(color: [u8; 3], brightness: u8) -> [u8; 3] {
    if brightness == 100 {
        color
    } else {
        color.map(|c| ((u16::from(c) * u16::from(brightness) + 50) / 100) as u8)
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
            if !d.mono || layout.brightness == 0 {
                p.0 = shade(p.0, layout.brightness);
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

/// The one-bit hardware frame is authoritative. Dithering anti-aliased
/// glyph edges creates broken strokes. Use whole bitmap pixels before
/// blending, while photographs keep their original luminance until finish().
fn text_mask(text: &str, w: u32, h: u32, mono: bool) -> Option<GrayImage> {
    if !mono {
        return mask(text, w, h);
    }
    let text = text.trim();
    if text.is_empty() || w == 0 || h == 0 {
        return None;
    }
    if let Some(clock) = pixel_time(text, w, h) {
        return Some(clock);
    }
    let text = &text.replace(BLANK, " ");
    if !text.contains('\n') && h >= 8 && w >= 5 {
        let mut fonts = crate::oled::render::Fonts::default();
        let count = text.chars().count().min(240);
        let visible = count.min(w as usize / 5);
        let mut line = text.chars().take(visible).collect::<String>();
        if visible < count && visible >= 4 {
            line = line.chars().take(visible - 3).collect();
            line.push_str("...");
        }
        let (size, multiplier) = [(20, 10), (15, 9), (13, 7), (10, 6), (8, 5)]
            .into_iter()
            .map(|(height, width)| {
                (
                    height,
                    (w / (width * visible as u32)).min(h / height).min(8),
                )
            })
            .max_by_key(|(size, scale)| size * scale)?;
        let glyphs = fonts.render(&line, crate::oled::Font::Pixel, size as u8);
        let width = glyphs.width() as u32;
        let height = glyphs.height() as u32;
        // Mixed scripts can be wider than Latin cells. Use the actual ink bounds.
        let multiplier = multiplier.min(w / width.max(1)).min(h / height.max(1));
        if multiplier >= 1 && width > 0 && height > 0 {
            return Some(GrayImage::from_fn(
                width * multiplier,
                height * multiplier,
                |x, y| {
                    image::Luma([
                        if glyphs.get((x / multiplier) as usize, (y / multiplier) as usize) {
                            255
                        } else {
                            0
                        },
                    ])
                },
            ));
        }
    }
    let mut image = mask(text, w, h)?;
    for value in image.as_mut() {
        *value = if *value >= 112 { 255 } else { 0 };
    }
    Some(image)
}

/// Tabular digits never change cell width as the seconds roll over.
/// The colon uses a single column so HH:MM:SS fits 128 columns at 3×.
fn pixel_time(text: &str, w: u32, h: u32) -> Option<GrayImage> {
    const DIGITS: [[u8; 7]; 10] = [
        [14, 17, 17, 17, 17, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [30, 1, 1, 14, 1, 1, 30],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 16, 30, 1, 1, 30],
        [14, 16, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 1, 14],
    ];
    let bytes = text.as_bytes();
    if !matches!(bytes.len(), 5 | 8)
        || !bytes.iter().enumerate().all(|(i, b)| {
            if i % 3 == 2 {
                *b == b':'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return None;
    }
    let width = if bytes.len() == 8 { 39 } else { 25 };
    let scale = (w / width).min(h / 7);
    if scale == 0 {
        return None;
    }
    let mut picture = GrayImage::new(width * scale, 7 * scale);
    let mut start = 0;
    for &byte in bytes {
        let (rows, columns) = if byte == b':' {
            ([0, 0, 1, 0, 1, 0, 0], 1)
        } else {
            (DIGITS[(byte - b'0') as usize], 5)
        };
        for (y, bits) in rows.into_iter().enumerate() {
            for x in 0..columns {
                if bits & (1 << (columns - 1 - x)) == 0 {
                    continue;
                }
                for row in 0..scale {
                    let i = (((y as u32 * scale + row) * width + start + x) * scale) as usize;
                    picture.as_mut()[i..i + scale as usize].fill(255);
                }
            }
        }
        start += columns + 1;
    }
    Some(picture)
}

/// Pozycje pustych miejsc po zamianie każdego na jednobajtowe zero.
fn blank_places(text: &str) -> impl Iterator<Item = usize> {
    let extra = BLANK.len_utf8() - 1;
    text.match_indices(BLANK)
        .enumerate()
        .map(move |(n, (at, _))| at - n * extra)
}

pub(super) fn mask(text: &str, w: u32, h: u32) -> Option<GrayImage> {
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
    // Puste miejsca mają szerokość zera, a pozostałe cyfry są równie szerokie.
    let sized = text.replace(BLANK, "0");
    glyphs.append(&[font], &TextStyle::new(&sized, 48., 0));
    let (a, b, c, d) = bounds(&glyphs);
    if c <= a || d <= b {
        return None;
    }
    let px = (48. * (w as f32 / (c - a)).min(h as f32 / (d - b)) * 0.94).clamp(2., 512.);
    glyphs.reset(&Default::default());
    glyphs.append(&[font], &TextStyle::new(&sized, px, 0));
    let (left, top, right, bottom) = bounds(&glyphs);
    let blanks: Vec<_> = blank_places(&text).collect();
    let is_blank = |at: usize| blanks.contains(&at);
    let mut mask = GrayImage::new(w.min((right - left) as u32), h.min((bottom - top) as u32));
    for g in glyphs
        .glyphs()
        .iter()
        .filter(|g| g.width != 0 && g.height != 0 && !is_blank(g.byte_offset))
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
    let clean = text.replace(['–', '—'], "-").replace(BLANK, " ");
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

#[cfg(test)]
mod pixel_tests {
    use super::*;
    #[test]
    fn native_clock_pixels_are_whole_stable_and_separated() {
        for text in ["00:00:00", "11:11:11", "23:59:59"] {
            let frame = text_mask(text, 128, 40, true).unwrap();
            assert_eq!(frame.dimensions(), (117, 21));
            assert!(frame.as_raw().iter().all(|v| matches!(*v, 0 | 255)));
            for y in 0..7 {
                for x in 0..39 {
                    let value = frame.get_pixel(x * 3, y * 3);
                    for i in 0..3 {
                        for j in 0..3 {
                            assert_eq!(frame.get_pixel(x * 3 + i, y * 3 + j), value);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn first_cpu_sample_is_a_readable_value_instead_of_a_stray_column() {
        let d = Display {
            width: 128,
            height: 40,
            mono: true,
            round: false,
        };
        let layout = Layout {
            widgets: vec![Widget::new(Kind::CpuGraph)],
            ..Default::default()
        };
        let mut engine = Renderer::default();
        let mut live = crate::oled::Live::default();
        live.stats.cpu = 0.25;
        let feeds = super::super::Feeds {
            stats: Some(std::time::Instant::now()),
            ..Default::default()
        };
        let first = engine.render_live(&layout, d, &live, feeds);
        assert_eq!(
            engine.layer_reading(0, Kind::CpuGraph).as_deref(),
            Some("CPU 25%")
        );
        let expected = Layout {
            widgets: vec![Widget {
                kind: Kind::Text,
                text: steady("CPU 25%"),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(first, Renderer::default().render(&expected, d));
        assert_eq!(first, engine.render_live(&layout, d, &live, feeds));
    }
    #[test]
    fn a_reading_keeps_its_size_and_place_for_any_number_of_digits() {
        assert_eq!(steady("CPU 5%"), "CPU \u{2007}\u{2007}5%");
        assert_eq!(steady("FPS 1440"), "FPS 1440");
        assert_eq!(steady("GPU —"), "GPU —");
        for (w, h, mono) in [(128, 40, true), (128, 20, true), (480, 160, false)] {
            let label = |mask: &GrayImage| {
                let wide = mask.width() * 3 / 10;
                let rows = mask.enumerate_pixels();
                let lit = rows.filter(|(x, _, p)| *x < wide && p[0] > 0);
                lit.map(|(x, y, _)| (x, y)).collect::<Vec<_>>()
            };
            let of = |text: &str| text_mask(&steady(text), w, h, mono).unwrap();
            let full = of("CPU 100%");
            for text in ["CPU 5%", "CPU 35%"] {
                let drawn = of(text);
                assert_eq!(drawn.dimensions(), full.dimensions(), "{text} {w}x{h}");
                assert_eq!(label(&drawn), label(&full), "{text} {w}x{h}");
            }
        }
    }

    #[test]
    fn dimming_media_does_not_break_one_bit_glyphs() {
        let d = Display {
            width: 128,
            height: 40,
            mono: true,
            round: false,
        };
        let mut layout = Layout {
            widgets: vec![Widget {
                kind: Kind::Text,
                text: "21:30:45".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut renderer = Renderer::default();
        let full = renderer.render(&layout, d).mono();
        assert!(full.contains(&255));
        layout.brightness = 35;
        assert_eq!(renderer.render(&layout, d).mono(), full);
        layout.brightness = 0;
        assert!(renderer.render(&layout, d).mono().iter().all(|v| *v == 0));
    }
    #[test]
    fn actual_mono_output_contains_the_exact_text_mask() {
        let target = Display {
            width: 128,
            height: 40,
            mono: true,
            round: false,
        };
        for text in ["16:37:37", "Poniedziałek", "CPU 35%"] {
            let widget = Widget {
                kind: Kind::Text,
                text: text.to_owned(),
                ..Default::default()
            };
            let layout = Layout {
                enabled: true,
                widgets: vec![widget],
                ..Default::default()
            };
            let expected = text_mask(text, 128, 40, true).unwrap();
            let frame = Renderer::default().render(&layout, target).mono();
            let (left, top) = ((128 - expected.width()) / 2, (40 - expected.height()) / 2);
            for (x, y, p) in expected.enumerate_pixels() {
                assert_eq!(frame[((top + y) * 128 + left + x) as usize], p[0]);
            }
        }
    }
}
