//! ScreenNGine editor. Drafts remain local until Apply. The preview uses the
//! device renderer on a dedicated thread, including circular clipping and mono.
use crate::{
    Navigation,
    field::{FieldEditor, text_field},
    widgets::*,
};
use gpui::{AnyView, App, Context, PathPromptOptions, RenderImage, prelude::*, px};
use ngine_core::i18n::label as localize;
use ngine_core::{
    config::Rgb,
    screen::{self, Display, Kind, Layout, Widget},
    t,
    telemetry::Metric,
};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

pub(crate) const PAGE: &str = "screenngine";
type Hook = (&'static str, fn(), fn());
static HOOKS: OnceLock<&'static [Hook]> = OnceLock::new();
pub fn drivers(drivers: &'static [Hook]) {
    let _ = HOOKS.set(drivers);
}
pub(crate) fn start_driver(id: &str) {
    for &(brand, start, _) in HOOKS.get().copied().unwrap_or_default() {
        if brand == id {
            start();
        }
    }
}
pub(crate) struct Running;
impl Running {
    pub(crate) fn start() -> Self {
        for &(id, start, _) in HOOKS.get().copied().unwrap_or_default() {
            if crate::login::allows(id) {
                start();
            }
        }
        Self
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        for &(id, _, stop) in HOOKS.get().copied().unwrap_or_default() {
            if crate::login::allows(id) {
                stop();
            }
        }
    }
}

fn options(display: Display) -> Vec<Kind> {
    use Kind::*;
    let mut list = vec![
        Clock, Analog, Binary, Date, Text, Media, Track, Artist, TrackBar, TrackTime, CpuGraph,
    ];
    list.extend(Metric::ALL.map(Metric::kind));
    use ngine_core::oled::Source as Sensor;
    use screen::Instrument as Part;
    list.extend([
        Instrument(Part::Bar(Sensor::Memory)),
        Instrument(Part::Ring(Sensor::Cpu)),
        Instrument(Part::Graph(Sensor::Gpu)),
        Instrument(Part::Battery),
        Instrument(Part::Frame),
        Instrument(Part::Line),
    ]);
    if !display.mono {
        list.extend([Gradient, Aurora, Rgb]);
    }
    list.extend(
        ngine_core::oled::Scene::ALL
            .into_iter()
            .map(|(scene, _)| Motion(scene)),
    );
    list
}
fn label(k: Kind) -> &'static str {
    match k {
        Kind::Instrument(part) => part.label(),
        Kind::Analog => t!("oled.item.analog"),
        Kind::Binary => t!("oled.template.binary"),
        Kind::CpuGraph => t!("screenui.graph"),
        Kind::Gradient => t!("screenui.gradient"),
        Kind::Aurora => t!("screenui.aurora"),
        Kind::Artist => t!("oled.track.artist"),
        Kind::TrackBar => t!("oled.item.track_progress"),
        Kind::TrackTime => t!("oled.item.track_time"),
        Kind::Motion(scene) => localize(
            ngine_core::oled::Scene::ALL
                .iter()
                .find(|(s, _)| *s == scene)
                .map_or("", |(_, name)| *name),
        ),
        Kind::Text => t!("screenui.text"),
        Kind::Clock => t!("screenui.clock"),
        Kind::Date => t!("screenui.date"),
        Kind::Media => t!("screenui.media"),
        Kind::Track => t!("screenui.music"),
        Kind::Rgb => t!("screenui.sync"),
        metric => Metric::from_kind(metric)
            .expect("all non-metric widgets have labels")
            .label(),
    }
}
type Target = (String, String, Display);
fn targets() -> Vec<Target> {
    let mut list = screen::displays();
    if list.is_empty() {
        for (width, height, round, mono) in [
            (480, 480, true, false),
            (160, 43, false, true),
            (320, 240, false, false),
            (128, 40, false, true),
        ] {
            list.push((
                format!("demo/{width}"),
                t!("screenui.preview").into(),
                Display {
                    width,
                    height,
                    round,
                    mono,
                },
            ));
        }
    }
    list
}
fn caption(target: &Target) -> String {
    let (id, name, d) = target;
    let suffix = if id.starts_with("demo/") {
        format!(" · {} × {}", d.width, d.height)
    } else {
        format!(" · {:06x}", ngine_core::chatmix::route_key(id) & 0xffffff)
    };
    format!("{name}{suffix}")
}

mod canvas;
use crate::DeviceKind;

/// Optional read-only import of layouts created before ScreenNGine.
/// Providers cannot mount another editor or take control of the canvas.
#[derive(Clone, Copy)]
pub struct Source {
    pub provider: &'static str,
    pub id: fn(&str) -> String,
    /// The provider can accept temporary app content for an approved display.
    pub app_content: bool,
    pub legacy: fn(DeviceKind) -> Option<ngine_core::oled::Display>,
}
static SOURCES: OnceLock<&'static [Source]> = OnceLock::new();
pub fn sources(list: &'static [Source]) {
    let _ = SOURCES.set(list);
}

fn importer(id: &str, cx: &App) -> Option<(Source, DeviceKind)> {
    let devices = crate::device_items(cx);
    let displays = screen::displays();
    // Legacy page engines address a role. Never bind a second display of that
    // role to the first one. Each can still use a layout keyed by its exact ID.
    for source in SOURCES.get().copied().unwrap_or_default() {
        let eligible: Vec<_> = devices
            .iter()
            .filter(|item| item.connected && item.report.entry.id == source.provider)
            .filter_map(|item| {
                let key = (source.id)(item.report.device.instance.as_deref()?);
                displays
                    .iter()
                    .any(|d| d.0 == key)
                    .then_some((key, item.report.device.kind))
            })
            .collect();
        if let Some((_, kind)) = eligible.iter().find(|e| e.0 == id)
            && eligible.iter().filter(|e| e.1 == *kind).count() == 1
        {
            return Some((*source, *kind));
        }
    }
    None
}

fn supports_app_content(id: &str, cx: &App) -> bool {
    let devices = crate::device_items(cx);
    SOURCES
        .get()
        .copied()
        .unwrap_or_default()
        .iter()
        .any(|source| {
            source.app_content
                && devices.iter().any(|item| {
                    item.connected
                        && item.report.entry.id == source.provider
                        && item
                            .report
                            .device
                            .instance
                            .as_deref()
                            .is_some_and(|instance| (source.id)(instance) == id)
                })
        })
}

pub(crate) fn link<P: 'static>(
    _kind: DeviceKind,
    instance: &str,
    cx: &mut Context<P>,
) -> Option<gpui::AnyElement> {
    if instance.is_empty() {
        return None;
    }

    let ids = screen::display_ids(instance);
    if ids.is_empty() {
        return None;
    }
    let nav = cx.global::<Navigation>().clone();
    let target = if let [only] = ids.as_slice() {
        only.clone()
    } else {
        instance.to_owned()
    };
    Some(button_with(
        "display-studio",
        Icon::Screen,
        t!("screenui.title"),
        true,
        cx,
        move |_, _| nav.screen(target.clone()),
    ))
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Canvas,
    Settings,
}

struct Preview {
    readings: Vec<Option<String>>,
    dots: Option<Arc<screen::Frame>>,
    revision: u64,
    image: Arc<RenderImage>,
    failed: bool,
    thumbnails: Vec<Arc<RenderImage>>,
    samples: Vec<(Kind, Arc<RenderImage>)>,
}

#[derive(Default)]
struct Drafts(std::collections::VecDeque<(String, Cached)>);
struct Cached {
    before: Layout,
    draft: Layout,
    existed: bool,
    imported: Option<usize>,
}
impl gpui::Global for Drafts {}

struct Studio {
    controls: Controls<Self>,
    target: Target,
    chosen: bool,
    uploading: bool,
    mode: Mode,
    imported: Option<usize>,
    damaged: bool,
    existed: bool,
    draft: Layout,
    before: Layout,
    selected: usize,
    new_kind: Kind,
    notice: Option<&'static str>,
    request: mpsc::SyncSender<(u64, Layout, Display, bool)>,
    frames: mpsc::Receiver<Preview>,
    image: Option<Preview>,
    thumbnails: Vec<Arc<RenderImage>>,
    samples: Vec<(Kind, Arc<RenderImage>)>,
    revision: u64,
    tick: bool,
    lease_checked: Option<std::time::Instant>,
    overridden: bool,
    width: f32,
    native_size: bool,
    dpi: f32,
    grab: Option<canvas::Grab>,
    history: Vec<Layout>,
    last_edit: Option<std::time::Instant>,
    observed: Layout,
}

impl std::ops::Deref for Studio {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Studio {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

fn image(frame: screen::Frame) -> Arc<RenderImage> {
    let pixels = image::RgbaImage::from_fn(frame.width, frame.height, |x, y| {
        let i = 3 * ((y * frame.width + x) as usize);
        image::Rgba([frame.rgb[i + 2], frame.rgb[i + 1], frame.rgb[i], 255])
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

/// A close can leave the host running in the tray. Prevent on_release
/// from restoring a draft the user has just discarded.
pub(crate) fn discard(view: &AnyView, cx: &mut App) {
    if cx.has_global::<Drafts>() {
        cx.global_mut::<Drafts>().0.clear();
    }
    if let Ok(studio) = view.clone().downcast::<Studio>() {
        studio.update(cx, |v, _| v.chosen = false);
    }
}

pub(crate) fn dirty(view: &AnyView, cx: &App) -> bool {
    cx.try_global::<Drafts>().is_some_and(|d| !d.0.is_empty())
        || view.clone().downcast::<Studio>().is_ok_and(|studio| {
            let v = studio.read(cx);
            v.chosen && !v.target.0.starts_with("demo/") && v.draft != v.before
        })
}

pub(crate) fn mount(_nav: Navigation, cx: &mut App) -> AnyView {
    if !cx.has_global::<Drafts>() {
        cx.set_global(Drafts::default());
    }
    cx.new(|cx| {
        let (request, work) = mpsc::sync_channel::<(u64, Layout, Display, bool)>(1);
        let (out, frames) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("ScreenNGine preview".into())
            .spawn(move || {
                let mut engine = screen::Renderer::default();
                let mut samples = screen::Renderer::default();
                let mut last_samples = None::<std::time::Instant>;
                while let Ok((revision, mut layout, display, refresh)) = work.recv() {
                    layout.enabled = true;
                    let frame = engine.render(&layout, display);
                    if frame.width == 0
                        || frame.height == 0
                        || frame.rgb.len() != frame.width as usize * frame.height as usize * 3
                    {
                        continue;
                    }
                    let failed = layout.widgets.iter().any(|w| {
                        w.kind == Kind::Media && !w.text.is_empty() && engine.media_failed(&w.text)
                    });
                    let thumbnails = if refresh && layout.page_count() > 1 {
                        let scale = (132. / display.width as f32)
                            .min(74. / display.height as f32)
                            .min(1.);
                        let small = Display {
                            width: (display.width as f32 * scale).max(1.) as u32,
                            height: (display.height as f32 * scale).max(1.) as u32,
                            ..display
                        };
                        (0..layout.page_count())
                            .map(|i| image(samples.render_page(&layout, small, i)))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let samples = if refresh
                        || last_samples.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
                    {
                        last_samples = Some(std::time::Instant::now());
                        let small = Display {
                            width: 100,
                            height: 50,
                            round: false,
                            mono: display.mono,
                        };
                        canvas::quick(display)
                            .into_iter()
                            .map(|kind| {
                                let mut w = Widget::new(kind);
                                if !display.mono {
                                    w.color = [67, 220, 183];
                                }
                                let preview = Layout {
                                    enabled: true,
                                    widgets: vec![w],
                                    ..Default::default()
                                };
                                (kind, image(samples.render(&preview, small)))
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let dots =
                        (frame.width * frame.height <= 16384).then(|| Arc::new(frame.clone()));
                    let readings = layout
                        .widgets
                        .iter()
                        .enumerate()
                        .map(|(i, w)| engine.layer_reading(i, w.kind))
                        .collect();
                    if out
                        .send(Preview {
                            revision,
                            readings,
                            dots,
                            image: image(frame),
                            failed,
                            thumbnails,
                            samples,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
        let options = targets();
        let wanted = crate::selected_device(cx);
        let target = options
            .iter()
            .find(|t| Some(t.0.as_str()) == wanted)
            .or_else(|| {
                options.first().filter(|t| {
                    wanted.is_none() && (options.len() == 1 || t.0.starts_with("demo/"))
                })
            })
            .cloned();
        let mut studio = Studio {
            controls: Controls::new(cx),
            target: (String::new(), String::new(), options[0].2),
            chosen: false,
            mode: Mode::Canvas,
            imported: None,
            damaged: false,
            existed: false,
            before: Layout::default(),
            draft: Layout::default(),
            observed: Layout::default(),
            selected: 0,
            new_kind: Kind::Track,
            uploading: false,
            notice: None,
            request,
            frames,
            image: None,
            thumbnails: Vec::new(),
            samples: Vec::new(),
            tick: false,
            lease_checked: None,
            overridden: false,
            revision: 0,
            width: 0.,
            native_size: false,
            dpi: 1.,
            grab: None,
            history: Vec::new(),
            last_edit: None,
        };
        if let Some(target) = target {
            studio.choose(target, cx);
        }
        // Device registration can finish just before the inventory is published.
        // Retry legacy lookup only when a new inventory arrives and no edits exist.
        cx.observe_global::<crate::directory::Directory>(|v: &mut Studio, cx| {
            if v.chosen
                && !v.existed
                && !v.damaged
                && v.imported.is_none()
                && v.draft == v.before
                && importer(&v.target.0, cx).is_some()
            {
                v.reset(cx);
                cx.notify();
            }
        })
        .detach();
        cx.on_release(|studio: &mut Studio, cx| studio.remember(cx))
            .detach();
        studio
    })
    .into()
}
fn arrange(widgets: &mut [Widget]) {
    let count = widgets.len();
    for (i, w) in widgets.iter_mut().enumerate() {
        w.x = 0;
        w.width = 1000;
        w.y = (i * 1000 / count) as u16;
        w.height = (((i + 1) * 1000 / count) as u16) - w.y;
    }
}
fn rgb_value([r, g, b]: [u8; 3]) -> Rgb {
    Rgb(r, g, b)
}

impl Studio {
    fn remember(&mut self, cx: &mut App) {
        if !self.chosen || self.target.0.starts_with("demo/") {
            return;
        }
        let drafts = &mut cx.global_mut::<Drafts>().0;
        drafts.retain(|d| d.0 != self.target.0);
        if self.before != self.draft {
            drafts.push_front((
                self.target.0.clone(),
                Cached {
                    before: self.before.clone(),
                    draft: self.draft.clone(),
                    existed: self.existed,
                    imported: self.imported,
                },
            ));
        }
    }

    fn choose(&mut self, target: Target, cx: &mut Context<Self>) {
        self.remember(cx);
        self.chosen = true;
        self.samples.clear();
        self.native_size = false;
        self.lease_checked = None;
        self.overridden = false;
        self.target = target;
        self.reset(cx);
        let drafts = &mut cx.global_mut::<Drafts>().0;
        if let Some(i) = drafts.iter().position(|d| d.0 == self.target.0)
            && let Some((_, cached)) = drafts.remove(i)
        {
            self.draft = cached.draft.clone();
            self.observed = self.draft.clone();
            self.before = cached.before.clone();
            self.existed = cached.existed;
            self.imported = cached.imported;
        }
        self.mode = Mode::Canvas;
        self.new_kind = if self.target.2.mono {
            Kind::Clock
        } else {
            Kind::Gradient
        };
    }

    fn reset(&mut self, cx: &App) {
        let saved = screen::read_saved(&self.target.0);
        self.damaged = saved.is_err();
        self.existed = matches!(saved, Ok(Some(_)));
        self.imported = None;
        let display = self.target.2;
        self.draft = match saved {
            Ok(Some(layout)) => layout,
            Ok(None)
                if let Some((source, kind)) = importer(&self.target.0, cx)
                    && let Some(previous) = (source.legacy)(kind)
                    && let Some((layout, skipped)) = screen::import::import_oled(
                        &previous,
                        (display.width as usize, display.height as usize),
                    ) =>
            {
                self.imported = Some(skipped);
                layout
            }
            Err(_) => screen::saved(&self.target.0),
            Ok(None) => screen::initial(&self.target.0),
        };
        self.before = self.draft.clone();
        self.observed = self.draft.clone();
        self.history.clear();
        self.last_edit = None;
        self.changed_page();
        self.notice = None;
    }

    fn changed_page(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.selected = 0;
        self.field = None;
        self.grab = None;
        self.image = None;
        self.thumbnails.clear();
    }

    fn pick_log(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = answer.await
                && let Some(file) = files.first()
            {
                let result = screen::set_fps_log(Some(file));
                let _ = this.update(cx, |v, cx| {
                    v.notice = result.err().map(|_| t!("screenui.bad"));
                    cx.notify();
                });
            }
        })
        .detach();
    }
    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let index = self.selected;
        let id = self.target.0.clone();
        let before = self.draft.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = answer.await
                && let Some(file) = files.first()
            {
                let _ = this.update(cx, |v, cx| {
                    if v.target.0 == id
                        && v.draft == before
                        && let Some(w) = v.draft.widgets.get_mut(index)
                    {
                        w.text = file.to_string_lossy().into_owned();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    fn edit_widget(&self, cx: &mut Context<Self>) -> gpui::Div {
        let widgets = &self.draft.widgets;
        let options = options(self.target.2);
        let mut view = column()
            .gap_3()
            .child(select(
                "widget-new",
                t!("screenui.new"),
                label(self.new_kind),
                options.iter().map(|&kind| label(kind).into()).collect(),
                self,
                cx,
                move |v, i, _| v.new_kind = options[i],
            ))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(button(
                        "widget-add",
                        t!("screenui.add"),
                        widgets.len() < 64
                            && (self.new_kind != Kind::Media
                                || widgets.iter().filter(|w| w.kind == Kind::Media).count() < 4),
                        cx,
                        |v: &mut Self, cx| {
                            v.field = None;
                            v.selected = v.draft.widgets.len();
                            let mut w = Widget::new(v.new_kind);
                            if w.kind == Kind::Instrument(screen::Instrument::Battery)
                                && let [only] = crate::status::shown(cx).as_slice()
                            {
                                w.text = ngine_core::telemetry::battery_key(&only.key);
                            }
                            if v.selected > 0 {
                                w.y = 500;
                                w.height = 500;
                            }
                            v.draft.widgets.push(w);
                            cx.notify();
                        },
                    ))
                    .child(button(
                        "widget-arrange",
                        t!("screenui.arrange"),
                        !widgets.is_empty(),
                        cx,
                        |v: &mut Self, cx| {
                            arrange(&mut v.draft.widgets);
                            cx.notify();
                        },
                    )),
            );
        let Some(w) = widgets.get(self.selected) else {
            return view;
        };
        view = view.child(divider()).child(card_title(label(w.kind)));
        use ngine_core::oled::Source as Sensor;
        use screen::Instrument as Part;
        if let Kind::Instrument(
            part @ (Part::Bar(source) | Part::Graph(source) | Part::Ring(source)),
        ) = w.kind
        {
            let sources = [
                Sensor::Cpu,
                Sensor::Memory,
                Sensor::Gpu,
                Sensor::GpuTemp,
                Sensor::Download,
                Sensor::Upload,
                Sensor::Minute,
                Sensor::Day,
                Sensor::Year,
            ];
            view = view.child(select(
                "layer-source",
                t!("oled.item.value"),
                source.name(),
                sources.iter().map(|s| s.name().into()).collect(),
                self,
                cx,
                move |v, i, _| {
                    if let Some(w) = v.draft.widgets.get_mut(v.selected) {
                        w.kind = Kind::Instrument(match part {
                            Part::Bar(_) => Part::Bar(sources[i]),
                            Part::Ring(_) => Part::Ring(sources[i]),
                            _ => Part::Graph(sources[i]),
                        });
                    }
                },
            ));
        }
        if w.kind == Kind::Instrument(Part::Battery) {
            let choices = crate::status::shown(cx);
            let mut labels: Vec<gpui::SharedString> = vec![t!("screenui.native_battery").into()];
            let mut ids = vec![String::new()];
            for source in choices {
                ids.push(ngine_core::telemetry::battery_key(&source.key));
                labels.push(source.text().into());
            }
            let name: gpui::SharedString = ids
                .iter()
                .position(|id| id == &w.text)
                .map(|i| labels[i].clone())
                .unwrap_or_else(|| t!("screenui.offline").into());
            view = view.child(select(
                "battery-source",
                t!("oled.item.battery"),
                name,
                labels,
                self,
                cx,
                move |v, i, _| {
                    if let Some(w) = v.draft.widgets.get_mut(v.selected) {
                        w.text.clone_from(&ids[i]);
                    }
                },
            ));
        }
        if w.kind == Kind::Text {
            let index = self.selected;
            view = view.child(text_field(
                format!("value-{index}"),
                &w.text,
                t!("screenui.text"),
                self,
                cx,
                move |v, text, _| {
                    if let Some(w) = v.draft.widgets.get_mut(index) {
                        w.text = text;
                    }
                },
            ));
        }
        if w.kind == Kind::Fps {
            view = view.child(hint(t!("screenui.feed"))).child(button(
                "pick-screen-log",
                t!("screenui.log"),
                true,
                cx,
                Self::pick_log,
            ));
            if let Some(log) = screen::fps_log() {
                view = view
                    .child(hint(
                        log.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ))
                    .child(button(
                        "screen-clear-log",
                        t!("screenui.forget"),
                        true,
                        cx,
                        |v: &mut Self, cx| {
                            v.notice = screen::set_fps_log(None).err().map(|_| t!("screenui.fail"));
                            cx.notify();
                        },
                    ));
            }
        }
        if w.kind == Kind::Media {
            view = view
                .child(button(
                    "pick-screen-file",
                    t!("screenui.file"),
                    true,
                    cx,
                    Self::pick_file,
                ))
                .child(hint(
                    std::path::Path::new(&w.text)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ));
        }
        if !self.target.2.mono && w.kind != Kind::Media {
            view = view.child(
                row()
                    .gap_2()
                    .child(hint(t!("screenui.color")))
                    .child(color_field(
                        "widget-color",
                        rgb_value(w.color),
                        self,
                        cx,
                        |v, Rgb(r, g, b), _| {
                            if let Some(w) = v.draft.widgets.get_mut(v.selected) {
                                w.color = [r, g, b];
                            }
                        },
                    )),
            );
        }
        for (i, (name, n)) in [
            (t!("screenui.xt"), w.x),
            (t!("screenui.yt"), w.y),
            (t!("screenui.width"), w.width),
            (t!("screenui.height"), w.height),
        ]
        .into_iter()
        .enumerate()
        {
            view = view.child(slider(
                format!("coord-{i}"),
                name,
                n as f32 / 1000.,
                format!("{:.1}%", n as f32 / 10.),
                GOOD,
                self,
                cx,
                move |v, p, _| {
                    let Some(w) = v.draft.widgets.get_mut(v.selected) else {
                        return;
                    };
                    let n = (p * 1000.).round() as u16;
                    match i {
                        0 => {
                            w.x = n.min(999);
                            w.width = w.width.min(1000 - w.x);
                        }
                        1 => {
                            w.y = n.min(999);
                            w.height = w.height.min(1000 - w.y);
                        }
                        2 => w.width = n.clamp(1, 1000 - w.x),
                        _ => w.height = n.clamp(1, 1000 - w.y),
                    }
                },
            ));
        }
        view.child(
            row()
                .flex_wrap()
                .gap_2()
                .child(button(
                    "widget-top",
                    t!("screenui.up"),
                    self.selected + 1 < widgets.len(),
                    cx,
                    |v: &mut Self, cx| {
                        v.field = None;
                        let w = v.draft.widgets.remove(v.selected);
                        v.selected = v.draft.widgets.len();
                        v.draft.widgets.push(w);
                        cx.notify();
                    },
                ))
                .child(button(
                    "widget-remove",
                    t!("screenui.delete"),
                    true,
                    cx,
                    |v: &mut Self, cx| {
                        v.field = None;
                        v.draft.widgets.remove(v.selected);
                        v.selected = v.selected.saturating_sub(1);
                        cx.notify();
                    },
                )),
        )
    }
    fn settings(&self, cx: &mut Context<Self>) -> gpui::Div {
        let rotation = self.draft.rotation;
        let apps = supports_app_content(&self.target.0, cx);
        card(t!("screenui.display_settings"))
            .max_w(px(720.))
            .when(apps, |view| {
                view.child(switch_enabled(
                    "screen-app-content",
                    t!("oled.sdk"),
                    t!("oled.sdk_hint"),
                    self.draft.app_content,
                    self.draft.enabled && !self.damaged,
                    cx,
                    |v: &mut Self, _| {
                        if v.draft.enabled {
                            v.draft.app_content = !v.draft.app_content;
                        }
                    },
                ))
            })
            .child(slider(
                "screen-light",
                if self.target.2.mono {
                    t!("screenui.mono_luma")
                } else {
                    t!("screenui.brightness")
                },
                self.draft.brightness as f32 / 100.,
                format!("{}%", self.draft.brightness),
                GOOD,
                self,
                cx,
                |v, n, _| v.draft.brightness = (n * 100.).round() as u8,
            ))
            .child(select(
                "rotation",
                t!("screenui.orientation"),
                format!("{rotation}°"),
                ["0°", "90°", "180°", "270°"].map(Into::into).to_vec(),
                self,
                cx,
                |v, i, _| v.draft.rotation = i as u16 * 90,
            ))
            .when(!self.target.2.mono, |v| {
                v.child(
                    row()
                        .gap_2()
                        .child(hint(t!("screenui.background")))
                        .child(color_field(
                            "background",
                            rgb_value(self.draft.background),
                            self,
                            cx,
                            |v, Rgb(r, g, b), _| v.draft.background = [r, g, b],
                        )),
                )
            })
            .child(switch(
                "screen-alerts",
                t!("screenui.notify"),
                t!("screenui.priority"),
                self.draft.notifications,
                cx,
                |v: &mut Self, cx| {
                    v.draft.notifications = !v.draft.notifications;
                    cx.notify();
                },
            ))
            .child(switch(
                "screen-shift",
                t!("screenui.shift"),
                t!("screenui.shift_help"),
                self.draft.burn_in_shift,
                cx,
                |v: &mut Self, cx| {
                    v.draft.burn_in_shift = !v.draft.burn_in_shift;
                    cx.notify();
                },
            ))
            .when(cfg!(windows), |v| {
                v.child(slider(
                    "screen-blank",
                    t!("screenui.blank"),
                    self.draft.blank_after as f32 / 60.,
                    if self.draft.blank_after == 0 {
                        t!("screenui.never").to_owned()
                    } else {
                        format!("{} min", self.draft.blank_after)
                    },
                    GOOD,
                    self,
                    cx,
                    |v, n, _| v.draft.blank_after = (n * 60.).round() as u16,
                ))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evenly_arranged_rows_fit_exactly_without_overlapping() {
        for n in 1..=64 {
            let mut widgets = vec![Widget::default(); n];
            arrange(&mut widgets);
            assert!(widgets.windows(2).all(|p| p[0].y + p[0].height == p[1].y));
            assert_eq!(
                widgets.last().unwrap().height + widgets.last().unwrap().y,
                1000
            );
        }
    }
}
