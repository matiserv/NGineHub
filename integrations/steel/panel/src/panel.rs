//! Narzędzia marki, które strona urządzenia pokazuje jako kolejne zakładki,
//! ich wspólny stan i wysyłanie zmian do silnika.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    AnyView, App, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    PathPromptOptions, Render, Styled, Window, div, prelude::*, px, rgb,
};
use ngine_core::adapters::HardwareSnapshot;
use ngine_core::device::{Error, Topic};
use ngine_core::t;
use ngine_ui::lighting::Samples;
use ngine_ui::{DeviceKind, device_panel};
use steelngine_core::config::{Action, Config, Shortcut};
use steelngine_core::nova::{self, is_wired};
use steelngine_core::oled::Live;
use steelngine_core::{Command, Meters, State, Update, catalog, headsets, keyboards};

use crate::capture::{self, Capture, Goal, Key};
use crate::link;
use crate::pages::{self, equalizer::Target, screens::Editor};
use crate::widgets::*;
use ngine_ui::field::FieldEditor;
use ngine_ui::link::{Link, Message};

/// Ruch na kafelkach efektów.
const FRAME: Duration = Duration::from_millis(40);
/// Tak często zakładka sprawdza, czy ktoś na nią patrzy.
const CHECK: Duration = Duration::from_millis(500);
const HIDDEN: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Headset,
    Screens,
    Mix,
    Equalizer,
    Mic,
    Macros,
    Games,
    Program,
}

impl Tab {
    /// Zakładki strony urządzenia.
    const DEVICE: [Self; 4] = [Self::Headset, Self::Screens, Self::Macros, Self::Games];
    /// Zakładki wspólnej strony Audio.
    const SOUND: [Self; 5] = [
        Self::Mix,
        Self::Equalizer,
        Self::Mic,
        Self::Games,
        Self::Macros,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Headset => "steel-headset",
            Self::Screens => "steel-screens",
            Self::Mix => "steel-mix",
            Self::Equalizer => "steel-equalizer",
            Self::Mic => "steel-microphone",
            Self::Macros => "steel-macros",
            Self::Games => "steel-games",
            Self::Program => "steel-program",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Headset => t!("steel.panel.headphones"),
            Self::Screens => t!("steel.panel.oled"),
            Self::Mix => t!("steel.panel.mixer"),
            Self::Equalizer => t!("steel.panel.equalizer"),
            Self::Mic => t!("steel.panel.mic"),
            Self::Macros => t!("steel.panel.shortcuts"),
            Self::Games => crate::GAME_PROFILES.section,
            Self::Program => t!("steel.panel.app"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Headset => Icon::Headphones,
            Self::Screens => Icon::Screen,
            Self::Mix => Icon::Dial,
            Self::Equalizer => Icon::Curve,
            Self::Mic => Icon::Mic,
            Self::Macros => Icon::Bolt,
            Self::Games => Icon::Gamepad,
            Self::Program => Icon::Gear,
        }
    }

    /// Przy jakich urządzeniach zakładka ma sens. Pusta lista: przy każdym.
    fn kinds(self) -> &'static [DeviceKind] {
        use DeviceKind::{Headset, Keyboard, Mouse};
        match self {
            Self::Headset => &[Headset],
            Self::Screens => &[Keyboard, Headset],
            Self::Macros | Self::Games => &[Keyboard, Mouse],
            Self::Mix | Self::Equalizer | Self::Mic | Self::Program => &[],
        }
    }

    /// Ustawienia sprzętu, obok których zakładka ma stać.
    fn joins(self) -> Option<Topic> {
        match self {
            Self::Headset => Some(Topic::Power),
            Self::Screens => Some(Topic::Screen),
            _ => None,
        }
    }
}

enum Connection {
    Engine(Link<Command>),
    #[cfg(debug_assertions)]
    Preview,
}

pub struct Panel {
    connection: Connection,
    pub online: bool,
    config_ready: bool,
    dormant: bool,
    enable_on_connect: bool,
    pub config: Config,
    pub state: State,
    pub meters: Meters,
    tab: Tab,
    scope: Scope,
    /// Wynik ostatniego przeniesienia korektora do stacji.
    pub transferred: Option<Result<(), Error>>,
    /// Nazwa modelu ogranicza widoczne karty, nie służy do adresowania HID.
    device_model: Option<&'static str>,
    controls: Controls<Self>,
    pub live: Live,
    started: Instant,
    /// Kiedy ostatnio okno narysowało tę zakładkę.
    seen: Instant,
    visible: bool,
    pub samples: Samples,
    pub editor: Editor,
    /// Szerokość okna w pikselach logicznych.
    pub width: f32,
    pub target: Target,
    pub band: usize,
    pub capture: Option<Capture>,
    pub library: std::cell::OnceCell<AnyView>,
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
    /// Wspólna strona Audio.
    Audio,
    /// Ustawienia marki we wspólnych Ustawieniach.
    Settings,
    /// Wszystkie urządzenia marki.
    Devices,
    Device(DeviceKind),
}

/// Podłączone modele danego rodzaju, a po wybraniu egzemplarza tylko on.
fn models(kind: DeviceKind, cx: &App) -> Vec<u16> {
    let chosen = ngine_ui::selected_device(cx);
    let scan = HardwareSnapshot::default();
    let found = scan.usb().iter().filter(|usb| {
        let device = crate::identify(usb.vid, usb.pid, usb.id.clone());
        chosen.is_none_or(|id| id == usb.id) && device.is_some_and(|device| device.kind == kind)
    });
    found.map(|usb| usb.pid).collect()
}

fn has_screen(pid: u16) -> bool {
    keyboards::find(pid).is_some_and(|model| model.screen != keyboards::Screen::None)
        || nova::find(pid).is_some()
}

/// Czy słuchawki mówią o sobie coś poza ustawieniami.
fn has_state(pid: u16) -> bool {
    nova::find(pid).is_some_and(|_| !is_wired(pid))
        || headsets::find(pid).is_some_and(|model| !model.family.queries().is_empty())
}

impl Scope {
    /// Tylko narzędzia, które mają sens przy tym sprzęcie.
    fn tabs(self, models: &[u16]) -> Vec<Tab> {
        use Tab::*;
        let any = |test: fn(u16) -> bool| models.iter().copied().any(test);
        let fits = |tab: Tab| match tab {
            Headset => any(has_state),
            Screens => any(has_screen),
            _ => true,
        };
        match self {
            Self::Audio => Tab::SOUND.into(),
            Self::Settings => vec![Program],
            Self::Devices => Tab::DEVICE.into(),
            Self::Device(kind) => {
                let suits = |tab: &Tab| tab.kinds().contains(&kind) && fits(*tab);
                Tab::DEVICE.into_iter().filter(suits).collect()
            }
        }
    }

    fn screen(self) -> steelngine_core::Panel {
        match self {
            Self::Device(DeviceKind::Keyboard) => steelngine_core::Panel::Keyboard,
            _ => steelngine_core::Panel::Station,
        }
    }
}

/// Program samodzielny i hub montują tę samą stronę urządzenia.
pub fn mount(section: Option<&str>, cx: &mut App) -> AnyView {
    let kind = section.and_then(DeviceKind::from_id);
    let scope = kind.map_or(Scope::Devices, Scope::Device);
    let models = kind.map_or_else(Vec::new, |kind| models(kind, cx));
    let editors = editors(scope, &models, cx);
    device_panel::mount_with(
        &crate::INTEGRATION,
        crate::device::connected,
        kind.map(DeviceKind::id),
        editors,
        cx,
    )
}

/// Zakładki strony Audio.
pub fn sound(cx: &mut App) -> Vec<device_panel::Editor> {
    editors(Scope::Audio, &[], cx)
}

/// Ustawienia silnika i całej marki.
pub fn settings(cx: &mut App) -> AnyView {
    open(Scope::Settings, Tab::Program, None, cx).into()
}

fn open(scope: Scope, tab: Tab, model: Option<u16>, cx: &mut App) -> Entity<Panel> {
    cx.new(|cx| {
        let link = Panel::connect(scope == Scope::Audio, cx);
        Panel::new(tab, scope, model, Connection::Engine(link), cx)
    })
}

/// Wszystkie zakładki mają jeden stan i jedno połączenie, więc starsza kopia
/// ustawień z jednej nie nadpisze zmian z drugiej.
fn editors(scope: Scope, models: &[u16], cx: &mut App) -> Vec<device_panel::Editor> {
    let mut tabs = scope.tabs(models);
    if ngine_ui::in_hub(cx) && scope != Scope::Audio {
        tabs.retain(|t| *t != Tab::Macros);
    }
    let Some(first) = tabs.first() else {
        return Vec::new();
    };
    let model = match models {
        [only] => Some(*only),
        _ => None,
    };
    let panel = open(scope, *first, model, cx);
    views(&panel, tabs, cx)
}

fn views(panel: &Entity<Panel>, tabs: Vec<Tab>, cx: &mut App) -> Vec<device_panel::Editor> {
    let editor = |tab: Tab| device_panel::Editor {
        id: tab.id(),
        title: if tab == Tab::Macros && panel.read(cx).is_audio() {
            t!("steel.macro.shortcuts")
        } else {
            tab.title()
        },
        icon: tab.icon(),
        kinds: tab.kinds(),
        joins: tab.joins(),
        view: cx
            .new(|_| TabView {
                panel: panel.clone(),
                tab,
            })
            .into(),
    };
    tabs.into_iter().map(editor).collect()
}

/// Jedna zakładka wspólnego stanu.
struct TabView {
    panel: Entity<Panel>,
    tab: Tab,
}

impl Render for TabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panel.update(cx, |panel, cx| {
            if panel.tab != self.tab {
                panel.go(self.tab, cx);
            }
        });
        self.panel.clone()
    }
}

/// Dane tylko w pamięci. Ten konstruktor nie tworzy nawet czytnika IPC,
/// więc awaria lub brak prawdziwego silnika nie uruchomi procesu.
#[cfg(debug_assertions)]
fn example(scope: Scope, cx: &mut App) -> Entity<Panel> {
    use steelngine_core::config::ChatMixSource;
    use steelngine_core::{Device, Health};
    let tab = scope.tabs(&[EXAMPLE])[0];
    cx.new(|cx| {
        let mut panel = Panel::new(tab, scope, None, Connection::Preview, cx);
        let device = |name: &str| Device {
            id: name.into(),
            name: name.into(),
            is_virtual: false,
            driver_effects: false,
        };
        panel.online = true;
        panel.config_ready = true;
        panel.config.audio_enabled = true;
        panel.config.channels.mix_source = ChatMixSource::Slider;
        panel.config.channels.output = Some("USB Audio".into());
        panel.config.mic.input = Some("USB Microphone".into());
        panel.state = State {
            outputs: vec![device("USB Audio"), device("HDMI")],
            inputs: vec![device("USB Microphone")],
            keyboard: Some(EXAMPLE),
            nova: Some(nova::NovaState {
                model: nova::WIRELESS,
                connected: true,
                ..Default::default()
            }),
            chatmix: (100, 100),
            channels: Health::Running,
            mic: Health::Running,
            programs: vec!["Game.exe".into(), "Discord.exe".into()],
            ..Default::default()
        };
        panel.meters = Meters {
            game: -16.0,
            chat: -21.0,
            mic_in: -18.0,
            mic_out: -22.0,
            programs: vec![("Game.exe".into(), -16.0), ("Discord.exe".into(), -21.0)],
            ..Default::default()
        };
        panel
    })
}

#[cfg(debug_assertions)]
const EXAMPLE: u16 = keyboards::APEX_7_TKL;

/// Zakładki klawiatury i słuchawek z przykładowymi danymi.
#[cfg(debug_assertions)]
pub fn preview_editors(cx: &mut App) -> Vec<device_panel::Editor> {
    let panel = example(Scope::Devices, cx);
    views(&panel, Scope::Devices.tabs(&[]), cx)
}

#[cfg(debug_assertions)]
pub fn preview_sound(cx: &mut App) -> Vec<device_panel::Editor> {
    let panel = example(Scope::Audio, cx);
    views(&panel, Scope::Audio.tabs(&[]), cx)
}

#[cfg(debug_assertions)]
pub fn preview_settings(cx: &mut App) -> AnyView {
    example(Scope::Settings, cx).into()
}

impl Drop for Panel {
    fn drop(&mut self) {
        if self.sending {
            self.send(Command::Config(Box::new(self.config.clone())));
        }
        self.send(Command::Viewing(false));
        self.send(Command::MicPreview(false));
        self.send(Command::ShowPage(None));
    }
}

fn display_meters(previous: &Meters, new: Meters) -> Meters {
    // Pierwszy pomiar i wzrost pokazujemy od razu. Wygładzamy tylko opadanie.
    let fall = |old: f32, new: f32| new.max(old - 2.5);
    Meters {
        game: fall(previous.game, new.game),
        chat: fall(previous.chat, new.chat),
        mic_in: fall(previous.mic_in, new.mic_in),
        mic_out: fall(previous.mic_out, new.mic_out),
        ..new
    }
}

impl Panel {
    fn connect(audio: bool, cx: &mut Context<Self>) -> Link<Command> {
        let (link, inbox) = if audio {
            Link::start(steelngine_core::ipc::connect_audio, || {
                if Config::audio_requested() {
                    link::start_audio()
                }
            })
        } else {
            Link::start(steelngine_core::ipc::connect, link::start_engine)
        };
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
        link
    }

    fn new(
        tab: Tab,
        scope: Scope,
        model: Option<u16>,
        connection: Connection,
        cx: &mut Context<Self>,
    ) -> Self {
        let mouse_target = if scope == Scope::Device(DeviceKind::Mouse) {
            ngine_ui::selected_device(cx).map(str::to_owned)
        } else {
            None
        };
        let dormant = scope == Scope::Audio
            && matches!(&connection, Connection::Engine(_))
            && !Config::audio_requested();
        Self::animate(cx);
        let now = Instant::now();
        Self {
            connection,
            online: false,
            config_ready: false,
            dormant,
            enable_on_connect: false,
            config: Config {
                audio_enabled: false,
                ..Config::default()
            },
            state: State::default(),
            meters: Meters::default(),
            tab,
            scope,
            transferred: None,
            device_model: model.and_then(catalog::name),
            controls: Controls::new(cx),
            live: Live::default(),
            started: now,
            seen: now,
            visible: false,
            samples: Samples::default(),
            editor: Editor::new(scope.screen()),
            width: 1240.0,
            target: Target::Game,
            band: 0,
            capture: None,
            library: Default::default(),
            mouse_target,
            mouse_requested: false,
            sending: false,
        }
    }

    fn animate(cx: &mut Context<Self>) {
        cx.spawn(async move |panel, cx| {
            let mut pause = CHECK;
            loop {
                cx.background_executor().timer(pause).await;
                let Ok(moving) = panel.update(cx, |panel, cx| panel.tick(cx)) else {
                    return;
                };
                pause = if moving { FRAME } else { CHECK };
            }
        })
        .detach();
    }

    /// Strona urządzenia nie mówi, że pokazała inną zakładkę. Prosimy więc
    /// o klatkę, a jej brak oznacza, że nikt tu nie patrzy i silnik może
    /// zamknąć podsłuch mikrofonu, widmo i podgląd ekranu.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if self.visible && self.seen.elapsed() > HIDDEN {
            self.visible = false;
            self.capture = None;
            self.watch();
        }
        let mut profiles = self.config.profiles.iter();
        let moving = self.visible
            && self.tab == Tab::Games
            && profiles.any(|profile| profile.lighting.is_some());
        if moving {
            self.samples.step();
        }
        cx.notify();
        moving
    }

    fn show(&mut self) {
        self.seen = Instant::now();
        if !std::mem::replace(&mut self.visible, true) {
            self.watch();
        }
    }

    fn receive(&mut self, message: Message<Update>) {
        match message {
            Message::Online => {
                self.online = true;
                self.dormant = false;
                self.watch();
            }
            Message::Offline => {
                self.online = false;
                self.config_ready = false;
                self.meters = Meters::default();
                self.mouse_requested = false;
            }
            Message::Update(Update::Config(mut config)) => {
                self.config_ready = true;
                if self.config.mouse_instance != config.mouse_instance {
                    self.capture = None;
                    self.menu = None;
                    self.dragging = None;
                    self.field = None;
                    self.sending = false;
                }
                let audio_changed = self.config.audio_enabled != config.audio_enabled;
                pages::macros::normalize(&mut config);
                if self.config.macros != config.macros {
                    self.library.take();
                }
                self.config = *config;
                if std::mem::take(&mut self.enable_on_connect) && !self.config.audio_enabled {
                    self.config.audio_enabled = true;
                    self.send(Command::Config(Box::new(self.config.clone())));
                    self.watch();
                }
                if audio_changed {
                    self.meters = Meters::default();
                    self.watch();
                }
                self.update_mouse();
            }
            Message::Update(Update::Balance(balance)) => {
                self.config.channels.balance = balance;
            }
            Message::Update(Update::State(state)) => {
                self.state = *state;
                self.update_mouse();
            }
            // Panel ustawień pyta przez własne, krótkie połączenie.
            Message::Update(Update::Device(_)) => {}
            Message::Update(Update::Live(live)) => {
                self.live = *live;
                self.editor.remember(&self.live, self.started.elapsed());
            }
            Message::Update(Update::Meters(new)) => {
                self.meters = display_meters(&self.meters, new);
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

    /// Mówi silnikowi, czego potrzebuje widoczna zakładka.
    pub fn watch(&self) {
        let open = |tab| self.visible && self.tab == tab;
        let audio = self.config.audio_enabled;
        self.send(Command::MicPreview(audio && open(Tab::Mic)));
        self.send(Command::Viewing(
            open(Tab::Screens) || (audio && open(Tab::Equalizer)),
        ));
        let shown = open(Tab::Screens).then(|| self.editor.shown()).flatten();
        self.send(Command::ShowPage(shown));
    }

    fn go(&mut self, tab: Tab, _: &mut Context<Self>) {
        self.tab = tab;
        self.menu = None;
        self.capture = None;
        self.field = None;
        self.watch();
    }

    pub fn device(&self) -> Option<DeviceKind> {
        match self.scope {
            Scope::Device(kind) => Some(kind),
            _ => None,
        }
    }

    /// Ta sama zakładka gier na stronie Audio ma tylko korektor.
    pub fn is_audio(&self) -> bool {
        self.scope == Scope::Audio
    }

    pub fn shows_headset(&self, pid: u16) -> bool {
        let model = self.device_model;
        self.device() != Some(DeviceKind::Headset)
            || model.is_none_or(|name| catalog::name(pid) == Some(name))
    }

    /// Każda akcja wychodząca, w tym start instalatora efektów, wymaga
    /// normalnego połączenia. Podgląd nie ma dostępu do tych akcji.
    pub fn with_engine(&self, action: impl FnOnce(&Link<Command>)) {
        match &self.connection {
            Connection::Engine(link) => action(link),
            #[cfg(debug_assertions)]
            Connection::Preview => {}
        }
    }

    pub fn send(&self, command: Command) {
        self.with_engine(|link| link.send(command));
    }

    /// Zapisuje krzywą w korektorze stacji Nova Pro, tak jak przycisk zapisu
    /// na wspólnych kartach.
    pub fn transfer_equaliser(&mut self, gains: [f32; 10], cx: &mut Context<Self>) {
        self.transferred = None;
        let opened = ngine_ui::selected_device(cx).filter(|_| self.device().is_some());
        let instance = opened.map(str::to_owned);
        cx.spawn(async move |panel, cx| {
            let stored = cx.background_spawn(async move {
                crate::device::store_equaliser(gains, instance.as_deref())
            });
            let result = stored.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.transferred = Some(result);
                device_panel::reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Czy ChatMix steruje pokrętło słuchawek spoza rodziny Nova Pro.
    pub fn dialing(&self) -> bool {
        let turned = self.state.headset.as_ref().filter(|h| h.connected);
        turned.is_some_and(|h| h.dial.is_some())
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
        let Some(_) = self.capture.as_mut().filter(|c| c.goal == goal) else {
            return;
        };
        cx.notify();
        match goal {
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
            _ => {}
        }
    }

    fn press(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        self.field_key(event, cx)
            || (self.tab == Tab::Screens && pages::screens::key(self, event, cx))
    }

    pub fn toggle_audio(&mut self, cx: &mut Context<Self>) {
        if self.dormant {
            self.enable_on_connect = true;
            self.started = Instant::now();
            self.dormant = false;
            link::start_audio();
            cx.notify();
            return;
        }
        self.edit(cx, |c| c.audio_enabled = !c.audio_enabled);
        self.watch();
    }

    fn page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let audio = self.is_audio();
        let off = audio && !self.config.audio_enabled;
        // Włączony moduł ma przełącznik tylko na pierwszej zakładce.
        let toggle = (off || self.tab == Tab::Mix).then(|| pages::mix::audio_toggle(self, cx));
        if off {
            return column()
                .gap_4()
                .child(heading("AudioNgine", t!("steel.audio.off")))
                .children(toggle)
                .into_any_element();
        }
        let page = match self.tab {
            Tab::Mix => pages::mix::page(self, cx),
            Tab::Equalizer => pages::equalizer::page(self, cx),
            Tab::Mic => pages::mic::page(self, cx),
            Tab::Headset => pages::headset::page(self),
            Tab::Screens => pages::screens::page(self, cx),
            Tab::Macros => pages::macros::page(self, cx),
            Tab::Games => pages::games::page(self, cx),
            Tab::Program => pages::program::page(self, cx),
        };
        if let Some(toggle) = toggle {
            column()
                .gap_4()
                .child(toggle)
                .child(page)
                .into_any_element()
        } else {
            page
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
                    .child(t!("steel.panel.offline")),
            )
            .child(
                div()
                    .text_color(rgb(TEXT_DIM))
                    .child(t!("steel.panel.offline_info")),
            )
            .child(primary(
                "start",
                Icon::Play,
                t!("steel.panel.start"),
                cx,
                |panel, _| {
                    panel.with_engine(|_| {
                        if panel.is_audio() {
                            link::start_audio()
                        } else {
                            link::start_engine()
                        }
                    })
                },
            ))
            .into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.show();
        self.width = window.viewport_size().width / px(1.0);
        let content = if self.dormant {
            self.page(cx)
        } else if self.is_audio()
            && !self.config_ready
            && (self.online || self.started.elapsed() < std::time::Duration::from_millis(500))
        {
            heading("Audio", t!("steel.audio.loading")).into_any_element()
        } else if self.online {
            let warning_bar = self
                .state
                .gg_running
                .then(|| banner(t!("steel.panel.conflict")));
            column()
                .gap_4()
                .children(warning_bar)
                .child(self.page(cx))
                .into_any_element()
        } else {
            self.offline(cx)
        };
        // Strona, w której stoi zakładka, ma już odstępy i przewijanie.
        let layout = column().child(content);
        layout.track_focus(&self.focus).on_key_down(cx.listener(
            |panel, event: &KeyDownEvent, _, cx| {
                if panel.press(event, cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{Panel as Place, mice};

    #[test]
    fn meters_start_silent_and_only_smooth_falling_readings() {
        let initial = Meters::default();
        assert_eq!(
            [initial.game, initial.chat, initial.mic_in, initial.mic_out],
            [-120.0; 4]
        );
        let sample = Meters {
            game: -27.0,
            chat: -38.0,
            mic_in: -8.0,
            mic_out: -55.0,
            ..Meters::default()
        };
        assert_eq!(display_meters(&initial, sample.clone()), sample);
        let mut next = Meters::default();
        next.chat = -9.0;
        let shown = display_meters(&sample, next);
        assert_eq!(
            [shown.game, shown.chat, shown.mic_in, shown.mic_out],
            [-29.5, -9.0, -10.5, -57.5]
        );
    }

    #[test]
    fn each_device_gets_only_the_tools_it_can_use() {
        use Tab::*;
        let tabs = |kind, pid| {
            assert_eq!(
                crate::identify(0x1038, pid, String::new()).unwrap().kind,
                kind
            );
            Scope::Device(kind).tabs(&[pid])
        };
        let (keyboard, mouse) = (DeviceKind::Keyboard, DeviceKind::Mouse);
        let apex_7 = tabs(keyboard, keyboards::APEX_7_TKL);
        assert_eq!(apex_7, [Screens, Macros, Games]);
        assert_eq!(tabs(keyboard, 0x161a), [Macros, Games]);
        assert_eq!(tabs(mouse, mice::RIVAL_5), [Macros, Games]);
        assert!(tabs(DeviceKind::Mousepad, 0x150a).is_empty());
        let headset = |pid| tabs(DeviceKind::Headset, pid);
        assert_eq!(headset(nova::WIRELESS), [Headset, Screens]);
        assert!(headset(0x1250).is_empty());
        assert!(tabs(DeviceKind::Microphone, 0x1b04).is_empty());
        assert!(tabs(DeviceKind::Speakers, 0x1a00).is_empty());
    }

    #[test]
    fn sound_and_brand_settings_never_repeat_on_a_device() {
        for kind in DeviceKind::ALL {
            let shown = Scope::Device(kind).tabs(&[keyboards::APEX_7_TKL, nova::WIRELESS]);
            for tab in [Tab::Mix, Tab::Equalizer, Tab::Mic, Tab::Program] {
                assert!(!shown.contains(&tab) && !Tab::DEVICE.contains(&tab));
            }
        }
        assert_eq!(Scope::Audio.tabs(&[]), Tab::SOUND);
        assert_eq!(Scope::Settings.tabs(&[]), [Tab::Program]);
    }

    #[test]
    fn a_tool_fits_the_same_devices_on_the_brand_page() {
        for tab in Tab::DEVICE {
            let models = [keyboards::APEX_7_TKL, nova::WIRELESS];
            for kind in DeviceKind::ALL {
                let shown = Scope::Device(kind).tabs(&models).contains(&tab);
                assert_eq!(shown, tab.kinds().contains(&kind), "{tab:?} {kind:?}");
            }
        }
    }

    #[test]
    fn oled_editor_targets_the_device_opened_in_the_hub() {
        for (kind, place) in [
            (DeviceKind::Keyboard, Place::Keyboard),
            (DeviceKind::Headset, Place::Station),
        ] {
            let editor = Editor::new(Scope::Device(kind).screen());
            assert_eq!(editor.shown(), Some((place, 0)));
        }
    }
}

pub fn macro_page(cx: &mut App) -> AnyView {
    open(Scope::Devices, Tab::Macros, None, cx).into()
}
