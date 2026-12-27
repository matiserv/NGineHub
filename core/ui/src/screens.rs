//! ScreenNGine editor. Drafts remain local until Apply. The preview uses the
//! device renderer on a dedicated thread, including circular clipping and mono.
use crate::{
    Navigation,
    field::{FieldEditor, text_field},
    widgets::*,
};
use gpui::{
    AnyView, App, Context, PathPromptOptions, Render, RenderImage, Window, div, img, prelude::*,
    px, rgb,
};
use ngine_core::{
    config::Rgb,
    screen::{self, Display, Kind, Layout, Widget},
    t,
};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

pub(crate) const PAGE: &str = "screenngine";
type Hook = (fn(), fn());
static HOOKS: OnceLock<&'static [Hook]> = OnceLock::new();
pub fn drivers(drivers: &'static [Hook]) {
    let _ = HOOKS.set(drivers);
}
pub(crate) struct Running;
impl Running {
    pub(crate) fn start() -> Self {
        for (start, _) in HOOKS.get().copied().unwrap_or_default() {
            start();
        }
        Self
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        for (_, stop) in HOOKS.get().copied().unwrap_or_default() {
            stop();
        }
    }
}

const OPTIONS: [Kind; 12] = [
    Kind::Clock,
    Kind::Date,
    Kind::Text,
    Kind::Media,
    Kind::Track,
    Kind::Rgb,
    Kind::CpuLoad,
    Kind::CpuTemp,
    Kind::GpuLoad,
    Kind::GpuTemp,
    Kind::Ram,
    Kind::Fps,
];
fn label(k: Kind) -> &'static str {
    match k {
        Kind::Text => t!("screenui.text"),
        Kind::Clock => t!("screenui.clock"),
        Kind::Date => t!("screenui.date"),
        Kind::Media => t!("screenui.media"),
        Kind::Track => t!("screenui.music"),
        Kind::Rgb => t!("screenui.sync"),
        Kind::CpuLoad => t!("screenui.cpu"),
        Kind::GpuLoad => t!("screenui.gpu"),
        Kind::Ram => t!("screenui.ram"),
        Kind::GpuTemp => "GPU °C",
        Kind::CpuTemp => "CPU °C",
        Kind::Fps => "FPS",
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
        String::new()
    } else {
        format!(" · {:06x}", ngine_core::chatmix::route_key(id) & 0xffffff)
    };
    format!(
        "{} · {} × {} · {}{}",
        name,
        d.width,
        d.height,
        if d.mono {
            t!("screenui.mono")
        } else {
            t!("screenui.color")
        },
        suffix
    )
}

type Preview = (Display, Arc<RenderImage>, bool);
struct Studio {
    controls: Controls<Self>,
    target: Target,
    draft: Layout,
    before: Layout,
    selected: usize,
    new_kind: Kind,
    notice: Option<&'static str>,
    request: mpsc::SyncSender<(Layout, Display)>,
    frames: mpsc::Receiver<Preview>,
    image: Option<Preview>,
    tick: bool,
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

pub(crate) fn mount(_nav: Navigation, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let (request, work) = mpsc::sync_channel::<(Layout, Display)>(1);
        let (out, frames) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("ScreenNGine preview".into())
            .spawn(move || {
                let mut engine = screen::Renderer::default();
                while let Ok((mut layout, display)) = work.recv() {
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
                    let pixels = image::RgbaImage::from_fn(frame.width, frame.height, |x, y| {
                        let i = 3 * ((y * frame.width + x) as usize);
                        image::Rgba([frame.rgb[i + 2], frame.rgb[i + 1], frame.rgb[i], 255])
                    });
                    if out
                        .send((
                            display,
                            Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])),
                            failed,
                        ))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        let target = targets().remove(0);
        let draft = screen::saved(&target.0);
        Studio {
            controls: Controls::new(cx),
            target,
            before: draft.clone(),
            draft,
            selected: 0,
            new_kind: Kind::Track,
            notice: None,
            request,
            frames,
            image: None,
            tick: false,
        }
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
    fn reset(&mut self, target: Target) {
        self.draft = screen::saved(&target.0);
        self.before = self.draft.clone();
        self.target = target;
        self.selected = 0;
        self.field = None;
        self.notice = None;
        self.image = None;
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
        let mut view = card(t!("screenui.layers"))
            .child(select(
                "widget-new",
                t!("screenui.new"),
                label(self.new_kind),
                OPTIONS.iter().map(|&kind| label(kind).into()).collect(),
                self,
                cx,
                |v, i, _| v.new_kind = OPTIONS[i],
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
        let options: Vec<gpui::SharedString> = widgets
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{} · {}", i + 1, label(w.kind)).into())
            .collect();
        view = view.child(divider()).child(select(
            "widget-choice",
            t!("screenui.choose"),
            options[self.selected].clone(),
            options,
            self,
            cx,
            |v, i, _| {
                v.field = None;
                v.selected = i;
            },
        ));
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
        if w.kind != Kind::Media {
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
    fn main(&self, cx: &mut Context<Self>) -> gpui::Div {
        let d = self.target.2;
        let targets = targets();
        let demo = self.target.0.starts_with("demo/");
        let connected = targets.iter().any(|t| t.0 == self.target.0);
        let mut view = card(t!("screenui.preview")).child(select(
            "display",
            t!("screenui.display"),
            caption(&self.target),
            targets.iter().map(|t| caption(t).into()).collect(),
            self,
            cx,
            move |v, i, _| {
                if !v.target.0.starts_with("demo/") && v.draft != v.before {
                    v.notice = Some(t!("screenui.dirty"));
                    return;
                }
                if let Some(target) = targets.get(i) {
                    v.reset(target.clone());
                }
            },
        ));
        if !connected {
            view = view.child(hint(t!("screenui.offline")));
        } else if demo {
            view = view.child(hint(t!("screenui.empty")));
        } else if screen::overridden(&self.target.0) {
            view = view.child(hint(t!("screenui.busy")));
        }
        if let Some((_, image, failed)) = &self.image {
            let scale = 294. / d.width.max(d.height) as f32;
            view = view.child(
                div().flex().justify_center().items_center().py_2().child(
                    div()
                        .overflow_hidden()
                        .bg(rgb(0))
                        .when(d.round, |v| v.rounded_full())
                        .child(
                            img(image.clone())
                                .w(px(scale * d.width as f32))
                                .h(px(scale * d.height as f32)),
                        ),
                ),
            );
            if *failed {
                view = view.child(hint(t!("screenui.bad")));
            }
        }
        let rotation = self.draft.rotation;
        view = view
            .child(switch(
                "screen-enable",
                t!("screenui.use"),
                t!("screenui.missing"),
                self.draft.enabled,
                cx,
                |v: &mut Self, cx| {
                    v.draft.enabled = !v.draft.enabled;
                    cx.notify();
                },
            ))
            .child(slider(
                "screen-light",
                t!("screenui.brightness"),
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
            .child(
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
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(button(
                        "save-layout",
                        t!("screenui.save"),
                        connected && !demo && self.draft.valid(),
                        cx,
                        |v: &mut Self, cx| {
                            v.notice = Some(if screen::save(&v.target.0, &v.draft).is_ok() {
                                v.before = v.draft.clone();
                                t!("screenui.ok")
                            } else {
                                t!("screenui.fail")
                            });
                            cx.notify();
                        },
                    ))
                    .child(button(
                        "reload-layout",
                        t!("screenui.reset"),
                        true,
                        cx,
                        |v: &mut Self, cx| {
                            v.reset(v.target.clone());
                            cx.notify();
                        },
                    )),
            );
        if let Some(note) = self.notice
            && (note != t!("screenui.ok") || self.draft == self.before)
        {
            view = view.child(hint(note));
        }
        view
    }
}
impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.tick {
            if let Ok(image) = self.frames.try_recv()
                && image.0 == self.target.2
            {
                self.image = Some(image);
            }
            if self.draft.valid() {
                let _ = self.request.try_send((self.draft.clone(), self.target.2));
            }
            self.tick = true;
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let _ = view.update(cx, |v, cx| {
                    v.tick = false;
                    cx.notify();
                });
            })
            .detach();
        }
        device_page(
            "screens",
            panel_page()
                .child(heading("ScreenNGine", t!("screenui.lead")))
                .child(
                    row()
                        .items_start()
                        .gap_4()
                        .flex_wrap()
                        .child(div().flex_1().min_w(px(322.)).child(self.main(cx)))
                        .child(div().flex_1().min_w(px(322.)).child(self.edit_widget(cx))),
                ),
        )
        .track_focus(&self.focus)
        .on_key_down(cx.listener(|v, e, _, cx| {
            if v.field_key(e, cx) {
                cx.stop_propagation();
            }
        }))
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
