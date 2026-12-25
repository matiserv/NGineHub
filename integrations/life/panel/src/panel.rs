//! Okno: pasek zakładek, wspólny stan i wysyłanie zmian do silnika.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    App, Context, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions,
    Render, SharedString, Styled, Window, div, prelude::*, px, rgb,
};
use lifengine_core::config::{Action, Config, Profile, Rgb, Shortcut};
use lifengine_core::gadget::{Gadget, GadgetSettings};
use lifengine_core::{Command, Connection, Live, State, Update};

use crate::capture::{self, Capture, Goal, Key};
use crate::link;
use crate::pages;
use crate::pages::memory::Draft;
use crate::widgets::*;
use ngine_ui::DeviceKind;
use ngine_ui::field::FieldEditor;
use ngine_ui::link::{Link, Message};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Wheel,
    Force,
    Leds,
    Gadgets,
    Lighting,
    Assignments,
    Memory,
    Buttons,
    Macros,
    Games,
    Program,
}

/// Zakładka, jej nazwa, ikona i grupa w pasku bocznym.
type Section = (Tab, &'static str, Icon, &'static str);
const MACROS: Section = (Tab::Macros, "Makra", Icon::Bolt, "Granie");
const TABS: [Section; 8] = [
    (Tab::Wheel, "Kierownica", Icon::Wheel, "Urządzenia"),
    (Tab::Force, "Siła", Icon::Force, "Urządzenia"),
    (Tab::Leds, "Diody", Icon::Lamp, "Urządzenia"),
    (Tab::Gadgets, "Inne urządzenia", Icon::Mouse, "Urządzenia"),
    (Tab::Buttons, "Przyciski", Icon::Buttons, "Granie"),
    MACROS,
    (Tab::Games, "Gry", Icon::Gamepad, "Granie"),
    (Tab::Program, "Program", Icon::Gear, ""),
];

/// Ten sam filtr decyduje o kartach na pasku i zawartości każdej z nich.
pub(crate) fn selected(
    gadget: &Gadget,
    device: Option<DeviceKind>,
    instance: Option<&str>,
) -> bool {
    instance.is_none_or(|id| gadget.instance == id)
        && device.is_none_or(|kind| crate::detect::device_kind(gadget.kind) == Some(kind))
}

impl Tab {
    pub(crate) fn supports(self, gadget: &Gadget) -> bool {
        match self {
            Self::Gadgets => true,
            Self::Lighting => {
                gadget.brightness.is_some()
                    || !gadget.effects.is_empty()
                    || !gadget.lamps.is_empty()
            }
            Self::Assignments | Self::Macros => !gadget.buttons.is_empty(),
            Self::Memory => gadget
                .onboard
                .as_ref()
                .is_some_and(|o| !o.profiles.is_empty()),
            _ => false,
        }
    }
}

fn sections(
    device: Option<DeviceKind>,
    instance: Option<&str>,
    state: &State,
    was_hidpp: bool,
) -> Vec<Section> {
    let Some(kind) = device else {
        return TABS.to_vec();
    };
    let gadgets = state
        .gadgets
        .iter()
        .filter(|g| selected(g, device, instance));
    // G920 i G923 Xbox zgłaszają zakres przez HID++. Po odłączeniu nie
    // przełączamy ich panelu na sterowanie inną, klasyczną kierownicą.
    if kind == DeviceKind::Wheel && !was_hidpp && gadgets.clone().next().is_none() {
        let model = match &state.wheel {
            Connection::Ready { name, .. } => lifengine_core::WHEELS
                .iter()
                .find(|m| m.name == name.as_str()),
            _ => None,
        };
        return TABS
            .into_iter()
            .filter(|(tab, ..)| match tab {
                Tab::Wheel | Tab::Force | Tab::Games => true,
                Tab::Leds => model.is_none_or(|m| m.leds),
                Tab::Buttons | Tab::Macros => state.wheel.is_live(),
                _ => false,
            })
            .collect();
    }

    [
        (Tab::Gadgets, "Ustawienia urządzenia", Icon::Gear, ""),
        (Tab::Lighting, "Światła", Icon::Lamp, ""),
        (Tab::Assignments, "Przypisania", Icon::Buttons, ""),
        MACROS,
        (Tab::Memory, "Pamięć myszy", Icon::Save, ""),
    ]
    .into_iter()
    .filter(|(tab, ..)| *tab == Tab::Gadgets || gadgets.clone().any(|g| tab.supports(g)))
    .collect()
}

pub struct Panel {
    link: Link<Command>,
    pub online: bool,
    pub config: Config,
    pub state: State,
    pub live: Live,
    pub(crate) tab: Tab,
    tabs: Vec<Section>,
    pub device: Option<ngine_ui::DeviceKind>,
    pub instance: Option<String>,
    controls: Controls<Self>,
    pub capture: Option<Capture>,
    /// Gra, której profil jest edytowany, albo profil podstawowy.
    pub game: Option<usize>,
    /// Czy zakładka Przyciski pokazuje warstwę z G-Shift.
    pub shifted: bool,
    /// Zestaw klawiszy G, który pokazuje zakładka Inne urządzenia.
    pub bank: u8,
    /// Kolor, którym maluje się klawisze.
    pub brush: Rgb,
    /// Profil z pamięci myszy w trakcie zmian.
    pub draft: Option<Draft>,
    /// Moc próby siły w procentach.
    pub power: u8,
    sending: bool,
    pending_gadgets: BTreeMap<String, u64>,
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

pub fn mount(tab: Option<&str>, cx: &mut App) -> gpui::AnyView {
    let device = tab.and_then(ngine_ui::DeviceKind::from_id);
    let instance = device
        .and_then(|_| ngine_ui::selected_device(cx))
        .map(str::to_owned);
    let tab = TABS
        .iter()
        .find(|(_, name, ..)| {
            tab.is_some_and(|t| name.to_lowercase().starts_with(&t.to_lowercase()))
        })
        .map_or(Tab::Wheel, |(tab, ..)| *tab);
    let tab = match device {
        Some(ngine_ui::DeviceKind::Wheel) | None => tab,
        Some(_) => Tab::Gadgets,
    };
    cx.new(|cx| Panel::new(tab, device, instance, cx)).into()
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.flush_gadgets();
        if self.sending {
            self.send(Command::Config(Box::new(self.config.clone())));
        }
        self.send(Command::Viewing(false));
    }
}

impl Panel {
    fn new(
        tab: Tab,
        device: Option<ngine_ui::DeviceKind>,
        instance: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (link, inbox) = Link::start(lifengine_core::ipc::connect_full, link::start_engine);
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
            live: Live::default(),
            tab,
            tabs: if device.is_some() {
                Vec::new()
            } else {
                TABS.to_vec()
            },
            device,
            instance,
            controls: Controls::new(cx),
            capture: None,
            game: None,
            shifted: false,
            bank: 0,
            brush: PALETTE[2],
            draft: None,
            power: 30,
            sending: false,
            pending_gadgets: BTreeMap::new(),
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
                self.pending_gadgets.clear();
                self.draft = None;
            }
            Message::Update(Update::Config(mut config)) => {
                for id in self.pending_gadgets.keys() {
                    if let Some(settings) = self.config.gadgets.get(id) {
                        config.gadgets.insert(id.clone(), settings.clone());
                    }
                }
                self.config = *config;
            }
            Message::Update(Update::State(state)) => {
                if self
                    .draft
                    .as_ref()
                    .is_some_and(|draft| !state.gadgets.iter().any(|g| draft.belongs_to(g)))
                {
                    self.draft = None;
                    self.field = None;
                    self.capture = None;
                }
                // Uruchomiona gra od razu pokazuje swój profil.
                if state.game != self.state.game && state.game.is_some() {
                    self.game = state.game;
                }
                self.state = *state;
                if self.device.is_some() {
                    let was_hidpp = self.instance.is_some() && self.has_tab(Tab::Gadgets);
                    self.tabs = sections(
                        self.device,
                        self.instance.as_deref(),
                        &self.state,
                        was_hidpp,
                    );
                    if !self.has_tab(self.tab) {
                        self.go(self.tabs[0].0);
                    }
                }
            }
            Message::Update(Update::Live(live)) => self.live = live,
        }
    }

    /// Mówi silnikowi, czy otwarta zakładka pokazuje kierownicę na żywo.
    fn watch(&self) {
        let lively = matches!(self.tab, Tab::Wheel | Tab::Leds | Tab::Buttons | Tab::Force);
        self.send(Command::Viewing(lively));
    }

    pub(crate) fn has_tab(&self, tab: Tab) -> bool {
        self.tabs.iter().any(|item| item.0 == tab)
    }

    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
        self.dragging = None;
        self.menu = None;
        self.capture = None;
        self.field = None;
        self.watch();
    }

    /// Edytowany profil.
    pub fn profile(&self) -> &Profile {
        self.config.profile(self.game)
    }

    pub fn edit_profile(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Profile)) {
        let game = self.game;
        self.edit(cx, |config| change(config.profile_mut(game)));
    }

    pub fn send(&self, command: Command) {
        self.link.send(command);
    }

    /// Każda mysz ma niezależny zestaw zmian. Kilka przesunięć suwaka
    /// w tej samej klatce wysyłamy jako jedno polecenie.
    pub fn edit_gadget(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut GadgetSettings),
    ) {
        let Some(device) = self.state.gadgets.iter().find(|g| g.id == id) else {
            return;
        };
        change(self.config.gadgets.entry(id.into()).or_default());
        cx.notify();
        let schedule = self.pending_gadgets.is_empty();
        self.pending_gadgets.insert(id.into(), device.connection);
        if schedule {
            cx.spawn(async move |panel, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let _ = panel.update(cx, |panel, _| panel.flush_gadgets());
            })
            .detach();
        }
    }

    fn flush_gadgets(&mut self) {
        for (id, connection) in std::mem::take(&mut self.pending_gadgets) {
            if let Some(settings) = self.config.gadgets.get(&id) {
                self.send(Command::Gadget(id, connection, Box::new(settings.clone())));
            }
        }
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
                panel.sending = false;
                panel.send(Command::Config(Box::new(panel.config.clone())));
            });
        })
        .detach();
    }

    pub fn choose_file(
        &mut self,
        cx: &mut Context<Self>,
        set: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |panel, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = panel.update(cx, |panel, cx| set(panel, path, cx));
            }
        })
        .detach();
    }

    pub fn capture(&mut self, goal: Goal, cx: &mut Context<Self>) {
        let (capture, keys) = Capture::start(goal.clone());
        self.capture = Some(capture);
        cx.spawn(async move |panel, cx| {
            while let Ok(key) = keys.recv().await {
                let result = panel.update(cx, |panel, cx| panel.key(&goal, key, cx));
                if result.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn key(&mut self, goal: &Goal, key: Key, cx: &mut Context<Self>) {
        let Some(capture) = self.capture.as_mut().filter(|c| c.goal == *goal) else {
            return;
        };
        cx.notify();
        match goal {
            Goal::Steps(_) => capture.note(&key),
            Goal::Button(..) | Goal::Key(..) | Goal::Press(..) if key.down => {
                // Sam Ctrl czy Shift to dopiero początek kombinacji.
                if (0xa0..=0xa5).contains(&key.vk) {
                    return;
                }
                self.capture = None;
                // Escape rezygnuje.
                if key.vk == 0x1b {
                    return;
                }
                let [ctrl, alt, shift] = capture::modifiers();
                let action = Action::Key(Shortcut {
                    key: key.vk,
                    ctrl,
                    alt,
                    shift,
                });
                self.assign(goal, Some(action), cx);
            }
            _ => {}
        }
    }

    /// Przypisuje akcję przyciskowi kierownicy albo innego urządzenia.
    pub fn assign(&mut self, goal: &Goal, action: Option<Action>, cx: &mut Context<Self>) {
        match goal {
            Goal::Button(button, shifted) => {
                self.edit_profile(cx, |p| p.bind(*button, *shifted, action));
            }
            Goal::Key(gadget, bank, button, shifted) => self.edit_gadget(gadget, cx, |settings| {
                settings.bind(*bank, *button, *shifted, action);
            }),
            Goal::Press(button, shifted) => {
                if let (Some(draft), Some(Action::Key(shortcut))) = (&mut self.draft, action) {
                    draft.press_key(*button, *shifted, shortcut);
                }
            }
            Goal::Steps(_) => {}
        }
    }

    pub fn finish_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(capture) = self.capture.take()
            && let Goal::Steps(id) = capture.goal
            && !capture.steps.is_empty()
        {
            let steps = capture.steps.clone();
            self.edit(cx, |config| {
                if let Some(entry) = config.macros.iter_mut().find(|m| m.id == id) {
                    entry.steps = steps;
                }
            });
        }
    }

    fn status(&self) -> impl IntoElement + use<> {
        let (text, color) = match &self.state.wheel {
            Connection::Ready { .. } => (ngine_core::t!("life.panel.ready"), GOOD),
            Connection::Switching => (ngine_core::t!("life.panel.switching"), WARNING),
            Connection::Absent => (ngine_core::t!("life.panel.disconnected"), TEXT_FAINT),
            Connection::Failed(_) => (ngine_core::t!("life.panel.error"), WARNING),
        };
        let game = self.state.game.and_then(|n| self.config.games.get(n));
        let profile = game.map_or(ngine_core::t!("life.panel.default").into(), |game| {
            game.name.clone()
        });
        let line = |symbol, ink, text: SharedString| {
            row()
                .gap_2()
                .min_w_0()
                .child(icon(symbol, 16.0, ink))
                .child(div().min_w_0().truncate().child(text))
        };
        column()
            .gap_3()
            .p_3()
            .rounded_lg()
            .bg(rgb(CARD))
            .text_xs()
            .child(line(Icon::Wheel, color, text.into()))
            .child(divider())
            .child(line(Icon::Gamepad, TEXT_DIM, profile.into()))
    }

    fn page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        match self.tab {
            Tab::Wheel => pages::wheel::page(self, cx),
            Tab::Force => pages::force::page(self, cx),
            Tab::Leds => pages::leds::page(self, cx),
            Tab::Gadgets | Tab::Lighting | Tab::Assignments | Tab::Memory => {
                pages::gadgets::page(self, cx)
            }
            Tab::Buttons => pages::buttons::page(self, cx),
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
                    .child(ngine_core::t!("life.panel.offline")),
            )
            .child(
                div()
                    .text_color(rgb(TEXT_DIM))
                    .child(ngine_core::t!("life.panel.offline_hint")),
            )
            .child(primary(
                "start",
                Icon::Play,
                ngine_core::t!("life.panel.start"),
                cx,
                |_, _| {
                    link::start_engine();
                },
            ))
            .into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = if self.online {
            let warning_bar = self
                .state
                .hub_running
                .then(|| banner(ngine_core::t!("life.panel.conflict")));
            let error = self.state.error.clone().map(banner);
            panel_page()
                .children(warning_bar)
                .children(error)
                .child(self.page(cx))
                .into_any_element()
        } else {
            self.offline(cx)
        };
        let page = format!("{:?}", self.tab);
        let layout = if self.tabs.len() < 2 {
            device_page(page, content)
        } else {
            let side = sidebar(&self.tabs, self.tab, cx, |panel, tab, _| panel.go(tab))
                .status(self.online.then(|| self.status()));
            panel_layout(side, page, content)
        };
        layout.track_focus(&self.focus).on_key_down(cx.listener(
            |panel, event: &KeyDownEvent, _, cx| {
                if panel.field_key(event, cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::gadget::{Button, Effect, Kind};
    use lifengine_core::onboard::{Onboard, Stored};

    fn tabs(kind: DeviceKind, id: &str, state: &State) -> Vec<Tab> {
        sections(Some(kind), Some(id), state, false)
            .into_iter()
            .map(|section| section.0)
            .collect()
    }

    #[test]
    fn capabilities_are_scoped_to_the_selected_mouse_and_receiver_slot() {
        let mouse = Gadget {
            kind: Kind::Mouse,
            name: "G502".into(),
            instance: "receiver/1".into(),
            effects: vec![Effect::Solid],
            ..Default::default()
        };
        let second = Gadget {
            instance: "receiver/2".into(),
            buttons: vec![Button {
                number: 4,
                name: "G4".into(),
            }],
            onboard: Some(Onboard {
                profiles: vec![Stored::default()],
                ..Default::default()
            }),
            ..mouse.clone()
        };
        let state = State {
            gadgets: vec![mouse, second],
            ..Default::default()
        };
        assert_eq!(
            tabs(DeviceKind::Mouse, "receiver/1", &state),
            [Tab::Gadgets, Tab::Lighting]
        );
        assert_eq!(
            tabs(DeviceKind::Mouse, "receiver/2", &state),
            [
                Tab::Gadgets,
                Tab::Lighting,
                Tab::Assignments,
                Tab::Macros,
                Tab::Memory
            ]
        );
        assert_eq!(
            tabs(DeviceKind::Keyboard, "receiver/2", &state),
            [Tab::Gadgets]
        );
        assert_eq!(tabs(DeviceKind::Mouse, "removed", &state), [Tab::Gadgets]);
    }

    #[test]
    fn empty_memory_does_not_offer_a_write_page() {
        let state = State {
            gadgets: vec![Gadget {
                kind: Kind::Mouse,
                instance: "a".into(),
                onboard: Some(Onboard::default()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(tabs(DeviceKind::Mouse, "a", &state), [Tab::Gadgets]);
    }

    #[test]
    fn wheel_pages_follow_the_models_report_and_led_support() {
        for model in lifengine_core::WHEELS {
            let state = State {
                wheel: Connection::Ready {
                    name: model.name.into(),
                    live: model.report,
                },
                ..Default::default()
            };
            let pages = tabs(DeviceKind::Wheel, "classic", &state);
            assert!(pages.contains(&Tab::Games));
            assert_eq!(pages.contains(&Tab::Leds), model.leds);
            assert_eq!(pages.contains(&Tab::Buttons), model.report);
            assert_eq!(pages.contains(&Tab::Macros), model.report);
            assert!(!pages.contains(&Tab::Program));
            assert_eq!(sections(None, None, &state, false), TABS);
        }
    }

    #[test]
    fn removing_hidpp_wheel_does_not_switch_to_another_wheel() {
        let mut state = State {
            wheel: Connection::Ready {
                name: "Logitech G29".into(),
                live: true,
            },
            gadgets: vec![Gadget {
                kind: Kind::Wheel,
                instance: "hidpp".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(tabs(DeviceKind::Wheel, "hidpp", &state), [Tab::Gadgets]);
        assert!(tabs(DeviceKind::Wheel, "classic", &state).contains(&Tab::Force));
        state.gadgets.clear();
        let pages = sections(Some(DeviceKind::Wheel), Some("hidpp"), &state, true);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].0, Tab::Gadgets);
    }
}
