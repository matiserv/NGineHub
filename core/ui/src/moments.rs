//! Recorder controls and library. Window discovery only runs on an explicit
//! request. Simulation has neither a controller nor access to shell actions.
mod background;
mod games;
mod library;
pub(crate) use library::date;
mod overlay;
mod performance;
mod player;
#[cfg(debug_assertions)]
mod preview;

use crate::widgets::*;
use gpui::{
    AnyView, App, Context, Div, IntoElement, Render, Task, Window, div, prelude::*, px, rgb,
};
use ngine_core::{
    moments::{Clip, Config, Controller, Failure, Game, Kind, Snapshot, Status},
    t,
};
use ngine_platform::moments::{self as platform, Window as Candidate};

pub(crate) use background::start;
pub(crate) fn observer(cx: &App) -> Option<Controller> {
    cx.try_global::<background::Runtime>()
        .map(|r| r.controller.clone())
}
pub(crate) const PAGE: &str = "hub-moments";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Games,
    Library,
    Settings,
}

#[derive(Default)]
enum Editor {
    #[default]
    List,
    Choose(Vec<Candidate>),
    Game {
        draft: Game,
        window: String,
    },
}

struct Clips {
    controls: Controls<Self>,
    microphones: Vec<(String, String)>,
    controller: Option<Controller>,
    state: Snapshot,
    tab: Tab,
    editor: Editor,
    playback: Option<player::Playback>,
    search: Option<Task<()>>,
    options: Config,
    applying: Option<Task<()>>,
    confirm_game: Option<usize>,
    confirm_clip: Option<String>,
    pinned: bool,
    shown: usize,
    notice: Option<&'static str>,
}

impl std::ops::Deref for Clips {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Clips {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

pub(crate) fn mount(cx: &mut App) -> AnyView {
    // A module-only or SDK launch can open its first full window here.
    start(cx);
    cx.new(|cx: &mut Context<Clips>| {
        let runtime = cx.try_global::<background::Runtime>();
        let controller = runtime.map(|r| r.controller.clone());
        let state = runtime.map(|r| r.snapshot.clone()).unwrap_or_default();
        let clips = Clips {
            controls: Controls::new(cx),
            microphones: vec![],
            controller,
            options: state.config.clone(),
            state,
            tab: Tab::Games,
            editor: Editor::List,
            playback: None,
            search: None,
            applying: None,
            confirm_game: None,
            confirm_clip: None,
            pinned: false,
            shown: library::PAGE_SIZE,
            notice: None,
        };
        cx.on_release(|v: &mut Clips, cx| v.close_player(cx))
            .detach();
        if let Some(controller) = &clips.controller {
            controller.refresh();
            cx.observe_global::<background::Runtime>(|view, cx| {
                let snapshot = &cx.global::<background::Runtime>().snapshot;
                if view.options == view.state.config {
                    view.options = snapshot.config.clone();
                }
                view.state = snapshot.clone();
                cx.notify();
            })
            .detach();
        }
        #[cfg(debug_assertions)]
        if clips.controller.is_none() {
            let mut clips = clips;
            preview::populate(&mut clips);
            return clips;
        }
        clips
    })
    .into()
}

pub(crate) fn label(status: Status) -> &'static str {
    match status {
        Status::Off => t!("moments.off"),
        Status::Waiting => t!("moments.waiting"),
        Status::Starting => t!("moments.starting"),
        Status::Buffering => t!("moments.buffering"),
        Status::Saving => t!("moments.saving"),
        Status::Paused => t!("moments.paused"),
        Status::Failed => t!("moments.failed"),
    }
}

fn message(error: Failure) -> &'static str {
    match error {
        Failure::Playback => t!("moments.error.playback"),
        Failure::Export => t!("moments.error.export"),
        Failure::Config => t!("moments.error.config"),
        Failure::Storage => t!("moments.error.storage"),
        Failure::Full => t!("moments.error.full"),
        Failure::Audio => t!("moments.error.audio"),
        Failure::Video => t!("moments.error.video"),
        Failure::Version => t!("moments.error.version"),
        Failure::Process => t!("moments.error.process"),
        Failure::Window => t!("moments.error.window"),
        Failure::Save => t!("moments.error.save"),
        Failure::Busy => t!("moments.error.busy"),
        Failure::Empty => t!("moments.error.empty"),
        Failure::Library => t!("moments.error.library"),
    }
}

fn hotkey(fkey: u8) -> String {
    format!("Ctrl + Shift + F{fkey}")
}

fn mic_state(data: &Snapshot) -> Option<bool> {
    data.config
        .games
        .iter()
        .any(|g| g.enabled && g.microphone.is_some())
        .then_some(data.mic_muted)
}

fn mode(automatic: bool) -> &'static str {
    if automatic {
        t!("moments.auto")
    } else {
        t!("moments.manual")
    }
}

fn badge(label: impl Into<gpui::SharedString>, color: u32) -> Div {
    row()
        .flex_none()
        .px_2()
        .py_1()
        .gap_1p5()
        .rounded_md()
        .text_xs()
        .text_color(rgb(color))
        .bg(faded(color, 0.1))
        .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
        .child(label.into())
}

impl Clips {
    fn select(&mut self, tab: Tab, _: &mut Context<Self>) {
        self.menu = None;
        self.tab = tab;
        self.notice = None;
        self.confirm_game = None;
        self.confirm_clip = None;
        if tab == Tab::Library
            && let Some(control) = &self.controller
        {
            control.refresh();
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let active = matches!(state.status, Status::Buffering | Status::Saving);
        let color = match state.status {
            Status::Buffering => GOOD,
            Status::Saving | Status::Starting => ACCENT,
            Status::Paused | Status::Failed => WARNING,
            _ => TEXT_DIM,
        };
        let mut right = row().gap_2().flex_none();
        if self.controller.is_none() {
            right = right.child(badge(t!("hub.sync.stats_demo"), CHAT));
        }
        right = right.child(badge(label(state.status), color));
        if let Some(muted) = mic_state(state) {
            let (symbol, text) = if muted {
                (Icon::MicOff, t!("moments.unmute"))
            } else {
                (Icon::Mic, t!("moments.mute"))
            };
            right = right.child(icon_button(
                "clip-mute",
                symbol,
                text,
                true,
                cx,
                move |v, _| {
                    if let Some(recorder) = &v.controller {
                        recorder.mute(!muted);
                    } else {
                        v.state.mic_muted = !muted;
                    }
                },
            ));
        }
        if state.paused || state.config.games.iter().any(|g| g.enabled) {
            let (symbol, text) = if state.paused {
                (Icon::Play, t!("moments.resume"))
            } else {
                (Icon::Pause, t!("moments.pause"))
            };
            right = right.child(button_with(
                "moments-pause",
                symbol,
                text,
                true,
                cx,
                |view, _| {
                    if let Some(control) = &view.controller {
                        control.pause(!view.state.paused);
                    } else {
                        view.state.paused = !view.state.paused;
                        view.state.status = if view.state.paused {
                            Status::Paused
                        } else {
                            Status::Waiting
                        };
                    }
                },
            ));
        }
        let note = if active {
            format!(
                "{} · {} s · {} · {}",
                state.game,
                state.buffered_ms / 1000,
                mode(state.automatic),
                hotkey(state.config.fkey)
            )
        } else {
            t!("moments.intro").to_owned()
        };
        let tabs = tab_bar(
            &[
                (Tab::Games, t!("moments.games"), Icon::Gamepad, ""),
                (Tab::Library, t!("moments.library"), Icon::Film, ""),
                (Tab::Settings, t!("moments.options"), Icon::Gear, ""),
            ],
            self.tab,
            cx,
            Self::select,
        );
        let mut body = column()
            .gap_3()
            .child(heading(t!("moments.title"), note).child(right))
            .child(tabs);
        if state.hotkey_busy {
            body = body.child(banner(t!("moments.key_busy", hotkey(state.config.fkey))));
        }
        if state.mic_hotkey_busy {
            body = body.child(banner(t!("moments.mic_busy")));
        }
        if mic_state(state) == Some(true) {
            body = body.child(warning(t!("moments.muted")));
        }
        if let Some(failure) = state.error {
            body = body.child(banner(message(failure)));
        }
        if let Some(notice) = self.notice {
            body = body.child(warning(notice));
        }
        if self.applying.is_some() {
            body = body.child(hint(t!("moments.updating")));
        }
        body
    }

    fn applied(&mut self, config: Config, tab: Tab) {
        // A draft on another tab may contain unsaved permissions. Applying
        // general settings must never grant them or discard the draft.
        if tab == Tab::Games {
            self.options.games = config.games;
            self.editor = Editor::List;
            self.confirm_game = None;
            self.search = None;
        } else {
            self.options = config;
        }
        self.notice = None;
    }

    // Only close the form once the recorder service acknowledges this exact
    // configuration. If storage is unavailable, the draft remains editable.
    fn apply(&mut self, config: Config, cx: &mut Context<Self>) {
        if self.applying.is_some() {
            return;
        }
        self.notice = None;
        if !config.valid() {
            self.notice = Some(message(Failure::Config));
            return;
        }
        let tab = self.tab;
        let Some(controller) = self.controller.clone() else {
            self.state.config = config.clone();
            self.applied(config, tab);
            return;
        };
        if config == self.state.config {
            self.applied(config, tab);
            return;
        }
        controller.configure(config.clone());
        self.applying = Some(cx.spawn(async move |view, cx| {
            for _ in 0..50 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                let state = controller.snapshot();
                if state.config == config {
                    let _ = view.update(cx, |view, cx| {
                        view.state = state;
                        view.applied(config, tab);
                        view.applying = None;
                        cx.notify();
                    });
                    return;
                }
            }
            let _ = view.update(cx, |view, cx| {
                view.notice = Some(message(Failure::Config));
                view.applying = None;
                cx.notify();
            });
        }));
    }
}

impl Render for Clips {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.playback.is_some() {
            return self.player(window, cx);
        }
        let (section, body) = match self.tab {
            Tab::Games => self.games(cx),
            Tab::Library => ("moments-library", self.library(cx)),
            Tab::Settings => ("moments-settings", self.settings(cx)),
        };
        device_page(section, panel_page().child(self.header(cx)).child(body))
            .track_focus(&self.focus)
    }
}
