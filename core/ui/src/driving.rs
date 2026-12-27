//! Okno: pasek zakładek, wspólny stan i wysyłanie zmian do silnika.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::{
    DeviceKind, device_panel, field::FieldEditor, link::Message, panel::PanelView, widgets::*,
};
use gpui::{
    AnyElement, AnyView, App, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, PathPromptOptions, Render, Styled, WeakEntity, Window, div, prelude::*, px, rgb,
};
use ngine_core::{
    device::Topic,
    driving::{Action, Connection, Profile},
    lights::Shape,
};

mod capture;
mod pages;
mod provider;
use capture::{Capture, Goal};
use pages::memory::Draft;
pub use provider::*;
type Cx<'a> = gpui::Context<'a, Panel>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Wheel,
    Force,
    Leds,
    /// Kierownica z regulowanym zakresem, bez własnego podglądu na żywo.
    Rotation,
    /// Wspólna strona wszystkich pozostałych urządzeń.
    Gadgets,
    Assignments,
    Memory,
    Buttons,
    Macros,
    Games,
    Program,
}

/// Zakładka, jej nazwa, ikona i grupa w pasku bocznym.
type Section = (Tab, &'static str, Icon, &'static str);
const ROTATION: Section = (
    Tab::Rotation,
    "Ustawienia urządzenia",
    Icon::Wheel,
    "Urządzenia",
);
const GADGETS: Section = (Tab::Gadgets, "Inne urządzenia", Icon::Mouse, "Urządzenia");
const GAMES: Section = (Tab::Games, "Gry", Icon::Gamepad, "Granie");
const TABS: [Section; 7] = [
    (Tab::Wheel, "Kierownica", Icon::Wheel, "Urządzenia"),
    (Tab::Force, "Siła", Icon::Force, "Urządzenia"),
    (Tab::Leds, "Diody", Icon::Lamp, "Urządzenia"),
    GADGETS,
    (Tab::Buttons, "Przyciski", Icon::Buttons, "Granie"),
    (Tab::Macros, "Makra", Icon::Bolt, "Granie"),
    GAMES,
];

/// Zakładki, które dokładamy do wspólnej strony urządzenia.
const EDITORS: [Tab; 3] = [Tab::Assignments, Tab::Macros, Tab::Memory];

/// Ten sam filtr decyduje o zakładkach i zawartości każdej z nich.
fn selected(gadget: &Gadget, device: Option<DeviceKind>, instance: Option<&str>) -> bool {
    instance.is_none_or(|id| gadget.instance == id) && device.is_none_or(|kind| gadget.kind == kind)
}

impl Tab {
    fn supports(self, gadget: &Gadget) -> bool {
        match self {
            Self::Rotation => gadget.kind == DeviceKind::Wheel,
            Self::Gadgets => gadget.kind != DeviceKind::Wheel,
            Self::Assignments | Self::Macros => !gadget.buttons.is_empty(),
            Self::Memory => gadget
                .onboard
                .as_ref()
                .is_some_and(|o| !o.profiles.is_empty()),
            _ => false,
        }
    }

    /// Strony, na których widać błędy kierownicy i gier.
    fn is_about_wheel(self) -> bool {
        matches!(
            self,
            Self::Wheel | Self::Force | Self::Leds | Self::Buttons | Self::Games
        )
    }

    fn editor(self, view: PanelView) -> device_panel::Editor {
        if self == Self::Program {
            return device_panel::Editor {
                id: "integration-settings",
                title: ngine_core::t!("device.integration"),
                icon: Icon::Gear,
                kinds: &[],
                joins: None,
                group: None,
                view,
            };
        }
        // Klawisze G mają też niektóre słuchawki.
        const WITH_BUTTONS: &[DeviceKind] =
            &[DeviceKind::Mouse, DeviceKind::Keyboard, DeviceKind::Headset];
        let (id, title, icon, kinds) = match self {
            Self::Assignments => (
                "assignments",
                ngine_core::t!("life.buttons.bindings"),
                Icon::Buttons,
                WITH_BUTTONS,
            ),
            Self::Macros => (
                "macros",
                ngine_core::t!("life.macros.title"),
                Icon::Bolt,
                WITH_BUTTONS,
            ),
            _ => (
                "memory",
                ngine_core::t!("life.gadgets.memory_tab"),
                Icon::Save,
                &[DeviceKind::Mouse][..],
            ),
        };
        device_panel::Editor {
            id,
            title,
            icon,
            kinds,
            joins: self.joins(),
            group: Some(if self == Self::Memory {
                device_panel::TaskGroup::Performance
            } else {
                device_panel::TaskGroup::Input
            }),
            view,
        }
    }

    fn joins(self) -> Option<Topic> {
        match self {
            Self::Assignments => Some(Topic::Buttons),
            Self::Memory => Some(Topic::Sensitivity),
            _ => None,
        }
    }
}

/// Kierownice, które widać było od otwarcia okna. Po odłączeniu ich strony
/// zostają, żeby użytkownik nie stracił miejsca.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Wheels {
    /// Kierownica z modułem siły zwrotnej.
    classic: bool,
    /// Kierownica z samym ustawieniem zakresu.
    rotation: bool,
}

impl Wheels {
    fn any(self) -> bool {
        self.classic || self.rotation
    }

    fn notice(&mut self, state: &State) {
        self.classic |= state.wheel != Connection::Absent;
        self.rotation |= state.gadgets.iter().any(|g| Tab::Rotation.supports(g));
    }
}

fn sections(
    device: Option<DeviceKind>,
    instance: Option<&str>,
    state: &State,
    wheels: Wheels,
    was_rotation: bool,
    hub: bool,
) -> Vec<Section> {
    let mut tabs = device_sections(device, instance, state, wheels, was_rotation);
    if hub {
        tabs.retain(|item| item.0 != Tab::Macros);
        // Kierownica ma własny pasek. Pozostałe urządzenia używają
        // edytora we wspólnym panelu, bez drugiego połączenia z silnikiem.
        if device == Some(DeviceKind::Wheel) {
            tabs.push((
                Tab::Program,
                ngine_core::t!("device.integration"),
                Icon::Gear,
                "",
            ));
        }
    }
    tabs
}

fn device_sections(
    device: Option<DeviceKind>,
    instance: Option<&str>,
    state: &State,
    wheels: Wheels,
    was_rotation: bool,
) -> Vec<Section> {
    if device.is_none() {
        // Bez kierownicy zostaje sama wspólna strona, taka jak w hubie.
        let shown = |tab| match tab {
            Tab::Gadgets => true,
            _ => wheels.classic,
        };
        let rotation = wheels.rotation.then_some(ROTATION);
        let tabs = TABS.into_iter().filter(|(tab, ..)| shown(*tab));
        return rotation.into_iter().chain(tabs).collect();
    }
    if device != Some(DeviceKind::Wheel) {
        return vec![GADGETS];
    }
    // Po odłączeniu kierownicy z regulowanym zakresem nie przełączamy jej panelu na
    // sterowanie inną, klasyczną kierownicą.
    let mut gadgets = state.gadgets.iter();
    if was_rotation || gadgets.any(|gadget| selected(gadget, device, instance)) {
        // Skrót z „Profili gier” nie wybiera konkretnej kierownicy. Pozostaw
        // dostęp do zapisanych gier, również gdy w tle pojawi się drugi model.
        return if instance.is_none() {
            vec![ROTATION, GAMES]
        } else {
            vec![ROTATION]
        };
    }
    let model = state.capabilities;
    TABS.into_iter()
        .filter(|(tab, ..)| match tab {
            Tab::Wheel | Tab::Force | Tab::Games => true,
            Tab::Leds => model.is_none_or(|m| m.leds),
            Tab::Buttons | Tab::Macros => state.wheel.is_live(),
            _ => false,
        })
        .collect()
}

/// Zakładki wspólnej strony. Raz poznane zostają, gdy urządzenie zaśnie.
///
/// Strona kilku urządzeń (`several`) od razu ma wszystkie edytory, a rodzaj
/// urządzenia odsiewa hub. Zamontowana ponownie zostałaby z jednym urządzeniem,
/// bo hub filtruje wtedy według wybranego.
fn editors(before: &[Tab], gadgets: &[&Gadget], several: bool, hub: bool) -> Vec<Tab> {
    let shown = |tab: &Tab| match tab {
        Tab::Macros if hub => false,
        _ if before.contains(tab) => true,
        _ => several || gadgets.iter().any(|gadget| tab.supports(gadget)),
    };
    EDITORS
        .into_iter()
        .filter(shown)
        .chain(hub.then_some(Tab::Program))
        .collect()
}

/// Jedna zakładka wspólnej strony. Stan i połączenie ma `Panel`, który sam
/// trzyma tę stronę, więc trzymanie go tutaj nie pozwoliłoby jej zamknąć.
struct EditorView {
    panel: WeakEntity<Panel>,
    tab: Tab,
}

impl EditorView {
    fn new(panel: WeakEntity<Panel>, tab: Tab, cx: &mut Context<Self>) -> Self {
        if let Some(panel) = panel.upgrade() {
            cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        }
        Self { panel, tab }
    }
}

impl Render for EditorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab;
        let page = self.panel.update(cx, |panel, cx| panel.editor(tab, cx));
        div().children(page.ok())
    }
}

/// Samodzielna strona ustawień lub biblioteki makr.
struct SettingsView(Entity<Panel>, Tab);

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.0.update(cx, |panel, cx| panel.editor(self.1, cx));
        div().child(page)
    }
}

pub fn settings<P: Provider>(cx: &mut App) -> PanelView {
    let panel = cx.new(|cx| {
        let mut panel = Panel::new::<P>(Tab::Wheel, None, None, cx);
        panel.go(Tab::Program);
        panel
    });
    PanelView::new(cx.new(|cx| {
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        SettingsView(panel, Tab::Program)
    }))
}

/// Urządzenie i jego diody, tak jak zna je teraz wspólna strona.
type Described = Vec<(String, Option<Shape>)>;

fn describe(gadgets: &[&Gadget]) -> Described {
    let gadgets = gadgets.iter();
    gadgets
        .map(|gadget| (gadget.instance.clone(), gadget.shape.clone()))
        .collect()
}

struct Panel {
    source: Source,
    dispatch: Box<dyn Fn(Command)>,
    pub online: bool,
    pub config: Config,
    pub state: State,
    pub live: Live,
    pub stale_report: bool,
    pub(crate) tab: Tab,
    tabs: Vec<Section>,
    pub device: Option<DeviceKind>,
    pub instance: Option<String>,
    controls: Controls<Self>,
    pub capture: Option<Capture>,
    pub library: std::cell::OnceCell<AnyView>,
    /// Gra, której profil jest edytowany, albo profil podstawowy.
    pub game: Option<usize>,
    /// Czy zakładka Przyciski pokazuje warstwę z modyfikatorem.
    pub shifted: bool,
    /// Zestaw klawiszy G, który pokazuje zakładka Inne urządzenia.
    pub bank: u8,
    /// Urządzenie, którego strona jest otwarta. `None` przy jedynym.
    pub shown: Option<String>,
    /// Profil z pamięci myszy w trakcie zmian.
    pub draft: Option<Draft>,
    /// Czekamy na wynik zapisu, bo zmienia on też karty wspólnego panelu.
    saving_memory: bool,
    /// Wspólna strona urządzeń z naszymi zakładkami.
    shared: Option<AnyView>,
    editors: Vec<Tab>,
    described: Described,
    pub wheels: Wheels,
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

pub fn mount<P: Provider>(name: Option<&str>, cx: &mut App) -> PanelView {
    let device = name.and_then(DeviceKind::from_id);
    let instance = device
        .and_then(|_| crate::selected_device(cx))
        .map(str::to_owned);
    let tab = TABS
        .iter()
        .find(|(_, label, ..)| {
            name.is_some_and(|name| label.to_lowercase().starts_with(&name.to_lowercase()))
        })
        .map_or(Tab::Wheel, |(tab, ..)| *tab);
    let panel = cx.new(|cx| Panel::new::<P>(tab, device, instance, cx));
    if device != Some(DeviceKind::Wheel) {
        panel.update(cx, |panel, cx| panel.mount_shared(cx));
    }
    PanelView::new(panel)
}

/// A fixed sample never opens a provider, starts an engine or sends a command.
#[cfg(debug_assertions)]
pub fn preview(source: Source, state: State, live: Live, stale: bool, cx: &mut App) -> PanelView {
    let panel = cx.new(|cx| {
        let mut panel = Panel::from_source(
            source,
            Box::new(|_| {}),
            Tab::Wheel,
            Some(DeviceKind::Wheel),
            None,
            cx,
        );
        panel.online = true;
        panel.receive(Message::Update(Update::State(Box::new(state))), cx);
        panel.receive(Message::Update(Update::Live(live)), cx);
        panel.stale_report = stale;
        panel
    });
    PanelView::new(panel)
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.flush_gadgets();
        if self.sending {
            self.send_config();
        }
        self.send(Command::Viewing(false));
    }
}

impl Panel {
    fn new<P: Provider>(
        tab: Tab,
        device: Option<DeviceKind>,
        instance: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let source = P::source();
        let (driver, inbox) = P::open();
        // Jedna sesja dla wszystkich podstron. Odbiornik nie przedłuża
        // życia sterownika po zamknięciu ostatniego okna.
        let driver = std::rc::Rc::new(std::cell::RefCell::new(driver));
        let weak = std::rc::Rc::downgrade(&driver);
        cx.spawn(async move |panel, cx| {
            while let Ok(message) = inbox.recv().await {
                let message = match message {
                    Message::Online => Message::Online,
                    Message::Offline => Message::Offline,
                    Message::Update(reply) => {
                        let Some(driver) = weak.upgrade() else { return };
                        let Some(update) = driver.borrow_mut().update(reply) else {
                            continue;
                        };
                        Message::Update(update)
                    }
                };
                let result = panel.update(cx, |panel, cx| {
                    panel.receive(message, cx);
                    cx.notify();
                });
                if result.is_err() {
                    return;
                }
            }
        })
        .detach();
        let dispatch = Box::new(move |command| driver.borrow().send(command));
        Self::from_source(source, dispatch, tab, device, instance, cx)
    }

    fn from_source(
        source: Source,
        dispatch: Box<dyn Fn(Command)>,
        mut tab: Tab,
        device: Option<DeviceKind>,
        instance: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (low, high) = source.force_limits;
        let power = 30u8.clamp(low, high.max(low));
        let wheels = Wheels {
            classic: device.is_none() && (source.has_wheel)(),
            rotation: false,
        };
        let mut tabs = Vec::new();
        // Strona kierownicy czeka na silnik, bo zależy od jej modelu.
        if device != Some(DeviceKind::Wheel) {
            tabs = sections(
                device,
                None,
                &State::default(),
                wheels,
                false,
                crate::in_hub(cx),
            );
        }
        if !tabs.is_empty() && !tabs.iter().any(|item| item.0 == tab) {
            tab = tabs[0].0;
        }
        Self {
            dispatch,
            source,
            online: false,
            config: Config::default(),
            state: State::default(),
            live: Live::default(),
            stale_report: false,
            tab,
            tabs,
            device,
            instance,
            controls: Controls::new(cx),
            capture: None,
            library: Default::default(),
            game: None,
            shifted: false,
            bank: 0,
            shown: None,
            draft: None,
            saving_memory: false,
            shared: None,
            editors: Vec::new(),
            described: Vec::new(),
            wheels,
            power,
            sending: false,
            pending_gadgets: BTreeMap::new(),
        }
    }

    fn receive(&mut self, message: Message<Update>, cx: &mut Context<Self>) {
        match message {
            Message::Online => {
                self.online = true;
                self.watch();
            }
            Message::Offline => {
                self.online = false;
                self.live = Live::default();
                self.stale_report = false;
                self.pending_gadgets.clear();
                self.saving_memory = false;
                self.capture = None;
                self.draft = None;
            }
            Message::Update(Update::Config(mut config)) => {
                for id in self.pending_gadgets.keys() {
                    if let Some(settings) = self.config.gadgets.get(id) {
                        config.gadgets.insert(id.clone(), settings.clone());
                    }
                }
                if self.config.macros != config.macros {
                    self.library.take();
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
                if let Some(draft) = &mut self.draft {
                    draft.follow(&state.gadgets);
                }
                // Uruchomiona gra od razu pokazuje swój profil.
                if state.game != self.state.game && state.game.is_some() {
                    self.game = state.game;
                }
                if self.state.wheel != state.wheel {
                    self.live = Live::default();
                    self.stale_report = false;
                }
                let old = std::mem::replace(&mut self.state, *state);
                self.wheels.notice(&self.state);
                self.update_shared(&old, cx);
                let was_rotation = self.instance.is_some() && self.has_tab(Tab::Rotation);
                self.tabs = sections(
                    self.device,
                    self.instance.as_deref(),
                    &self.state,
                    self.wheels,
                    was_rotation,
                    crate::in_hub(cx),
                );
                if !self.has_tab(self.tab)
                    && let Some((first, ..)) = self.tabs.first()
                {
                    self.go(*first);
                }
            }
            Message::Update(Update::Live(live)) => {
                self.live = live;
                self.stale_report = false;
            }
        }
    }

    /// Urządzenia tej strony, które mają daną zakładkę.
    fn gadgets(&self, tab: Tab) -> Vec<&Gadget> {
        let ours = |g: &&Gadget| selected(g, self.device, self.instance.as_deref());
        let gadgets = self.state.gadgets.iter().filter(ours);
        gadgets.filter(|gadget| tab.supports(gadget)).collect()
    }

    /// Po przejściu do innego urządzenia klawisz nie może trafić do przycisku,
    /// którego już nie widać. Powrót do okna marki czyści wybór w hubie, ale
    /// wspólna strona pokazuje wtedy dalej to samo urządzenie.
    fn follow_device(&mut self, cx: &mut Context<Self>) {
        let now = crate::selected_device(cx);
        if now.is_some() && now != self.shown.as_deref() {
            self.shown = now.map(str::to_owned);
            self.menu = None;
            self.capture = None;
            self.field = None;
        }
    }

    fn mount_shared(&mut self, cx: &mut Context<Self>) {
        let cached;
        let known = if self.online {
            &self.state.gadgets
        } else {
            cached = (self.source.known)();
            &cached
        };
        let known: Vec<_> = known
            .iter()
            .filter(|g| selected(g, self.device, self.instance.as_deref()))
            .filter(|gadget| Tab::Gadgets.supports(gadget))
            .collect();
        self.described = describe(&known);
        self.editors = self.wanted_editors(&known, cx);
        let panel = cx.weak_entity();
        let views = self
            .editors
            .iter()
            .map(|tab| {
                let view = cx.new(|cx| EditorView::new(panel.clone(), *tab, cx));
                tab.editor(PanelView::new(view))
            })
            .collect();
        self.shared = Some(
            device_panel::mount_with(
                self.source.integration,
                self.source.connected,
                self.device.map(DeviceKind::id),
                views,
                cx,
            )
            .0,
        );
    }

    fn wanted_editors(&self, gadgets: &[&Gadget], cx: &App) -> Vec<Tab> {
        let several = self.instance.is_none();
        editors(&self.editors, gadgets, several, crate::in_hub(cx))
    }

    /// Wspólna strona sama nie widzi, że silnik poznał diody i możliwości
    /// urządzenia ani że edytor zapisał coś w jego pamięci.
    fn update_shared(&mut self, old: &State, cx: &mut Context<Self>) {
        let saved = self.saving_memory
            && old.gadgets.iter().map(|g| &g.onboard).ne(self
                .state
                .gadgets
                .iter()
                .map(|g| &g.onboard));
        self.saving_memory &= !saved && self.state.error.is_none();
        // Inna strona huba mogła zmienić wybrane urządzenie, a wspólna strona
        // czyta je przy montowaniu.
        let selected = crate::selected_device(cx);
        let ours = self.instance.is_none() || selected == self.instance.as_deref();
        if self.shared.is_none() || !ours {
            return;
        }
        let gadgets = self.gadgets(Tab::Gadgets);
        let described = describe(&gadgets);
        let wanted = self.wanted_editors(&gadgets, cx);
        // Uśpione urządzenie nie zamyka swojej strony.
        let asleep = self.device.is_some() && described.is_empty();
        if wanted != self.editors {
            self.mount_shared(cx);
        } else if saved || (described != self.described && !asleep) {
            self.described = described;
            device_panel::reload(cx);
        }
    }

    fn order_memory(&mut self, gadget: String, connection: u64, order: OnboardOrder) {
        self.saving_memory = true;
        self.send(Command::Onboard(gadget, connection, order));
    }

    /// Mówi silnikowi, czy otwarta zakładka pokazuje kierownicę na żywo.
    fn watch(&self) {
        let lively = matches!(self.tab, Tab::Wheel | Tab::Leds | Tab::Buttons | Tab::Force);
        self.send(Command::Viewing(lively));
    }

    fn has_tab(&self, tab: Tab) -> bool {
        self.tabs.iter().any(|item| item.0 == tab)
    }

    fn go(&mut self, tab: Tab) {
        // Silnik wysyła wyłącznie zmiany. Nieruchoma kierownica nie starzeje
        // się od samego upływu czasu. Po wznowieniu obserwacji czekamy na ramkę.
        if !matches!(self.tab, Tab::Wheel | Tab::Leds | Tab::Buttons | Tab::Force) {
            self.stale_report = self.live.report.is_some();
        }
        self.tab = tab;
        self.dragging = None;
        self.menu = None;
        self.capture = None;
        self.field = None;
        self.watch();
    }

    /// Edytowany profil.
    fn profile(&self) -> &Profile {
        self.config.profile(self.game)
    }

    fn edit_profile(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Profile)) {
        let game = self.game;
        self.edit(cx, |config| change(config.profile_mut(game)));
    }

    fn send(&self, command: Command) {
        (self.dispatch)(command);
    }
    fn send_config(&self) {
        self.send(Command::Config {
            profile: self.config.profile.clone(),
            games: self.config.games.clone(),
            macros: self.config.macros.clone(),
        });
    }

    /// Każda mysz ma niezależny zestaw zmian. Kilka przesunięć suwaka
    /// w tej samej klatce wysyłamy jako jedno polecenie.
    fn edit_gadget(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut GadgetSettings),
    ) {
        let mut matches = self.state.gadgets.iter().filter(|g| g.id == id);
        let Some(device) = matches.next() else { return };
        if matches.next().is_some() || !self.online {
            return;
        }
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
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Config)) {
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
                panel.send_config();
            });
        })
        .detach();
    }

    fn choose_file(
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

    /// Przypisuje akcję przyciskowi kierownicy albo innego urządzenia.
    fn assign(&mut self, goal: &Goal, action: Option<Action>, cx: &mut Context<Self>) {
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
        }
    }

    fn page(&self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        match tab {
            Tab::Wheel => pages::wheel::page(self, cx),
            Tab::Force => pages::force::page(self, cx),
            Tab::Leds => pages::leds::page(self, cx),
            Tab::Rotation => pages::gadgets::wheels(self, cx),
            Tab::Assignments | Tab::Memory => pages::gadgets::editor(self, tab, cx),
            Tab::Gadgets => div().children(self.shared.clone()).into_any_element(),
            Tab::Buttons => pages::buttons::page(self, cx),
            Tab::Macros => pages::macros::page(self, cx),
            Tab::Games => pages::games::page(self, cx),
            Tab::Program => pages::program::page(self, cx),
        }
    }

    fn offline(&self, cx: &mut Context<Self>) -> AnyElement {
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
            .children(self.wheels.any().then(|| {
                div()
                    .text_color(rgb(TEXT_DIM))
                    .child(ngine_core::t!("life.wheel.offline_hint"))
            }))
            .child(primary(
                "start",
                Icon::Play,
                ngine_core::t!("life.panel.start"),
                cx,
                |panel, _| {
                    (panel.source.start)();
                },
            ))
            .into_any_element()
    }
}

impl Panel {
    /// Ostrzeżenia silnika nad stroną. Błędy kierownicy widać tylko przy niej.
    fn advice(&self, advice: Advice) -> &'static str {
        (self.source.notice)(advice)
    }

    fn banners(&self) -> Vec<gpui::Div> {
        let conflict = self.advice(Advice::Conflict).to_owned();
        let mut texts: Vec<String> = Vec::new();
        texts.extend(self.state.hub_running.then_some(conflict));
        texts.extend(self.state.error.clone());
        if self.tab.is_about_wheel() {
            texts.extend(self.state.wheel_error.clone());
        }
        if self.tab == Tab::Gadgets {
            for gadget in self.gadgets(Tab::Gadgets) {
                let dark = ngine_core::t!("life.error.lights").to_owned();
                let dark = gadget.refuses_colors.then_some(dark);
                let errors = gadget.error.clone().into_iter().chain(dark);
                texts.extend(errors.map(|error| format!("{}: {error}", gadget.name)));
            }
        }
        texts.into_iter().map(banner).collect()
    }

    /// Zawartość naszej zakładki na wspólnej stronie urządzenia.
    fn editor(&self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        if self.online {
            self.page(tab, cx)
        } else {
            self.offline(cx)
        }
    }

    fn whole_page(&self, cx: &mut Context<Self>) -> gpui::Div {
        // Wspólna strona sama uruchamia silnik i sama się przewija.
        let shared = self.shared.clone().filter(|_| self.tab == Tab::Gadgets);
        let has_side = self.tabs.len() > 1;
        let page = format!("{:?}", self.tab);
        let content = if let Some(shared) = shared {
            let banners = self.banners();
            let banners = (!banners.is_empty())
                .then(|| column().flex_none().gap_2().px_6().pt_4().children(banners));
            let whole = column()
                .size_full()
                .children(banners)
                .child(div().flex_1().min_h_0().child(shared));
            if !has_side {
                return whole;
            }
            whole.into_any_element()
        } else if self.online {
            panel_page()
                .children(self.banners())
                .child(self.page(self.tab, cx))
                .into_any_element()
        } else {
            self.offline(cx)
        };
        if !has_side {
            return device_page(page, content);
        }
        let groups = [
            TabGroup {
                title: "Kierownica",
                icon: Icon::Wheel,
                tabs: &[Tab::Wheel, Tab::Force, Tab::Leds],
            },
            TabGroup {
                title: ngine_core::t!("life.buttons.bindings"),
                icon: Icon::Buttons,
                tabs: &[Tab::Buttons, Tab::Macros],
            },
        ];
        let side = grouped_sidebar(&self.tabs, &groups, self.tab, cx, |panel, tab, _| {
            panel.go(tab)
        });
        panel_layout(side, page, content)
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_device(cx);
        let page = self.whole_page(cx);
        let focus = self.shortcut_focus(window, cx);
        page.track_focus(&focus).on_key_down(cx.listener(
            |panel, event: &KeyDownEvent, window, cx| {
                if panel.shortcut(event, window, cx) || panel.field_key(event, cx) {
                    cx.stop_propagation();
                }
            },
        ))
    }
}

pub fn macro_page<P: Provider>(cx: &mut App) -> PanelView {
    let panel = cx.new(|cx| Panel::new::<P>(Tab::Wheel, None, None, cx));
    PanelView::new(cx.new(|cx| {
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        SettingsView(panel, Tab::Macros)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(kind: Option<DeviceKind>, id: Option<&str>, state: &State) -> Vec<Tab> {
        let mut wheels = Wheels::default();
        wheels.notice(state);
        sections(kind, id, state, wheels, false, false)
            .into_iter()
            .map(|section| section.0)
            .collect()
    }

    fn mouse(buttons: usize, profiles: usize) -> Gadget {
        let button = |number| Button {
            number,
            name: "Button".into(),
        };
        Gadget {
            kind: DeviceKind::Mouse,
            instance: "receiver:1".into(),
            buttons: (0..buttons as u8).map(button).collect(),
            onboard: Some(Onboard {
                profiles: vec![Stored::default(); profiles],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn mouse_editors_share_the_corresponding_device_tabs() {
        assert_eq!(Tab::Assignments.joins(), Some(Topic::Buttons));
        assert_eq!(Tab::Memory.joins(), Some(Topic::Sensitivity));
        assert_eq!(Tab::Macros.joins(), None);
    }

    #[test]
    fn a_page_has_only_the_editors_its_devices_support() {
        // Puste przyciski i pamięć nie dają strony, na której nie ma co zapisać.
        assert_eq!(editors(&[], &[&mouse(0, 0)], false, false), []);
        let all = [Tab::Assignments, Tab::Macros, Tab::Memory];
        assert_eq!(editors(&[], &[&mouse(1, 1)], false, false), all);
        assert_eq!(editors(&[], &[&mouse(0, 1)], false, false), [Tab::Memory]);
        // Uśpiona mysz zachowuje zakładki.
        assert_eq!(editors(&all, &[], false, false), all);
    }

    #[test]
    fn a_page_of_several_devices_never_has_to_be_mounted_again() {
        let first = editors(&[], &[], true, false);
        assert_eq!(first, EDITORS);
        // Silnik poznał mysz, a potem podłączono kierownicę.
        assert_eq!(editors(&first, &[&mouse(1, 0)], true, false), first);
    }

    #[test]
    fn hub_places_engine_settings_on_each_device_without_duplicate_tabs() {
        let shown = editors(&[], &[&mouse(1, 1)], false, true);
        assert_eq!(shown, [Tab::Assignments, Tab::Memory, Tab::Program]);
        assert_eq!(editors(&shown, &[], false, true), shown);
        for rotation in [false, true] {
            let tabs = sections(
                Some(DeviceKind::Wheel),
                Some("w"),
                &State::default(),
                Wheels::default(),
                rotation,
                true,
            );
            assert_eq!(tabs.iter().filter(|item| item.0 == Tab::Program).count(), 1);
            assert!(tabs.iter().all(|item| item.0 != Tab::Macros));
        }
    }

    #[test]
    fn devices_are_told_apart_by_kind_and_receiver_slot() {
        let gadget = mouse(1, 1);
        let kind = Some(DeviceKind::Mouse);
        assert!(selected(&gadget, kind, Some("receiver:1")));
        assert!(selected(&gadget, None, None));
        assert!(!selected(&gadget, kind, Some("receiver:2")));
        assert!(!selected(&gadget, Some(DeviceKind::Keyboard), None));
    }

    #[test]
    fn without_a_wheel_the_window_is_the_shared_page() {
        let mut state = State {
            gadgets: vec![mouse(1, 1)],
            ..Default::default()
        };
        assert_eq!(tabs(None, None, &state), [Tab::Gadgets]);
        assert_eq!(
            tabs(Some(DeviceKind::Mouse), Some("receiver:1"), &state),
            [Tab::Gadgets]
        );
        state.wheel = Connection::Switching;
        assert_eq!(tabs(None, None, &state), TABS.map(|section| section.0));
        state.wheel = Connection::Absent;
        state.gadgets[0].kind = DeviceKind::Wheel;
        assert_eq!(tabs(None, None, &state), [Tab::Rotation, Tab::Gadgets]);
    }

    #[test]
    fn wheel_pages_follow_the_models_report_and_led_support() {
        for (leds, live) in [(true, true), (false, true), (true, false), (false, false)] {
            let state = State {
                wheel: Connection::Ready {
                    name: "Wheel".into(),
                    live,
                },
                capabilities: Some(Wheel { leds, axes: live }),
                ..Default::default()
            };
            let pages = tabs(Some(DeviceKind::Wheel), Some("classic"), &state);
            assert!(pages.contains(&Tab::Games));
            assert_eq!(pages.contains(&Tab::Leds), leds);
            assert_eq!(pages.contains(&Tab::Buttons), live);
            assert_eq!(pages.contains(&Tab::Macros), live);
            assert!(!pages.contains(&Tab::Program));
        }
    }

    #[test]
    fn removing_rotation_wheel_does_not_switch_to_another_wheel() {
        let mut state = State {
            wheel: Connection::Ready {
                name: "Wheel".into(),
                live: true,
            },
            gadgets: vec![Gadget {
                kind: DeviceKind::Wheel,
                instance: "rotation".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let wheel = Some(DeviceKind::Wheel);
        assert_eq!(tabs(wheel, None, &state), [Tab::Rotation, Tab::Games]);
        assert_eq!(tabs(wheel, Some("rotation"), &state), [Tab::Rotation]);
        assert!(tabs(wheel, Some("classic"), &state).contains(&Tab::Force));
        state.gadgets.clear();
        let pages = sections(
            wheel,
            Some("rotation"),
            &state,
            Wheels::default(),
            true,
            false,
        );
        assert_eq!(pages, [ROTATION]);
    }
}
