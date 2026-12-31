//! Hub editor and observer for the game overlay. Standalone integrations
//! never create an OS window or register shortcuts for this tool.
pub(crate) mod background;
mod content;
mod editor;
mod paint;
mod performance;
#[cfg(test)]
mod tests;

use crate::widgets::*;
use background::Runtime;
pub(crate) use background::{battery_update, saved, start};
use gpui::{
    AnyView, App, Context, Div, Global, IntoElement, Render, RenderImage, Window, div, img,
    prelude::*, px, rgb,
};
use ngine_core::{
    device::Battery,
    osd::{Game, Layout, Settings, Widget},
    t,
};
use ngine_platform::moments::{self as platform, overlay::Placement};
use std::{path::PathBuf, sync::Arc, time::Instant};

pub(crate) const PAGE: &str = "hub-overlay";

#[derive(Clone, Debug)]
pub(crate) struct Power {
    pub key: String,
    pub name: String,
    pub headset: bool,
    pub value: Battery,
    pub expires: Instant,
}

fn placement(l: &Layout) -> Placement {
    Placement {
        monitor: l.monitor.clone(),
        corner: l.corner,
        margin: l.margin,
        scale: l.scale,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Layout,
    Widgets,
    Games,
    Keys,
}

#[derive(Clone, Default)]
struct Draft {
    options: Settings,
    selected: Option<usize>,
    tab: Tab,
    example: bool,
}
impl Global for Draft {}

struct Editor {
    controls: Controls<Self>,
    saved: Settings,
    draft: Draft,
    isolated: bool,
    monitors: Vec<String>,
    microphones: Vec<(String, String)>,
    candidates: Option<Vec<platform::Window>>,
    areas: Vec<(PathBuf, [u32; 2])>,
    notice: Option<&'static str>,
    painter: paint::Painter,
    preview: Option<(paint::Panel, Arc<RenderImage>)>,
    warning: background::Health,
    broken: bool,
    busy: bool,
}
impl std::ops::Deref for Editor {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

pub(crate) fn mount(cx: &mut App) -> AnyView {
    start(cx);
    cx.new(|cx: &mut Context<Editor>| {
        let rt = cx.try_global::<Runtime>();
        let isolated = rt.is_none();
        let broken = rt.is_some_and(|rt| rt.broken);
        let warning = rt.map(|rt| rt.health).unwrap_or_default();
        let saved = rt.map(|r| r.settings.clone()).unwrap_or_else(|| {
            let mut s = Settings {
                enabled: true,
                ..Default::default()
            };
            s.default_layout.bar = true;
            s.default_layout.performance = true;
            s.default_layout.scope = ngine_core::osd::Scope::Both;
            s.default_layout.memory_gb = true;
            s.default_layout.frames = ngine_core::osd::FrameMetric::ALL.to_vec();
            s.games.push(Game {
                path: r"C:\Games\Orbit\Orbit.exe".into(),
                layout: None,
                csv: None,
            });
            s
        });
        let draft = cx.try_global::<Draft>().cloned().unwrap_or_else(|| Draft {
            options: saved.clone(),
            example: isolated,
            ..Default::default()
        });
        let mut editor = Editor {
            controls: Controls::new(cx),
            draft,
            saved,
            isolated,
            broken,
            warning,
            monitors: vec![],
            microphones: vec![],
            areas: vec![],
            candidates: None,
            notice: None,
            painter: Default::default(),
            preview: None,
            busy: false,
        };
        cx.on_release(|v: &mut Editor, cx| {
            cx.set_global(v.draft.clone());
            if let Some((_, old)) = v.preview.take() {
                cx.drop_image(old, None);
            }
        })
        .detach();
        if !isolated {
            cx.observe_global::<Runtime>(|v, cx| {
                let rt = cx.global::<Runtime>();
                v.warning = rt.health;
                v.broken = rt.broken;
                v.saved = rt.settings.clone();
                cx.notify();
            })
            .detach();
        }
        editor.discover(false, cx);
        editor
    })
    .into()
}

impl Editor {
    fn game(&self) -> Option<&Game> {
        self.draft
            .selected
            .and_then(|i| self.draft.options.games.get(i))
    }
    fn layout(&self) -> &Layout {
        self.draft.options.layout(self.game())
    }
    fn edit(&mut self) -> &mut Layout {
        let s = &mut self.draft.options;
        if let Some(i) = self.draft.selected {
            s.games[i]
                .layout
                .get_or_insert_with(|| s.default_layout.clone())
        } else {
            &mut s.default_layout
        }
    }
    fn change_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.menu = None;
        self.draft.tab = tab;
        self.candidates = None;
        if tab == Tab::Widgets || tab == Tab::Layout {
            self.discover(false, cx);
        }
    }
    fn discover(&mut self, windows: bool, cx: &mut Context<Self>) {
        if self.isolated {
            self.monitors = vec![r"\\.\DISPLAY1".into(), r"\\.\DISPLAY2".into()];
            self.microphones = vec![("demo".into(), "Arctis Nova".into())];
            if windows {
                self.candidates = Some(vec![platform::Window {
                    hwnd: 1,
                    pid: 1,
                    started: 1,
                    path: r"C:\Games\Apex\Arena.exe".into(),
                    class: "Demo".into(),
                    title: "Arena".into(),
                }]);
            }
            return;
        }
        cx.spawn(async move |view, cx| {
            let (monitors, mics, windows) = cx
                .background_spawn(async move {
                    let mics = ngine_core::osd_sources::Reader::default().microphones();
                    (
                        platform::overlay::monitors(),
                        mics,
                        windows.then(platform::windows),
                    )
                })
                .await;
            let _ = view.update(cx, |v, cx| {
                v.monitors = monitors;
                v.microphones = mics;
                if let Some(windows) = windows
                    && v.draft.tab == Tab::Games
                {
                    v.areas = windows
                        .iter()
                        .filter_map(|w| Some((w.path.clone(), platform::overlay::area(w)?)))
                        .collect();
                    v.candidates = Some(windows);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.broken {
            return;
        }
        self.notice = None;
        let next = self.draft.options.clone();
        if !next.valid() {
            self.notice = Some(t!("osd.invalid"));
            return;
        }
        if self.isolated {
            self.saved = next;
            return;
        }
        let old = self.saved.clone();
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { next.save(&old).map(|_| next) })
                .await;
            let failed = result.is_err();
            if let Ok(settings) = result {
                cx.update(|cx| {
                    cx.global_mut::<Runtime>().settings = settings;
                    background::configure(cx);
                });
            }
            let _ = view.update(cx, |v, cx| {
                v.busy = false;
                if failed {
                    v.notice = Some(t!("osd.save_error"));
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let options = &self.draft.options;
        let mut actions = row().gap_2().flex_none();
        if self.busy {
            actions = actions.child(hint(t!("moments.updating")));
        } else if self.broken || self.notice == Some(t!("osd.save_error")) {
            actions = actions.child(button_with(
                "osd-reload",
                Icon::Refresh,
                t!("osd.reload"),
                true,
                cx,
                |v, cx| {
                    if let Ok(settings) = Settings::load() {
                        v.draft = Draft {
                            options: settings.clone(),
                            ..Default::default()
                        };
                        v.saved = settings.clone();
                        v.notice = None;
                        let rt = cx.global_mut::<Runtime>();
                        rt.broken = false;
                        rt.settings = settings;
                        background::configure(cx);
                    }
                },
            ));
        } else if options != &self.saved {
            actions = actions
                .child(button(
                    "osd-cancel",
                    t!("profiles.cancel"),
                    true,
                    cx,
                    |v, _| {
                        v.draft.options = v.saved.clone();
                        v.draft.selected = None;
                        v.notice = None;
                        v.menu = None;
                        v.candidates = None;
                    },
                ))
                .child(primary(
                    "osd-save",
                    Icon::Save,
                    t!("studio.save"),
                    cx,
                    Self::save,
                ));
        }
        let mut body = column()
            .gap_3()
            .child(heading(t!("osd.title"), t!("osd.intro")).child(actions))
            .child(panel_box().child(switch(
                "osd-enable",
                t!("osd.enable"),
                t!("osd.help"),
                options.enabled,
                cx,
                |v, _| {
                    v.draft.options.enabled = !v.draft.options.enabled;
                },
            )));
        if self.broken {
            body = body.child(banner(t!("osd.broken")));
        }
        if self.warning.unavailable || self.warning.failed {
            body = body.child(warning(t!("osd.blocked")));
        }
        for (i, key) in [self.saved.visibility_key, self.saved.performance_key]
            .into_iter()
            .enumerate()
        {
            if self.warning.keys[i] {
                body = body.child(warning(t!("osd.busy", key_name(key))));
            }
        }
        if let Some(msg) = self.notice {
            body = body.child(banner(msg));
        }
        body.child(local_tabs(
            "osd-tabs",
            self.draft.tab,
            [
                (Tab::Layout, t!("osd.layout"), Icon::Grid),
                (Tab::Widgets, t!("osd.widgets"), Icon::Graph),
                (Tab::Games, t!("osd.games"), Icon::Gamepad),
                (Tab::Keys, t!("osd.keys"), Icon::Keyboard),
            ],
            cx,
            Self::change_tab,
        ))
    }
}

fn key_name(n: u8) -> String {
    if n == 0 {
        t!("osd.none").to_owned()
    } else {
        format!("Ctrl + Alt + F{n}")
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = panel_page().child(self.header(cx));
        if matches!(self.draft.tab, Tab::Layout | Tab::Widgets)
            && !self.draft.options.games.is_empty()
        {
            body = body.child(self.scope(cx));
        }
        let (section, view) = match self.draft.tab {
            Tab::Layout => ("osd-layout", self.appearance(window, cx)),
            Tab::Widgets => ("osd-widgets", self.widgets(cx)),
            Tab::Games => ("osd-games", self.games(cx)),
            Tab::Keys => ("osd-keys", self.keys(cx)),
        };
        device_page(section, body.child(view)).track_focus(&self.focus)
    }
}
