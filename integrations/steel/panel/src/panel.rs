//! Okno: pasek zakładek, wspólny stan i wysyłanie zmian do silnika.

use std::cell::{Ref, RefCell};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions,
    Render, StatefulInteractiveElement, Styled, Window, div, prelude::*, px, relative, rgb,
};
use ngine_core::layout::LayoutCache;
use steelngine_core::config::{Action, Config, Effect, MouseButton, Rgb, Shortcut};
use steelngine_core::keys::KEYS;
use steelngine_core::moment::{Input, Moment};
use steelngine_core::noise::rnd;
use steelngine_core::nova::{NovaSetting, is_wired};
use steelngine_core::oled::Live;
use steelngine_core::{Command, Meters, State, Update};

use crate::capture::{self, Capture, Goal, Key};
use crate::link;
use crate::pages::{self, equalizer::Target, screens::Editor};
use crate::widgets::*;
use ngine_ui::field::FieldEditor;
use ngine_ui::link::{Link, Message};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Mix,
    Equalizer,
    Mic,
    Headset,
    Mouse,
    Keyboard,
    Screens,
    Macros,
    Games,
    Program,
}

/// Zakładka, jej nazwa, ikona i grupa w pasku bocznym.
const TABS: [(Tab, &str, Icon, &str); 10] = [
    (Tab::Mix, "Miks", Icon::Dial, "Dźwięk"),
    (Tab::Equalizer, "Korektor", Icon::Curve, "Dźwięk"),
    (Tab::Mic, "Mikrofon", Icon::Mic, "Dźwięk"),
    (Tab::Headset, "Słuchawki", Icon::Headphones, "Urządzenia"),
    (Tab::Mouse, "Mysz", Icon::Mouse, "Urządzenia"),
    (Tab::Keyboard, "Klawiatura", Icon::Keyboard, "Urządzenia"),
    (Tab::Screens, "Ekrany OLED", Icon::Screen, "Urządzenia"),
    (Tab::Macros, "Makra i skróty", Icon::Bolt, "Granie"),
    (Tab::Games, "Gry", Icon::Gamepad, "Granie"),
    (Tab::Program, "Program", Icon::Gear, ""),
];

pub struct Panel {
    link: Link<Command>,
    pub online: bool,
    pub config: Config,
    pub state: State,
    pub meters: Meters,
    tab: Tab,
    scope: Scope,
    controls: Controls<Self>,
    pub live: Live,
    pub started: Instant,
    /// Ruch w podglądach świateł i chwila ostatniej klatki.
    motion: RefCell<(Moment, Instant)>,
    desk: RefCell<LayoutCache>,
    pub editor: Editor,
    pub erasing: bool,
    /// Szerokość okna w pikselach logicznych.
    pub width: f32,
    pub target: Target,
    pub band: usize,
    /// Kolor, którym maluje się klawisze.
    pub brush: Rgb,
    pub capture: Option<Capture>,
    /// Otwierając konkretny egzemplarz w hubie, nie pokazujemy po drodze
    /// suwaków innej myszy, nawet jeśli ma ten sam numer produktu.
    pub mouse_target: Option<String>,
    mouse_requested: bool,
    sending: bool,
}

impl std::ops::Deref for Panel {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    All,
    Audio,
    Devices,
    Device(ngine_ui::DeviceKind),
}

pub fn mount(section: Option<&str>, cx: &mut App) -> gpui::AnyView {
    use ngine_ui::DeviceKind;
    let (tab, scope) = match section {
        Some("audio") => (Tab::Mix, Scope::Audio),
        Some(id) if DeviceKind::from_id(id).is_some() => {
            let kind = DeviceKind::from_id(id).unwrap();
            let tab = match kind {
                DeviceKind::Keyboard => Tab::Keyboard,
                DeviceKind::Headset => Tab::Headset,
                _ => Tab::Mouse,
            };
            (tab, Scope::Device(kind))
        }
        None if ngine_ui::in_hub(cx) => (Tab::Keyboard, Scope::Devices),
        _ => {
            let tab = TABS
                .iter()
                .find(|(_, name, ..)| {
                    section.is_some_and(|t| name.to_lowercase().starts_with(&t.to_lowercase()))
                })
                .map_or(Tab::Mix, |(tab, ..)| *tab);
            (tab, Scope::All)
        }
    };
    cx.new(|cx| Panel::new(tab, scope, cx)).into()
}

impl Drop for Panel {
    fn drop(&mut self) {
        if self.sending {
            self.send(Command::Config(Box::new(self.config.clone())));
        }
        self.send(Command::Viewing(false));
        self.send(Command::ShowPage(None));
    }
}

impl Panel {
    fn new(tab: Tab, scope: Scope, cx: &mut Context<Self>) -> Self {
        let mouse_target = if scope == Scope::Device(ngine_ui::DeviceKind::Mouse) {
            ngine_ui::selected_device(cx).map(str::to_owned)
        } else {
            None
        };
        let (link, inbox) = Link::start(steelngine_core::ipc::connect, link::start_engine);
        cx.spawn(async move |panel, cx| {
            while let Ok(message) = inbox.recv().await {
                let result = panel.update(cx, |panel, cx| {
                    panel.receive(message);
                    cx.notify();
                });
                if result.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self {
            link,
            online: false,
            config: Config::default(),
            state: State::default(),
            meters: Meters::default(),
            tab,
            scope,
            controls: Controls::new(cx),
            live: Live::default(),
            started: Instant::now(),
            motion: RefCell::new((Moment::default(), Instant::now())),
            desk: RefCell::default(),
            editor: Editor::default(),
            erasing: false,
            width: 1240.0,
            target: Target::Game,
            band: 0,
            brush: PALETTE[8],
            capture: None,
            mouse_target,
            mouse_requested: false,
            sending: false,
        }
    }

    fn receive(&mut self, message: Message<Update>) {
        match message {
            Message::Online => {
                self.online = true;
                self.watch();
            }
            Message::Offline => {
                self.online = false;
                self.mouse_requested = false;
            }
            Message::Update(Update::Config(config)) => {
                if self.config.mouse_instance != config.mouse_instance {
                    self.capture = None;
                    self.menu = None;
                    self.dragging = None;
                    self.field = None;
                    self.sending = false;
                }
                self.config = *config;
                self.update_mouse();
            }
            Message::Update(Update::State(state)) => {
                self.state = *state;
                self.update_mouse();
            }
            Message::Update(Update::Live(live)) => {
                self.live = *live;
                self.editor.remember(&self.live, self.started.elapsed());
            }
            Message::Update(Update::Meters(new)) => {
                // Wskaźniki opadają płynnie, a nie skokami.
                let fall = |old: f32, new: f32| new.max(old - 2.5);
                self.meters = Meters {
                    game: fall(self.meters.game, new.game),
                    chat: fall(self.meters.chat, new.chat),
                    mic_in: fall(self.meters.mic_in, new.mic_in),
                    mic_out: fall(self.meters.mic_out, new.mic_out),
                    ..new
                };
            }
        }
    }

    /// Stan i konfiguracja przychodzą osobno. Łączymy je po identyfikatorze,
    /// zanim udostępnimy edycję parametrów wybranego urządzenia.
    fn update_mouse(&mut self) {
        let matched = self
            .state
            .mice
            .iter()
            .find(|m| Some(&m.instance) == self.config.mouse_instance.as_ref());
        self.state.mouse = matched.map(|m| m.pid);
        self.state.mouse_battery = matched.and_then(|m| m.battery);
        if let Some(id) = &self.mouse_target {
            let present = self.state.mice.iter().any(|m| &m.instance == id);
            if !present {
                self.mouse_requested = false;
            } else if !self.mouse_requested && self.config.mouse_instance.as_ref() != Some(id) {
                self.send(Command::SelectMouse(id.clone()));
                self.mouse_requested = true;
            }
        }
    }

    pub fn pick_mouse(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.state.mice.iter().any(|m| m.instance == id) {
            return;
        }
        if std::mem::take(&mut self.sending) {
            self.send(Command::Config(Box::new(self.config.clone())));
        }
        self.capture = None;
        self.mouse_target = Some(id.to_owned());
        self.mouse_requested = true;
        self.send(Command::SelectMouse(id.to_owned()));
        cx.notify();
    }

    /// Mówi silnikowi, czego potrzebuje otwarta zakładka.
    pub fn watch(&self) {
        let lively = matches!(self.tab, Tab::Equalizer | Tab::Keyboard | Tab::Screens);
        self.send(Command::Viewing(lively));
        let shown = (self.tab == Tab::Screens)
            .then(|| self.editor.shown())
            .flatten();
        self.send(Command::ShowPage(shown));
    }

    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
        self.menu = None;
        self.capture = None;
        self.field = None;
        self.watch();
    }

    pub fn send(&self, command: Command) {
        self.link.send(command);
    }

    pub fn nova(&mut self, setting: NovaSetting) {
        if let Some(nova) = &mut self.state.nova {
            let before = nova.clone();
            nova.assume(setting);
            if *nova != before {
                self.send(Command::Nova(setting));
            }
        }
    }

    /// Chwila dla podglądów świateł. Okno nie widzi klawiszy, więc samo udaje
    /// pisanie.
    pub fn motion(&self, effect: Effect) -> Ref<'_, Moment> {
        {
            let (moment, last) = &mut *self.motion.borrow_mut();
            if effect == Effect::Desk {
                moment.refresh_layout(&mut self.desk.borrow_mut());
            }
            let passed = ngine_ui::studio::preview_seconds(last.elapsed()).min(0.2);
            *last = Instant::now();
            let run = ngine_ui::studio::preview_seconds(self.started.elapsed()) / 0.34;
            let letter = 14 + (rnd(run as u32, 1) * 60.0) as usize;
            let down = run.fract() < 0.35;
            moment.step(
                passed,
                Input {
                    down: |key: &steelngine_core::keys::Key| down && key.hid == KEYS[letter].hid,
                    click: false,
                    spectrum: self.live.spectrum.clone(),
                    cooling: self.config.keyboard.lighting.speed,
                },
            );
        }
        Ref::map(self.motion.borrow(), |(moment, _)| moment)
    }

    /// Czy ChatMix steruje pokrętło słuchawek spoza rodziny Nova Pro.
    pub fn dialing(&self) -> bool {
        let turned = self.state.headset.as_ref().filter(|h| h.connected);
        turned.is_some_and(|h| h.dial.is_some()) && self.config.headset.managed
    }

    /// Zmienia ustawienia i wysyła je silnikowi, najwyżej raz na klatkę.
    pub fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Config)) {
        change(&mut self.config);
        cx.notify();
        if std::mem::replace(&mut self.sending, true) {
            return;
        }
        cx.spawn(async move |panel, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let _ = panel.update(cx, |panel, _| {
                if std::mem::take(&mut panel.sending) {
                    panel.send(Command::Config(Box::new(panel.config.clone())));
                }
            });
        })
        .detach();
    }

    pub fn choose_path(
        &mut self,
        folder: bool,
        cx: &mut Context<Self>,
        set: impl FnOnce(&mut Config, PathBuf) + 'static,
    ) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |panel, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = panel.update(cx, |panel, cx| panel.edit(cx, |c| set(c, path)));
            }
        })
        .detach();
    }

    pub fn capture(&mut self, goal: Goal, cx: &mut Context<Self>) {
        let (capture, keys) = Capture::start(goal);
        self.capture = Some(capture);
        cx.spawn(async move |panel, cx| {
            while let Ok(key) = keys.recv().await {
                let result = panel.update(cx, |panel, cx| panel.key(goal, key, cx));
                if result.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn key(&mut self, goal: Goal, key: Key, cx: &mut Context<Self>) {
        let Some(capture) = self.capture.as_mut().filter(|c| c.goal == goal) else {
            return;
        };
        cx.notify();
        match goal {
            Goal::Steps(_) => capture.note(&key),
            Goal::Trigger(n) if key.down => {
                self.capture = None;
                self.edit(cx, |config| {
                    if let Some(entry) = config.macros.get_mut(n) {
                        entry.trigger = key.vk;
                    }
                });
            }
            Goal::Shortcut(action) if key.down => {
                // Sam Ctrl czy Shift to dopiero początek kombinacji. Tylko
                // klawisz rozmowy może być nim samym.
                let talk = action == Action::PushToTalk;
                let modifier = (0xa0..=0xa5).contains(&key.vk);
                let side = matches!(key.vk, 0x05 | 0x06);
                if (modifier || side) && !talk {
                    return;
                }
                self.capture = None;
                let [ctrl, alt, shift] = if talk {
                    [false; 3]
                } else {
                    capture::modifiers()
                };
                self.edit(cx, |config| {
                    config.shortcuts.retain(|s| s.action != action);
                    // Escape usuwa skrót.
                    if key.vk != 0x1b {
                        config.shortcuts.push(Shortcut {
                            action,
                            key: key.vk,
                            ctrl,
                            alt,
                            shift,
                        });
                    }
                });
            }
            Goal::MouseButton(n) if key.down => {
                self.capture = None;
                if let Some(known) = KEYS.iter().find(|k| k.vk == key.vk && k.vk != 0) {
                    self.edit(cx, |config| {
                        config.mouse.buttons[n] = MouseButton::Key(known.hid);
                    });
                }
            }
            _ => {}
        }
    }

    pub fn finish_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(capture) = self.capture.take()
            && let Goal::Steps(n) = capture.goal
            && !capture.steps.is_empty()
        {
            let steps = capture.steps.clone();
            self.edit(cx, |config| {
                if let Some(entry) = config.macros.get_mut(n) {
                    entry.steps = steps;
                }
            });
        }
    }

    fn press(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        self.field_key(event, cx)
            || (self.tab == Tab::Screens && pages::screens::key(self, event, cx))
    }

    fn status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let nova = self.state.nova.as_ref();
        let other = self.state.headset.as_ref().filter(|_| nova.is_none());
        let on = nova.is_some_and(|n| n.connected) || other.is_some_and(|h| h.connected);
        let charging = nova.is_some_and(|n| n.charging) || other.is_some_and(|h| h.charging);
        let level = match (nova, other) {
            (Some(n), _) if !is_wired(n.model) => Some(n.battery as f32 / 8.0),
            (_, Some(h)) => h.battery.map(|b| b as f32 / 100.0),
            _ => None,
        }
        .filter(|_| on);
        let (text, color) = match level {
            Some(_) if charging => (ngine_core::t!("steel.panel.charging").to_string(), VOICE),
            Some(level) if level <= 0.25 => (percent(level), WARNING),
            Some(level) => (percent(level), VOICE),
            None if on => (ngine_core::t!("steel.panel.connected").into(), TEXT_FAINT),
            None if nova.is_some() || other.is_some() => {
                (ngine_core::t!("steel.panel.off").into(), TEXT_FAINT)
            }
            None => (ngine_core::t!("steel.panel.none").into(), TEXT_FAINT),
        };
        let battery = column()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap_2()
                            .child(icon(Icon::Headphones, 16.0, TEXT_DIM))
                            .child(ngine_core::t!("steel.panel.headphones")),
                    )
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .text_color(rgb(TEXT_DIM))
                            .child(text),
                    ),
            )
            .child(
                div().h(px(4.0)).rounded_full().bg(rgb(TRACK)).child(
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative(level.unwrap_or(0.0)))
                        .bg(rgb(color)),
                ),
            );
        let muted = self.config.mic.muted;
        let (symbol, label, ink) = if muted {
            (Icon::MicOff, ngine_core::t!("steel.panel.muted"), WARNING)
        } else {
            (Icon::Mic, ngine_core::t!("steel.panel.unmuted"), TEXT_DIM)
        };
        column()
            .gap_3()
            .p_3()
            .rounded_lg()
            .bg(rgb(CARD))
            .text_xs()
            .child(battery)
            .child(divider())
            .child(
                row()
                    .id("status-mic")
                    .gap_2()
                    .cursor_pointer()
                    .text_color(rgb(ink))
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.edit(cx, |c| c.mic.muted = !c.mic.muted);
                    }))
                    .child(icon(symbol, 16.0, ink))
                    .child(label),
            )
    }

    fn page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        match self.tab {
            Tab::Mix => pages::mix::page(self, cx),
            Tab::Equalizer => pages::equalizer::page(self, cx),
            Tab::Mic => pages::mic::page(self, cx),
            Tab::Headset => pages::headset::page(self, cx),
            Tab::Mouse if self.scope == Scope::Device(ngine_ui::DeviceKind::Mousepad) => {
                pages::mouse::pad(self, cx).unwrap_or_else(|| {
                    heading(
                        ngine_core::t!("layout.mousepad"),
                        ngine_core::t!("hub.devices.missing"),
                    )
                    .into_any_element()
                })
            }
            Tab::Mouse => pages::mouse::page(self, cx),
            Tab::Keyboard => pages::keyboard::page(self, cx),
            Tab::Screens => pages::screens::page(self, cx),
            Tab::Macros => pages::macros::page(self, cx),
            Tab::Games => pages::games::page(self, cx),
            Tab::Program => pages::program::page(self, cx),
        }
    }

    fn offline(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        column()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .child(icon(Icon::Power, 40.0, TEXT_FAINT))
            .child(
                div()
                    .font_family(DISPLAY)
                    .text_size(px(24.0))
                    .child(ngine_core::t!("steel.panel.offline")),
            )
            .child(
                div()
                    .text_color(rgb(TEXT_DIM))
                    .child(ngine_core::t!("steel.panel.offline_info")),
            )
            .child(primary(
                "start",
                Icon::Play,
                ngine_core::t!("steel.panel.start"),
                cx,
                |_, _| {
                    link::start_engine();
                },
            ))
            .into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width / px(1.0);
        let content = if self.online {
            let warning_bar = self
                .state
                .gg_running
                .then(|| banner(ngine_core::t!("steel.panel.conflict")));
            panel_page()
                .children(warning_bar)
                .child(self.page(cx))
                .into_any_element()
        } else {
            self.offline(cx)
        };
        let page = format!("{:?}", self.tab);
        let layout = if matches!(self.scope, Scope::Device(_)) {
            device_page(page, content)
        } else {
            let tabs = match self.scope {
                Scope::Audio => &TABS[..3],
                Scope::Devices => &TABS[3..],
                _ => &TABS[..],
            };
            let side = sidebar(tabs, self.tab, cx, |panel, tab, _| panel.go(tab))
                .status(self.online.then(|| self.status(cx)));
            panel_layout(side, page, content)
        };
        layout.track_focus(&self.focus).on_key_down(cx.listener(
            |panel, event: &KeyDownEvent, _, cx| {
                if panel.press(event, cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}
