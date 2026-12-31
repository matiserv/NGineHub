//! "Add widget". Every element and ready-made view is drawn by the device
//! renderer with sample data, so the picture matches the finished layout.
use super::*;
use gpui::{div, img, rgb};
use ngine_core::oled::{Scene, Source as Sensor, SpectrumStyle, Symbol};
use screen::{Instrument as Part, MAX_PAGES, Page};
use std::time::Instant;

pub(super) const MAX_WIDGETS: usize = 64;
const MAX_MEDIA: usize = 4;
pub(super) const TINT: [u8; 3] = [67, 220, 183];
const WIDGET: (f32, f32) = (128., 64.);
const VIEW: (f32, f32) = (160., 80.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Views,
    Time,
    Computer,
    Sound,
    Motion,
    Shapes,
}

impl Group {
    const ALL: [Self; 6] = [
        Self::Views,
        Self::Time,
        Self::Computer,
        Self::Sound,
        Self::Motion,
        Self::Shapes,
    ];

    fn tab(self) -> (Self, &'static str, Icon) {
        let (name, symbol) = match self {
            Self::Views => (t!("screenui.group.views"), Icon::Screen),
            Self::Time => (t!("screenui.group.time"), Icon::Clock),
            Self::Computer => (t!("screenui.group.computer"), Icon::Dial),
            Self::Sound => (t!("screenui.group.sound"), Icon::Bars),
            Self::Motion => (t!("screenui.group.motion"), Icon::Motion),
            Self::Shapes => (t!("screenui.group.shapes"), Icon::Image),
        };
        (self, name, symbol)
    }

    /// Clocks and readings only need a new picture once a second.
    fn interval(self) -> Duration {
        Duration::from_millis(match self {
            Self::Views | Self::Sound | Self::Motion => 80,
            Self::Time | Self::Computer | Self::Shapes => 1000,
        })
    }

    /// `engine`: the display belongs to an engine that also knows the
    /// network, ChatMix, the microphone and typing.
    pub(super) fn kinds(self, display: Display, engine: bool) -> Vec<Kind> {
        use Kind::*;
        let part = |parts: &[Part]| parts.iter().copied().map(Instrument).collect::<Vec<_>>();
        let list = match self {
            Self::Views => Vec::new(),
            Self::Time => {
                let mut list = vec![
                    Clock,
                    ShortClock,
                    StackedClock,
                    Analog,
                    Binary,
                    Date,
                    LongDate,
                    Weekday,
                    Calendar,
                    Moon,
                    Uptime,
                ];
                list.extend(part(&[
                    Part::Ring(Sensor::Minute),
                    Part::Bar(Sensor::Day),
                    Part::Cells(Sensor::Year),
                ]));
                list
            }
            Self::Computer => {
                let mut list: Vec<_> = Metric::ALL.map(Metric::kind).to_vec();
                list.push(CpuGraph);
                list.extend(part(&[
                    Part::Graph(Sensor::Gpu),
                    Part::Gauge(Sensor::Cpu),
                    Part::Gauge(Sensor::GpuTemp),
                    Part::Ring(Sensor::Cpu),
                    Part::Column(Sensor::GpuTemp),
                    Part::Cells(Sensor::Gpu),
                    Part::Bar(Sensor::Memory),
                    Part::Battery,
                    Part::Value(Sensor::Download, true),
                    Part::Value(Sensor::Upload, true),
                    Part::Graph(Sensor::Download),
                    Part::Value(Sensor::Typing, true),
                ]));
                list
            }
            Self::Sound => {
                let mut list = vec![Track, Artist, TrackBar, TrackTime];
                list.extend(SpectrumStyle::ALL.map(|(s, _)| Instrument(Part::Spectrum(s))));
                list.extend(part(&[
                    Part::Bar(Sensor::Game),
                    Part::Bar(Sensor::Chat),
                    Part::Bar(Sensor::Mic),
                ]));
                list
            }
            Self::Motion => Scene::ALL.map(|(scene, _)| Motion(scene)).to_vec(),
            Self::Shapes => {
                let mut list = vec![Text, Media];
                if !display.mono {
                    list.extend([Rgb, Gradient, Aurora]);
                }
                list.extend(part(&[Part::Frame, Part::Line]));
                list.extend(Symbol::ALL.map(|(s, _)| Instrument(Part::Symbol(s))));
                list
            }
        };
        list.into_iter()
            .filter(|kind| engine || !kind.needs_engine())
            .collect()
    }
}

/// The complete gallery in Studio order, without rendering any thumbnails.
pub(crate) fn kinds(display: Display, engine: bool) -> impl Iterator<Item = Kind> {
    Group::ALL.into_iter().flat_map(move |group| group.kinds(display, engine))
}

/// The data a gauge can show on this display.
pub(crate) fn sensors(engine: bool) -> Vec<Sensor> {
    Sensor::ALL
        .into_iter()
        .filter(|s| engine || !Kind::Instrument(Part::Bar(*s)).needs_engine())
        .collect()
}

/// A name that also tells two gauges or two spectra apart.
pub(crate) fn title(kind: Kind) -> String {
    let find = |name: Option<&'static str>| localize(name.unwrap_or_default());
    match kind {
        Kind::Instrument(Part::Spectrum(style)) => {
            let name = SpectrumStyle::ALL.iter().find(|(s, _)| *s == style);
            let name = find(name.map(|(_, n)| *n));
            format!("{} · {name}", t!("oled.template.spectrum"))
        }
        Kind::Instrument(Part::Symbol(symbol)) => {
            let name = Symbol::ALL.iter().find(|(s, _)| *s == symbol);
            find(name.map(|(_, n)| *n)).to_owned()
        }
        Kind::Instrument(part) => match part.source() {
            None => part.label().to_owned(),
            Some(_) if part == Part::Battery => part.label().to_owned(),
            Some(Sensor::GpuTemp) => format!("{} · GPU °C", part.label()),
            Some(source) => format!("{} · {}", part.label(), source.label()),
        },
        kind => label(kind).to_owned(),
    }
}

/// Flat widgets do not start as a solid block over the whole page.
fn place(kind: Kind) -> (u16, u16, u16, u16) {
    match kind {
        Kind::Instrument(Part::Line) => (0, 475, 1000, 50),
        Kind::TrackBar | Kind::Instrument(Part::Bar(_)) => (0, 350, 1000, 300),
        Kind::Instrument(Part::Cells(_)) => (0, 300, 1000, 400),
        Kind::Instrument(Part::Battery) => (150, 200, 700, 600),
        _ => (0, 0, 1000, 1000),
    }
}

/// The widget exactly as it is added to a page.
pub(crate) fn fresh(kind: Kind, display: Display) -> Widget {
    let mut widget = Widget::new(kind);
    (widget.x, widget.y, widget.width, widget.height) = place(kind);
    if !display.mono && !kind.is_text() {
        widget.color = TINT;
    }
    if kind == Kind::Text {
        widget.text = t!("oled.template.sample").to_owned();
    }
    widget
}

enum Item {
    Widget(Kind),
    View(Page),
}

struct Card {
    name: String,
    item: Item,
    size: Thumb,
}

/// Size on the page, and the panel that the renderer draws for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Thumb {
    pub width: f32,
    pub height: f32,
    pub panel: Display,
    dpi: f32,
}

impl Thumb {
    /// Mono pixels are enlarged a whole number of times and stay sharp.
    /// A colour panel is drawn larger and averaged, so small text keeps the
    /// proportions that it has on the display.
    pub fn picture(&self, frame: screen::Frame) -> Arc<RenderImage> {
        let pixels = |side: f32| (side * self.dpi).round().max(1.) as u32;
        let (width, height) = (pixels(self.width), pixels(self.height));
        if self.panel.mono || width >= frame.width || height >= frame.height {
            return image(frame, width.div_ceil(self.panel.width));
        }
        let Some(full) = image::RgbImage::from_raw(frame.width, frame.height, frame.rgb) else {
            return image(screen::Frame::default(), 1);
        };
        let small = image::imageops::thumbnail(&full, width, height);
        let small = screen::Frame {
            width,
            height,
            rgb: small.into_raw(),
        };
        image(small, 1)
    }
}

pub(super) fn view(display: Display, dpi: f32) -> Thumb {
    let (w, h) = (display.width as f32, display.height as f32);
    let fit = |width: f32, height: f32| (width / w).min(height / h);
    let scale = fit(VIEW.0, VIEW.1).min(if display.mono { 1. } else { f32::MAX });
    let drawn = if display.mono {
        scale
    } else {
        fit(320., 240.).min(1.)
    };
    Thumb {
        width: w * scale,
        height: h * scale,
        panel: Display {
            width: (w * drawn).round().max(1.) as u32,
            height: (h * drawn).round().max(1.) as u32,
            ..display
        },
        dpi,
    }
}

fn sample(kind: Kind, display: Display, dpi: f32) -> Thumb {
    // Half the resolution shows single pixels, but a longer text needs room.
    let (width, height) = match (display.mono, kind.is_text()) {
        (true, false) => (64, 32),
        (true, true) => (128, 64),
        (false, _) => (256, 128),
    };
    Thumb {
        width: WIDGET.0,
        height: WIDGET.1,
        panel: Display {
            width,
            height,
            round: false,
            mono: display.mono,
        },
        dpi,
    }
}

struct Order {
    generation: u64,
    pages: Arc<Vec<(Layout, Thumb)>>,
}

struct Sheet {
    generation: u64,
    images: Vec<Arc<RenderImage>>,
    cost: Duration,
}

/// What the cards were made for. Any change makes a new set.
#[derive(Clone, Copy, PartialEq)]
struct Stock {
    group: Group,
    display: Display,
    engine: bool,
    dpi: f32,
}

pub(super) struct Gallery {
    pub group: Group,
    stock: Option<Stock>,
    cards: Vec<Card>,
    pages: Arc<Vec<(Layout, Thumb)>>,
    images: Vec<Arc<RenderImage>>,
    generation: u64,
    asked: Option<Instant>,
    cost: Duration,
    orders: mpsc::SyncSender<Order>,
    sheets: mpsc::Receiver<Sheet>,
}

impl Gallery {
    pub fn new() -> Self {
        let (orders, work) = mpsc::sync_channel::<Order>(1);
        let (out, sheets) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("Widget gallery".into())
            .spawn(move || {
                let mut renderer = screen::Renderer::default();
                while let Ok(order) = work.recv() {
                    let start = Instant::now();
                    let images = order
                        .pages
                        .iter()
                        .map(|(page, size)| size.picture(renderer.render_example(page, size.panel)))
                        .collect();
                    let sheet = Sheet {
                        generation: order.generation,
                        images,
                        cost: start.elapsed(),
                    };
                    if out.send(sheet).is_err() {
                        break;
                    }
                }
            });
        Self {
            group: Group::Views,
            stock: None,
            cards: Vec::new(),
            pages: Arc::default(),
            images: Vec::new(),
            generation: 0,
            asked: None,
            cost: Duration::ZERO,
            orders,
            sheets,
        }
    }

    /// Takes a finished sheet and orders the next one. Returns the pictures
    /// that are no longer shown.
    pub fn refresh(&mut self, display: Display, engine: bool, dpi: f32) -> Vec<Arc<RenderImage>> {
        let mut old = Vec::new();
        let group = self.group;
        let stock = Stock {
            group,
            display,
            engine,
            dpi,
        };
        if self.stock != Some(stock) {
            self.stock = Some(stock);
            self.generation += 1;
            self.asked = None;
            old = std::mem::take(&mut self.images);
            self.cards = cards(group, display, engine, dpi);
            let pages = self.cards.iter().map(|card| {
                let page = match &card.item {
                    Item::View(page) => page.clone(),
                    Item::Widget(kind) => Page {
                        widgets: vec![fresh(*kind, display)],
                        ..Page::default()
                    },
                };
                let layout = Layout {
                    enabled: true,
                    widgets: page.widgets,
                    background: page.background,
                    ..Default::default()
                };
                (layout, card.size)
            });
            self.pages = Arc::new(pages.collect());
        }
        if let Ok(sheet) = self.sheets.try_recv()
            && sheet.generation == self.generation
        {
            old.extend(std::mem::replace(&mut self.images, sheet.images));
            self.cost = sheet.cost;
        }
        // Leave most of one core free even on a slow computer.
        let pause = group.interval().max(self.cost * 4);
        if self.asked.is_none_or(|at| at.elapsed() >= pause)
            && self
                .orders
                .try_send(Order {
                    generation: self.generation,
                    pages: self.pages.clone(),
                })
                .is_ok()
        {
            self.asked = Some(Instant::now());
        }
        old
    }

    pub fn close(&mut self) -> Vec<Arc<RenderImage>> {
        self.stock = None;
        std::mem::take(&mut self.images)
    }
}

fn cards(group: Group, display: Display, engine: bool, dpi: f32) -> Vec<Card> {
    if group == Group::Views {
        return screen::views(display, engine)
            .into_iter()
            .map(|page| Card {
                name: page.name.clone(),
                item: Item::View(page),
                size: view(display, dpi),
            })
            .collect();
    }
    group
        .kinds(display, engine)
        .into_iter()
        .map(|kind| Card {
            name: title(kind),
            item: Item::Widget(kind),
            size: sample(kind, display, dpi),
        })
        .collect()
}

pub(crate) fn has_room(widgets: &[Widget], kind: Kind) -> bool {
    let media = widgets.iter().filter(|w| w.kind == Kind::Media).count();
    widgets.len() < MAX_WIDGETS && (kind != Kind::Media || media < MAX_MEDIA)
}

/// Backgrounds go under everything. Other widgets land in the middle.
pub(crate) fn insert(widgets: &mut Vec<Widget>, mut widget: Widget) -> usize {
    if matches!(widget.kind, Kind::Gradient | Kind::Aurora) {
        widgets.insert(0, widget);
        return 0;
    }
    if !widgets.is_empty() {
        widget.x = 250 + widget.x / 2;
        widget.y = 250 + widget.y / 2;
        widget.width /= 2;
        widget.height = (widget.height / 2).max(50);
    }
    widgets.push(widget);
    widgets.len() - 1
}

impl Studio {
    fn add_widget(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if !has_room(&self.draft.widgets, kind) {
            return;
        }
        let mut widget = fresh(kind, self.target.2);
        if kind == Kind::Instrument(Part::Battery)
            && let [only] = crate::status::shown(cx).as_slice()
        {
            widget.text = ngine_core::telemetry::battery_key(&only.key);
        }
        self.field = None;
        self.selected = insert(&mut self.draft.widgets, widget);
        cx.notify();
    }

    fn add_view(&mut self, page: &Page, cx: &mut Context<Self>) {
        let name: String = page.name.chars().take(64).collect();
        if !self.draft.widgets.is_empty() && !self.draft.add_page(name.clone()) {
            return;
        }
        self.draft.page_name = name;
        self.draft.background = page.background;
        self.draft.widgets.clone_from(&page.widgets);
        self.changed_page();
        cx.notify();
    }

    pub(super) fn gallery(&self, cx: &mut Context<Self>) -> gpui::Div {
        let gallery = &self.gallery;
        let views = gallery.group == Group::Views;
        let page_ready = self.draft.widgets.is_empty() || self.draft.page_count() < MAX_PAGES;
        let note = if views && !page_ready {
            Some(t!("screenui.pages_full"))
        } else if views && !self.draft.widgets.is_empty() {
            Some(t!("screenui.view_hint"))
        } else if !views && self.draft.widgets.len() >= MAX_WIDGETS {
            Some(t!("screenui.full"))
        } else {
            None
        };
        let width = if views { VIEW.0 } else { WIDGET.0 };
        let tiles = gallery.cards.iter().enumerate().map(|(i, card)| {
            let enabled = match &card.item {
                Item::View(_) => page_ready,
                Item::Widget(kind) => has_room(&self.draft.widgets, *kind),
            };
            let picture = gallery.images.get(i).map(|picture| {
                img(picture.clone())
                    .w(px(card.size.width))
                    .h(px(card.size.height))
                    .rounded_sm()
            });
            tile_box(format!("gallery-{:?}-{i}", gallery.group), false, cx)
                .when(!enabled, |v| v.opacity(0.45))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let Some(card) = v.gallery.cards.get(i) else {
                        return;
                    };
                    match &card.item {
                        Item::Widget(kind) => {
                            let kind = *kind;
                            v.add_widget(kind, cx);
                        }
                        Item::View(page) => {
                            let page = page.clone();
                            v.add_view(&page, cx);
                        }
                    }
                }))
                .child(
                    column()
                        .w(px(width))
                        .gap_1()
                        .items_center()
                        .child(
                            row()
                                .w_full()
                                .h(px(card.size.height))
                                .justify_center()
                                .rounded_md()
                                .bg(rgb(0))
                                .overflow_hidden()
                                .children(picture),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .text_size(px(12.))
                                .truncate()
                                .child(card.name.clone()),
                        ),
                )
        });
        let tiles: Vec<_> = tiles.collect();
        card(t!("screenui.new"))
            .child(local_tabs(
                "gallery-tabs",
                gallery.group,
                Group::ALL.map(Group::tab),
                cx,
                |v, group, cx| {
                    v.gallery.group = group;
                    cx.notify();
                },
            ))
            .children(note.map(hint))
            .child(row().flex_wrap().gap_2().children(tiles))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANELS: [Display; 3] = [
        Display {
            width: 128,
            height: 40,
            round: false,
            mono: true,
        },
        Display {
            width: 480,
            height: 480,
            round: true,
            mono: false,
        },
        Display {
            width: 320,
            height: 240,
            round: false,
            mono: false,
        },
    ];

    #[test]
    fn the_gallery_offers_every_widget_once_with_its_own_name() {
        for display in PANELS {
            let mut kinds = Vec::new();
            for group in Group::ALL {
                let names: Vec<_> = cards(group, display, true, 1.)
                    .into_iter()
                    .map(|card| card.name)
                    .collect();
                assert!(!names.is_empty());
                for (i, name) in names.iter().enumerate() {
                    assert!(!name.trim().is_empty(), "{group:?} {i}");
                    assert!(!names[..i].contains(name), "{group:?} {name}");
                }
                kinds.extend(group.kinds(display, true));
            }
            let unique: std::collections::HashSet<_> = kinds.iter().collect();
            assert_eq!(unique.len(), kinds.len());
            assert_eq!(kinds.contains(&Kind::Gradient), !display.mono);
            for (scene, _) in Scene::ALL {
                assert!(kinds.contains(&Kind::Motion(scene)));
            }
        }
    }

    #[test]
    fn displays_without_the_engine_never_offer_data_they_cannot_get() {
        for group in Group::ALL {
            let kinds = group.kinds(PANELS[1], false);
            assert!(kinds.iter().all(|kind| !kind.needs_engine()), "{group:?}");
        }
        assert!(!sensors(false).contains(&Sensor::Download));
        assert!(sensors(true).contains(&Sensor::Download));
    }

    #[test]
    fn every_widget_picture_shows_something_on_each_panel() {
        for display in PANELS {
            let mut renderer = screen::Renderer::default();
            for group in Group::ALL {
                for kind in group.kinds(display, true) {
                    let page = Layout {
                        widgets: vec![fresh(kind, display)],
                        ..Default::default()
                    };
                    let size = sample(kind, display, 1.);
                    let frame = renderer.render_example(&page, size.panel);
                    let lit = frame.rgb.chunks(3).filter(|p| *p != [0, 0, 0]).count();
                    // Pong, stars and rain can be sparse in their first frame.
                    assert!(lit > 3, "{kind:?} {display:?}: {lit}");
                }
            }
        }
    }

    #[test]
    fn pictures_keep_the_shape_of_the_display() {
        for display in PANELS {
            for dpi in [1., 1.25, 2.] {
                let size = view(display, dpi);
                let picture = size.picture(screen::Frame {
                    width: size.panel.width,
                    height: size.panel.height,
                    rgb: vec![9; (size.panel.width * size.panel.height * 3) as usize],
                });
                let drawn = picture.size(0);
                let ratio = drawn.width.0 as f32 / drawn.height.0 as f32;
                assert!((ratio - size.width / size.height).abs() < 0.05);
                assert!(size.width <= VIEW.0 && size.height <= VIEW.1);
                let shape = display.width as f32 / display.height as f32;
                assert!((size.width / size.height - shape).abs() < 0.02);
            }
        }
    }
}
