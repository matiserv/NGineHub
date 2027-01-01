//! Jedna strona urządzenia dla wszystkich marek. Integracja podaje listę
//! urządzeń, a rysunek, zakładki, efekty, zapis i komunikaty należą do strony.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, AnyView, App, Context, Entity, IntoElement, Render, Window, prelude::*};
use ngine_core::{
    device::{Connection, Error, Origin, Setting, Settings, Topic, Value, history::History},
    fans::{self, FanControl},
    lights::Shape,
    t, trace,
};

use crate::{
    DeviceKind, Integration,
    artwork::{self, Artwork},
    field::FieldEditor,
    host::HubMode,
    icons::Icon,
    selected_device,
    widgets::*,
};

mod aliases;
mod cache;
mod calibration;
mod digital;
mod graphs;
mod light;
mod macros;
mod pad;
mod recovery;
pub(crate) mod restore;
mod switches;
mod view;
mod wear;

pub(crate) use cache::cached_profiles;
use light::Light;
use recovery::{Proposal, Review};
use restore::{Earlier, HistoryWarning, Rescue, Talk};
use view::Target;

/// Zapis jest niezależny od odświeżania okna, także po jego zminimalizowaniu.
const SAVE_POLL: Duration = Duration::from_millis(16);
const STILL: Duration = Duration::from_millis(200);
/// Podgląd nacisku pyta samo urządzenie, więc rzadziej niż rysunek.
const TRAVEL: Duration = Duration::from_millis(40);
const NOTES: Duration = Duration::from_secs(3);

pub struct Device {
    pub kind: DeviceKind,
    pub name: String,
    pub instance: String,
    /// Brak połączenia oznacza model rozpoznany, ale bez znanego protokołu.
    pub connection: Option<Arc<dyn Connection>>,
    /// Diody, do których sterownik marki wysyła kolory z programu. Brak
    /// oznacza, że urządzenie zna tylko efekty zapisane w sobie.
    pub lights: Option<Lights>,
    /// Krótki opis pod nazwą, np. temperatura karty. Może być pusty.
    pub note: String,
}

/// Rozmieszczenie diod i to, co potrafią. Efekty, ich opcje, zapis i podgląd
/// są wspólne dla wszystkich marek.
#[derive(Clone, Debug, PartialEq)]
pub struct Lights {
    pub shape: Shape,
    /// Diody w jednej barwie, np. czerwone w mikrofonie, nie mają kolorów
    /// do wyboru.
    pub single_colour: bool,
    /// Każda zmiana trafia do trwałej pamięci, więc wolno wybrać tylko efekty
    /// bez ruchu, a sterownik wysyła je dopiero po ustaniu zmian.
    pub still: bool,
}

impl From<Shape> for Lights {
    fn from(shape: Shape) -> Self {
        Self {
            shape,
            single_colour: false,
            still: false,
        }
    }
}

/// User tasks are independent from hardware protocol topics. An editor may
/// join a single topic or be a separate subpage within a task.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskGroup {
    Input,
    Performance,
    Visual,
    Audio,
    Gaming,
}

impl TaskGroup {
    fn topic(topic: Topic) -> Self {
        match topic {
            Topic::Keys | Topic::FnKeys | Topic::Macros | Topic::Buttons => Self::Input,
            Topic::Sticks | Topic::Calibration | Topic::Vibration => Self::Input,
            Topic::Sensitivity | Topic::Response | Topic::Power => Self::Performance,
            Topic::Lighting | Topic::Screen => Self::Visual,
            Topic::Sound | Topic::Equaliser => Self::Audio,
            Topic::GameMode => Self::Gaming,
        }
    }
}

/// Dodatkowa zakładka strony urządzenia, np. ekran OLED albo makra.
pub struct Editor {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: Icon,
    /// Rodzaje urządzeń, przy których pokazać zakładkę. Pusta lista: wszystkie.
    pub kinds: &'static [DeviceKind],
    /// Temat, do którego edytor należy. Jeśli urządzenie ma takie ustawienia,
    /// obie rzeczy stoją na jednej zakładce zamiast na dwóch podobnych.
    pub joins: Option<Topic>,
    pub group: Option<TaskGroup>,
    pub view: crate::panel::PanelView,
}

impl Editor {
    fn suits(&self, kind: Option<DeviceKind>) -> bool {
        self.kinds.is_empty() || kind.is_none_or(|kind| self.kinds.contains(&kind))
    }
}

/// Ustawione na czas montowania strony zostawia na niej jeden temat.
pub(crate) struct Only(pub Option<Topic>);
impl gpui::Global for Only {}

/// Które ustawienia pokazuje strona.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Range {
    #[default]
    All,
    /// Korektor ma wspólna strona Audio.
    WithoutEqualiser,
    Only(Topic),
}

impl Range {
    fn now(cx: &App) -> Self {
        match cx.try_global::<Only>().and_then(|only| only.0) {
            Some(topic) => Self::Only(topic),
            None if cx.has_global::<crate::sound::Present>() => Self::WithoutEqualiser,
            None => Self::All,
        }
    }

    fn shows(self, topic: Topic) -> bool {
        match self {
            Self::All => true,
            Self::WithoutEqualiser => topic != Topic::Equaliser,
            Self::Only(only) => topic == only,
        }
    }

    // Keep the protocol topics distinct. Only mice and gamepads group them.
    fn tab_topic(self, kind: DeviceKind, topic: Topic) -> Topic {
        if topic != Topic::Response || matches!(self, Self::Only(_)) {
            return topic;
        }
        match kind {
            DeviceKind::Mouse => Topic::Sensitivity,
            DeviceKind::Gamepad => Topic::Sticks,
            _ => topic,
        }
    }
}

impl Device {
    fn matches(&self, kind: Option<DeviceKind>, instance: Option<&str>) -> bool {
        kind.is_none_or(|kind| kind == self.kind)
            && instance.is_none_or(|instance| instance == self.instance)
    }
}

/// `devices` wylicza podłączony sprzęt bez otwierania go.
pub fn mount(
    integration: &'static Integration,
    devices: fn() -> Vec<Device>,
    category: Option<&str>,
    cx: &mut App,
) -> crate::panel::PanelView {
    mount_with(integration, devices, category, Vec::new(), cx)
}

/// `editors` to rozbudowane edytory marki, na przykład korektor albo ekran.
/// Są kolejnymi zakładkami tej samej strony.
pub fn mount_with(
    integration: &'static Integration,
    devices: fn() -> Vec<Device>,
    category: Option<&str>,
    editors: Vec<Editor>,
    cx: &mut App,
) -> crate::panel::PanelView {
    mount_from(integration, move |_| devices(), category, editors, cx)
}

/// Jak `mount_with`, dla marek, których sprzęt poznajemy dopiero po starcie
/// usługi, np. OpenRGB. Po zmianie listy wywołaj `reload`.
pub fn mount_from(
    integration: &'static Integration,
    devices: impl Fn(&App) -> Vec<Device> + 'static,
    category: Option<&str>,
    editors: Vec<Editor>,
    cx: &mut App,
) -> crate::panel::PanelView {
    let kind = category.and_then(DeviceKind::from_id);
    let instance = selected_device(cx).map(str::to_owned);
    let mut editors = editors;
    if integration.input_profiles
        && matches!(kind, None | Some(DeviceKind::Keyboard | DeviceKind::Mouse))
        && !editors.iter().any(|editor| editor.id == "profiles")
        && let Some(view) = crate::bindings::mount(integration, kind, instance.clone(), cx)
    {
        editors.push(Editor {
            id: "profiles",
            title: crate::bindings::SECTION,
            icon: Icon::Buttons,
            kinds: &[DeviceKind::Keyboard, DeviceKind::Mouse],
            joins: None,
            group: Some(TaskGroup::Input),
            view: crate::panel::PanelView::from_view(view),
        });
    }
    crate::panel::PanelView::new(cx.new(|cx| {
        cx.observe_global::<crate::host::Refresh>(Page::reload)
            .detach();
        cx.observe_global::<FamilyRefresh>(move |page: &mut Page, cx| {
            let changed = cx.global::<FamilyRefresh>();
            let own = matches!(integration.rgb, Some(crate::RgbSupport::Controller(h))
                if changed.family == h.family);
            let attached = changed.family == ngine_core::openrgb::Family::RgbNgine
                && page.detected.iter().any(|(_, attached)| *attached);
            if !own && !attached {
                return;
            }
            if changed.controllers {
                page.reconcile(cx, true);
            } else {
                page.update_notes(cx);
            }
        })
        .detach();
        cx.observe_global::<crate::Inventory>(Page::scanned)
            .detach();
        let mut page = Page {
            integration,
            devices: Box::new(devices),
            kind,
            instance,
            detected: Vec::new(),
            panels: Vec::new(),
            away: Vec::new(),
            current: 0,
            editors: editors.into(),
            editor: 0,
            range: Range::now(cx),
        };
        page.detected = page.reports(cx);
        page.reload(cx);
        page.watch_notes(cx);
        page
    }))
}

/// Edytor marki zapisał coś w urządzeniu, więc strona musi odczytać je od nowa.
pub fn reload(cx: &mut App) {
    cx.set_global(crate::host::Refresh);
}

/// A telemetry sample is not a request to reconstruct editors, reread HID
/// settings or reset scroll positions. Roster changes only affect their owner.
struct FamilyRefresh {
    family: ngine_core::openrgb::Family,
    controllers: bool,
}
impl gpui::Global for FamilyRefresh {}
pub(crate) fn refresh_family(family: ngine_core::openrgb::Family, controllers: bool, cx: &mut App) {
    cx.set_global(FamilyRefresh {
        family,
        controllers,
    });
}

type List = Box<dyn Fn(&App) -> Vec<Device>>;

struct Page {
    integration: &'static Integration,
    devices: List,
    kind: Option<DeviceKind>,
    instance: Option<String>,
    /// Zmiana sterownika RGB też wymaga odświeżenia, nawet jeżeli oba
    /// obsługują wspólne światło, a nazwa urządzenia się nie zmieniła.
    detected: Vec<(crate::DetectedDevice, bool)>,
    panels: Vec<Entity<Panel>>,
    /// Odłączone urządzenia z niedokończonym zapisem.
    away: Vec<Place>,
    current: usize,
    editors: Rc<[Editor]>,
    /// Zakładka edytora, gdy żadne urządzenie nie jest podłączone.
    editor: usize,
    range: Range,
}

impl Page {
    fn reports(&self, cx: &App) -> Vec<(crate::DetectedDevice, bool)> {
        let scan = cx.global::<crate::Inventory>();
        scan.reports
            .iter()
            .filter(|r| r.entry.id == self.integration.id)
            .map(|r| &r.device)
            .filter(|d| self.kind.is_none_or(|kind| kind == d.kind))
            .filter(|d| self.instance.is_none() || self.instance == d.instance)
            .map(|d| (d.clone(), scan.companion(d).is_some()))
            .collect()
    }

    fn scanned(&mut self, cx: &mut Context<Self>) {
        // Szybka wymiana w tym samym porcie nie zmienia listy.
        for panel in &self.panels {
            panel.update(cx, |panel, _| panel.doubt_rescue());
        }
        let inventory = cx.global::<crate::Inventory>();
        if !inventory.scanned || inventory.scanning {
            return;
        }
        let detected = self.reports(cx);
        // Po szybkiej wymianie w tym samym porcie albo przyznaniu praw do
        // hidraw identyfikator bywa ten sam, ale poprzedni odczyt zawiódł.
        let retry = !detected.is_empty()
            && (self.panels.is_empty()
                || self
                    .panels
                    .iter()
                    .any(|panel| panel.read(cx).failure.is_some()));
        if detected != self.detected || retry {
            self.detected = detected;
            self.reload(cx);
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.reconcile(cx, false)
    }

    fn reconcile(&mut self, cx: &mut Context<Self>, passive: bool) {
        let devices = (self.devices)(cx);
        // Odświeżenie listy nie może zamknąć zakładki ani zmienić urządzenia.
        let places: Vec<_> = self
            .panels
            .iter()
            .map(|panel| panel.read(cx).place())
            .chain(std::mem::take(&mut self.away))
            .collect();
        let current = places.get(self.current).map(|place| place.key.clone());
        let panels: Vec<_> = devices
            .into_iter()
            .filter(|device| device.matches(self.kind, self.instance.as_deref()))
            .map(|mut device| {
                let rgb_note = crate::hardware::attach_rgb(self.integration, &mut device, cx);
                crate::wear::attach(&mut device, cx);
                let key = light::key(&device);
                let old = places.iter().position(|place| place.key == key);
                // Odczyt w tle (np. po podłączeniu drugiej myszy) nie może
                // wyrzucić niezapisanych zmian ani przerwać trwającego zapisu.
                if let Some(entity) = old.and_then(|index| self.panels.get(index)) {
                    let panel = entity.read(cx);
                    if ((passive
                        && (rgb_note.is_some() || panel.device.lights == device.lights)
                        && panel.failure.is_none())
                        || panel.busy()
                        || panel.light.pending()
                        || panel.aliases.editing()
                        || panel.is_changed())
                        && panel.device.connection.is_some() == device.connection.is_some()
                        && panel.device.name == device.name
                    {
                        entity.update(cx, |panel, cx| {
                            panel.digital = digital::Monitor::new(self.integration, &device, cx);
                            panel.light.set_device(&device);
                            panel.light.set_outputs(crate::rgb_outputs::for_panel(
                                self.integration,
                                &device,
                                cx,
                            ));
                            panel.aliases.zones =
                                crate::hardware::zones(self.integration, &device, cx);
                            panel.update_zone_map();
                            panel.rgb_note = rgb_note;
                            panel.device = device;
                            cx.notify();
                        });
                        return entity.clone();
                    }
                }
                let place = old.map(|index| places[index].clone());
                let artwork = artwork::choose(
                    self.integration.artwork,
                    device.kind,
                    &device.name,
                    Some(&device.instance),
                );
                let (editors, range) = (self.editors.clone(), self.range);
                let entry = cache::open(cx, self.integration.id, &device);
                cx.new(|cx| {
                    let mut panel = Panel::new(device, artwork, editors, range, place, entry, cx);
                    panel.rgb_note = rgb_note;
                    panel.integration = Some(self.integration);
                    panel.digital = digital::Monitor::new(self.integration, &panel.device, cx);
                    panel.aliases = aliases::Aliases::open(self.integration, &panel.device, cx);
                    panel.light.set_outputs(crate::rgb_outputs::for_panel(
                        self.integration,
                        &panel.device,
                        cx,
                    ));
                    panel.update_zone_map();
                    // Render the correct shared/local state in the very first frame.
                    panel.light.joins_desk = crate::devices::joins_desk(&panel.device.instance, cx);
                    panel.light.refresh_settings();
                    panel
                        .light
                        .step(panel.current_tab() == Some(Tab::Topic(Topic::Lighting)));
                    panel
                })
            })
            .collect();
        let present: Vec<_> = panels
            .iter()
            .map(|panel| panel.read(cx).light.key.clone())
            .collect();
        self.away = absent(places, &present);
        self.panels = panels;
        self.current = self
            .panels
            .iter()
            .position(|panel| Some(&panel.read(cx).light.key) == current.as_ref())
            .unwrap_or(0);
        self.choose(self.current, cx);
    }

    /// Opis, np. temperatura albo wyciszenie, zmienia się przy otwartej stronie.
    /// Urządzenia bez opisu nie są ponownie wyliczane.
    fn watch_notes(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |page, cx| {
            loop {
                cx.background_executor().timer(NOTES).await;
                let updated = page.update(cx, |page, cx| {
                    if let Some(editor) = page
                        .panels
                        .get(page.current)
                        .and_then(|p| p.read(cx).digital.as_ref())
                    {
                        editor.poll(cx);
                    }
                    let has_note = |panel: &Entity<Panel>| !panel.read(cx).device.note.is_empty();
                    if !page.panels.iter().any(has_note) {
                        return;
                    }
                    page.update_notes(cx);
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn update_notes(&self, cx: &mut Context<Self>) {
        for device in (self.devices)(cx) {
            let key = light::key(&device);
            if let Some(panel) = self.panels.iter().find(|p| p.read(cx).light.key == key) {
                let old = &panel.read(cx).device;
                if old.note != device.note || old.name != device.name {
                    panel.update(cx, |p, cx| {
                        p.device.note = device.note;
                        p.device.name = device.name;
                        cx.notify();
                    });
                }
            }
        }
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.current = index;
        // Zakładki marki pokazują to samo urządzenie co strona.
        self.select(cx);
        for (n, panel) in self.panels.iter().enumerate() {
            panel.update(cx, |panel, _| {
                if panel.shown && n != index {
                    panel.light.poll_save(true);
                    panel.light.suspend();
                }
                panel.shown = n == index;
            });
        }
        cx.notify();
    }

    fn select(&self, cx: &mut Context<Self>) {
        let Some(panel) = self.panels.get(self.current) else {
            return;
        };
        let instance = panel.read(cx).device.instance.clone();
        if !cx
            .try_global::<ActivePanel>()
            .is_some_and(|active| active.panel.entity_id() == panel.entity_id())
        {
            cx.set_global(ActivePanel {
                provider: self.integration.id,
                panel: panel.downgrade(),
            });
        }
        if selected_device(cx) != Some(&instance) {
            cx.set_global(crate::devices::Selection(Some(instance)));
        }
    }

    /// W oknie marki lista urządzeń stoi z boku, tak jak menu w hubie.
    fn list(&self, upright: bool, cx: &mut Context<Self>) -> gpui::Div {
        let items: Vec<_> = self
            .panels
            .iter()
            .enumerate()
            .map(|(n, panel)| {
                let device = &panel.read(cx).device;
                (n, device.name.clone(), device.kind.icon())
            })
            .collect();
        let items = items.into_iter().map(|(n, name, symbol)| {
            navigation_item(
                ("device", n),
                name,
                symbol,
                n == self.current,
                cx,
                move |page, cx| page.choose(n, cx),
            )
        });
        let list = if upright {
            column().flex_none().w(gpui::px(SIDEBAR_WIDTH)).p_3()
        } else {
            row().flex_wrap().px_4().py_2()
        };
        list.gap_1().bg(gpui::rgb(SIDEBAR)).children(items)
    }

    /// Brak urządzenia nie zamyka edytorów marki, np. miksera.
    fn without_device(&self, cx: &mut Context<Self>) -> gpui::Div {
        let title = self.kind.map_or(self.integration.name, DeviceKind::label);
        let refresh = button_with(
            "refresh-devices",
            Icon::Refresh,
            t!("hub.rgb.refresh"),
            true,
            cx,
            |page, cx| crate::sync::restart(page.integration, cx),
        );
        let page = panel_page()
            .child(heading(title, (self.integration.description)()).child(refresh))
            .child(panel_box().child(hint(t!("device.missing", self.integration.vendor))));
        let tabs: Vec<_> = self
            .editors
            .iter()
            .enumerate()
            .filter(|(_, editor)| editor.suits(self.kind))
            .map(|(n, editor)| (n, editor.title, editor.icon, ""))
            .collect();
        let chosen = tabs
            .iter()
            .find(|tab| tab.0 == self.editor)
            .or(tabs.first())
            .map_or(usize::MAX, |tab| tab.0);
        let bar =
            (tabs.len() > 1).then(|| tab_bar(&tabs, chosen, cx, |page, n, _| page.editor = n));
        page.children(bar)
            .children(self.editors.get(chosen).map(|e| e.view.0.clone()))
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(panel) = self.panels.get(self.current).cloned() else {
            return device_page(self.integration.id, self.without_device(cx));
        };
        // Powrót z innej strony okna zostawia tamten wybór.
        self.select(cx);
        // Osobne przewijanie dla każdego urządzenia.
        let id = format!("{}-{}", self.integration.id, panel.read(cx).light.key);
        let content = panel_page().w_full().max_w(gpui::px(1560.)).child(panel);
        let page = device_page(id, gpui::div().flex().justify_center().child(content));
        if cx.has_global::<HubMode>() {
            // The hub's device route already owns its horizontal selector.
            // Keep the internal one for brand pages and unreported instances.
            if self.panels.len() < 2
                || self.kind.is_some_and(|kind| {
                    let scan = cx.global::<crate::Inventory>();
                    self.panels.iter().all(|panel| {
                        scan.devices(kind).any(|r| {
                            r.entry.id == self.integration.id
                                && r.device.instance.as_deref()
                                    == Some(panel.read(cx).device.instance.as_str())
                        })
                    })
                })
            {
                return page;
            }
            let list = self.list(false, cx);
            return column()
                .size_full()
                .child(list)
                .child(gpui::div().flex_1().min_h_0().child(page));
        }
        let list = self.list(true, cx);
        gpui::div()
            .flex()
            .size_full()
            .child(list)
            .child(gpui::div().flex_1().min_w_0().child(page))
    }
}

/// Share the visible renderer with the binding editor. The shortcut editor may
/// outlive a page, so it must neither own the panel nor use a different device.
struct ActivePanel {
    provider: &'static str,
    panel: gpui::WeakEntity<Panel>,
}
impl gpui::Global for ActivePanel {}

pub(crate) fn binding_scene(
    device: &ngine_core::bindings::Device,
    width: f32,
    cx: &App,
) -> Option<(crate::stage::Scene, Option<crate::stage::Keyboard>)> {
    let active = cx.try_global::<ActivePanel>()?;
    let entity = active.panel.upgrade()?;
    let panel = entity.read(cx);
    let kind = if device.mouse {
        DeviceKind::Mouse
    } else {
        DeviceKind::Keyboard
    };
    let preview = cx.has_global::<crate::host::Preview>() && device.instance.is_empty();
    if !panel.shown
        || active.provider != device.provider
        || !preview && device.instance.is_empty()
        || !panel
            .device
            .matches(Some(kind), (!preview).then_some(device.instance.as_str()))
    {
        return None;
    }
    Some((
        panel.scene(width),
        (!device.mouse).then(|| panel.keyboard()),
    ))
}

struct Draft {
    stored: Rc<Settings>,
    edited: Rc<Settings>,
    outcome: Option<Outcome>,
    /// Po powrocie do wcześniejszych ustawień: ilu wartości nie dało się użyć.
    restored: Option<usize>,
    /// Wczytana oferta powrotu. Bez odczytu z urządzenia `stored` to wtedy
    /// tylko domysł, co mogło do niego dotrzeć.
    guessed: bool,
}

impl Draft {
    fn accepts_restore(&self, name: &str, rescue: &Rescue) -> bool {
        !self.guessed && self.edited == self.stored && rescue.save.fits(name, &self.stored)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Saved,
    Sent,
    Matched,
}

impl Outcome {
    fn after_save(stored: &Settings, proposal: Option<&Proposal>) -> Self {
        let reported = stored.origin == Origin::Device
            && !stored.unsaved
            && proposal.map_or_else(
                || stored.not_reported.is_empty(),
                |proposal| {
                    proposal
                        .edited
                        .changed_from(&proposal.before)
                        .into_iter()
                        .all(|key| {
                            recovery::reported(stored, key)
                                && stored.stored_value(key) == proposal.edited.value(key)
                        })
                },
            );
        if reported { Self::Saved } else { Self::Sent }
    }
}

/// Co strona zleca urządzeniu. Wynik trafia do dziennika.
#[derive(Debug, PartialEq)]
enum Task {
    Read,
    /// Zmienione ustawienia.
    Save(String),
    Reset,
    /// Powrót do ustawień sprzed nieudanego zapisu.
    Restore,
    Profile(u8),
}

impl Task {
    fn status(&self, refresh: bool) -> &'static str {
        match self {
            Self::Read if refresh => t!("device.refreshing"),
            Self::Read => t!("device.reading"),
            Self::Save(_) => t!("device.sending"),
            Self::Restore | Self::Reset => t!("device.restoring"),
            Self::Profile(_) => t!("device.switching_profile"),
        }
    }

    /// `046D:C08B#1 save ok in 30 ms: DpiStage(1) Number(800) -> Number(1600)`.
    /// Adres to jeszcze klucz egzemplarza, a numer podstawia dopiero raport.
    fn note(&self, address: &str, error: Option<Error>, took: Duration) {
        let took = took.as_millis();
        let (name, details) = match self {
            Self::Read => ("read".into(), ""),
            Self::Save(changes) => ("save".into(), changes.as_str()),
            Self::Reset => ("factory reset".into(), ""),
            Self::Restore => ("restore".into(), ""),
            Self::Profile(number) => (format!("profile {number}"), ""),
        };
        let details = match details {
            "" => String::new(),
            details => format!(": {details}"),
        };
        match error {
            None => trace::note(
                "device",
                format_args!("{address} {name} ok in {took} ms{details}"),
            ),
            Some(error) => trace::error(
                "device",
                format_args!("{address} {name} failed in {took} ms with {error:?}{details}"),
            ),
        }
    }
}

/// Zmiany układu całej klawiatury nie zmieściłyby się w jednym zdarzeniu.
const LISTED_CHANGES: usize = 12;

fn changes(before: &Settings, after: &Settings) -> String {
    let changed = after.changed_from(before);
    let mut parts: Vec<_> = changed
        .iter()
        .take(LISTED_CHANGES)
        .map(|&setting| {
            let (old, new) = (before.noted(setting), after.noted(setting));
            format!("{setting:?} {old} -> {new}")
        })
        .collect();
    if changed.len() > LISTED_CHANGES {
        parts.push(format!("{} more", changed.len() - LISTED_CHANGES));
    }
    parts.join(", ")
}

/// Zakładka strony. Edytory marki mają numer z listy integracji.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Topic(Topic),
    Editor(usize),
}

type TabEntry = (Tab, &'static str, Icon, &'static str);

/// To, co przetrwa odświeżenie listy urządzeń.
#[derive(Clone)]
struct Place {
    key: String,
    tab: Option<Tab>,
    picked: Option<Target>,
    rescue: Option<Rescue>,
}

/// Po odłączeniu urządzenia zostaje tylko to, czego nie da się odczytać ponownie.
fn absent(places: Vec<Place>, present: &[String]) -> Vec<Place> {
    let lost = |place: &Place| place.rescue.is_some() && !present.contains(&place.key);
    places.into_iter().filter(lost).collect()
}

struct Panel {
    device: Device,
    /// Osobny opis RGB nie uruchamia odpytywania telemetrii marki.
    rgb_note: Option<String>,
    /// Rysunek tego modelu, jeśli marka go podała.
    artwork: Option<&'static Artwork>,
    cache: Rc<cache::Entry>,
    digital: Option<digital::Monitor>,
    /// Marka, którą można przeładować ze strony urządzenia.
    integration: Option<&'static Integration>,
    /// Tylko do wyświetlenia podczas odczytu. Nie służy do zapisu.
    preview: Option<Rc<Settings>>,
    /// Kopia robocza istnieje tylko po udanym odczycie.
    draft: Option<Draft>,
    /// Niezależna od odczytu propozycja czekająca na decyzję użytkownika.
    review: Option<Review>,
    request_id: u64,
    /// Ustawienia sprzed poprzednich zapisów, od najnowszych.
    earlier: Vec<Earlier>,
    failure: Option<Error>,
    warning: Option<Rc<HistoryWarning>>,
    /// Zapis, po którym urządzenie mogło zostać zmienione tylko częściowo.
    rescue: Option<Rescue>,
    /// Od początku rozmowy urządzenie mogło zostać wymienione.
    rescanned: bool,
    operation: Option<&'static str>,
    tab: Option<Tab>,
    editors: Rc<[Editor]>,
    range: Range,
    /// Miejsce wskazane na rysunku.
    picked: Option<Target>,
    fn_layer: bool,
    keyboard_layer: u8,
    matrix_position: Option<(u8, u8)>,
    switches: switches::Selection,
    read_instance: Option<String>,
    macro_number: Option<u8>,
    travel: Option<(u16, Instant, Option<u8>)>,
    calibration: calibration::State,
    pad: pad::Pad,
    wear: wear::Wear,
    /// Punkt wykresu trzymany myszą.
    grabbed: Option<Setting>,
    light: Light,
    aliases: aliases::Aliases,
    /// Tylko widoczne urządzenie liczy klatki podglądu.
    shown: bool,
    rgb_visible: crate::stage::Visibility,
    visibility_observer: Option<gpui::Subscription>,
    rgb_scheduled: bool,
    rgb_gallery: bool,
    last_motion: Instant,
    width: f32,
    confirming_reset: bool,
    show_preview: bool,
    /// Znane tylko na stronie płyty i karty graficznej, po sprawdzeniu w tle.
    fan_control: Option<FanControl>,
    controls: Controls<Self>,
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

impl Panel {
    fn new(
        device: Device,
        artwork: Option<&'static Artwork>,
        editors: Rc<[Editor]>,
        range: Range,
        place: Option<Place>,
        cache: Rc<cache::Entry>,
        cx: &mut Context<Self>,
    ) -> Self {
        let fans = matches!(device.kind, DeviceKind::Motherboard | DeviceKind::Gpu);
        let last =
            cache.section.get().filter(|(r, _)| *r == range).and_then(
                |(_, section)| match section {
                    cache::Section::Topic(topic) => Some(Tab::Topic(topic)),
                    cache::Section::Editor(id) => {
                        editors.iter().position(|e| e.id == id).map(Tab::Editor)
                    }
                },
            );
        let mut panel = Self {
            light: Light::new(&device),
            aliases: aliases::Aliases::default(),
            digital: None,
            integration: None,
            rgb_note: None,
            artwork,
            device,
            draft: None,
            review: cache.proposal().map(Review::waiting),
            request_id: 0,
            earlier: Vec::new(),
            failure: None,
            warning: None,
            rescue: place.as_ref().and_then(|place| place.rescue.clone()),
            rescanned: false,
            operation: None,
            tab: place.as_ref().and_then(|place| place.tab).or(last),
            editors,
            range,
            picked: place.and_then(|place| place.picked),
            fn_layer: false,
            keyboard_layer: 0,
            matrix_position: None,
            switches: switches::Selection::default(),
            read_instance: None,
            macro_number: None,
            travel: None,
            calibration: calibration::State::default(),
            pad: pad::Pad::default(),
            wear: wear::Wear::default(),
            grabbed: None,
            shown: true,
            rgb_visible: Default::default(),
            visibility_observer: None,
            rgb_scheduled: false,
            rgb_gallery: false,
            last_motion: Instant::now(),
            width: cache.width(range),
            preview: cache.preview(),
            cache,
            confirming_reset: false,
            show_preview: false,
            fan_control: if fans {
                cx.global::<cache::Session>().fan_control
            } else {
                None
            },
            controls: Controls::new(cx),
        };
        panel.read(cx);
        panel.watch_light(cx);
        if fans {
            panel.watch_fan_control(cx);
        }
        panel
    }

    fn place(&self) -> Place {
        Place {
            key: self.light.key.clone(),
            tab: self.tab,
            picked: self.picked,
            // Bez identyfikatora egzemplarza nie wiadomo, czy wróciło to samo urządzenie.
            rescue: self
                .rescue
                .clone()
                .filter(|_| !self.device.instance.trim().is_empty())
                .map(Rescue::returned),
        }
    }

    /// Okno wyznacza tempo podglądu. Pomiędzy dwiema klatkami sterownika
    /// zwykle mieści się kilka klatek monitora.
    fn schedule_rgb(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.rgb_scheduled {
            return;
        }
        self.rgb_scheduled = true;
        crate::motion::preview(window, cx, |panel, window, cx| {
            panel.rgb_scheduled = false;
            if !panel.shown || !panel.rgb_visible.visible() {
                panel.light.suspend();
                return;
            }
            if panel.sample_rgb() {
                // Kolejną próbkę zamówi dopiero faktyczne rysowanie panelu.
                cx.notify();
            } else if panel.last_motion.elapsed() < STILL {
                panel.schedule_rgb(window, cx);
            }
        });
    }

    fn sample_rgb(&mut self) -> bool {
        if !self.light.step(self.rgb_gallery) {
            return false;
        }
        self.rgb_visible.reset();
        self.last_motion = Instant::now();
        true
    }

    /// Zmiany profilu i powrót z nieruchomego podglądu nie wymagają
    /// odpytywania plików i listy urządzeń w każdej klatce.
    fn watch_light(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |panel, cx| {
            let mut pause = SAVE_POLL;
            let mut check = Instant::now();
            loop {
                cx.background_executor().timer(pause).await;
                let Ok(saving) = panel.update(cx, |panel, cx| {
                    // Nawigacja może ukryć panel tuż po edycji. Zapis działa
                    // dalej, lecz ukryte urządzenie nie liczy klatek.
                    let mut changed = panel.light.poll_save(!panel.shown);
                    if !panel.light.pending() && std::mem::take(&mut panel.light.just_saved) {
                        crate::sync::keep_engines(cx);
                    }
                    if panel.shown && check.elapsed() >= STILL {
                        check = Instant::now();
                        panel.light.joins_desk =
                            crate::devices::joins_desk(&panel.device.instance, cx);
                        changed |= panel.light.refresh_settings();
                        if !panel.rgb_scheduled && panel.rgb_visible.visible() {
                            changed |= panel.sample_rgb();
                        }
                    }
                    if changed && panel.shown {
                        cx.notify();
                    }
                    panel.light.pending() && !panel.light.save_failed
                }) else {
                    return;
                };
                pause = if saving { SAVE_POLL } else { STILL };
            }
        })
        .detach();
    }

    /// Program można zainstalować albo włączyć przy otwartej stronie.
    fn watch_fan_control(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |panel, cx| {
            loop {
                let Ok(shown) = panel.read_with(cx, |panel, _| panel.shown) else {
                    return;
                };
                if shown {
                    let found = cx.background_spawn(async { fans::detect() }).await;
                    let _ = panel.update(cx, |panel, cx| {
                        if panel.fan_control.replace(found) != Some(found) {
                            cx.global_mut::<cache::Session>().fan_control = Some(found);
                            cx.notify();
                        }
                    });
                }
                cx.background_executor().timer(NOTES).await;
            }
        })
        .detach();
    }

    fn busy(&self) -> bool {
        self.operation.is_some() || self.calibration.is_running() || self.pad.is_tuning()
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.talk(Task::Read, None, cx, |connection| connection.read());
    }

    fn preview_travel(&mut self, key: u16, cx: &mut Context<Self>) {
        if self.travel.take().is_some() {
            return;
        }
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        let started = Instant::now();
        self.travel = Some((key, started, None));
        cx.spawn(async move |panel, cx| {
            let mut reader = cx
                .background_spawn(async move { connection.preview_travel(key) })
                .await;
            loop {
                let keep = panel
                    .read_with(cx, |p, _| {
                        p.shown
                            && !p.busy()
                            && p.current_tab() == Some(Tab::Topic(Topic::Response))
                            && p.travel.is_some_and(|(k, at, _)| k == key && at == started)
                    })
                    .unwrap_or(false);
                if !keep || started.elapsed() >= Duration::from_secs(10) {
                    break;
                }
                let Ok(mut stream) = reader else { break };
                let (returned, sample) = cx
                    .background_spawn(async move {
                        let next = stream.percent();
                        (stream, next)
                    })
                    .await;
                reader = Ok(returned);
                let Ok(value) = sample else { break };
                if panel
                    .update(cx, |p, cx| {
                        if let Some((_, at, shown)) = &mut p.travel
                            && *at == started
                            && value != *shown
                        {
                            *shown = value;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(TRAVEL).await;
            }
            let _ = panel.update(cx, |p, cx| {
                if p.travel.is_some_and(|(_, at, _)| at == started) {
                    p.travel = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self
            .draft
            .as_ref()
            .filter(|_| !self.busy() && self.review.is_none())
        else {
            return;
        };
        let (before, after) = ((*draft.stored).clone(), (*draft.edited).clone());
        if let Some(review) = ngine_core::device::switches::Review::changed(&before, &after)
            && !self.can_save_switches(&review)
        {
            self.failure = Some(Error::ChangedMeanwhile);
            cx.notify();
            return;
        }
        let task = Task::Save(changes(&before, &after));
        // Bez odczytu nie wiadomo, co zmieniła poprzednia nieudana próba, a po
        // wczytaniu oferty liczy się stan sprzed niej.
        let together = draft.guessed || before.origin != Origin::Device;
        let name = &self.device.name;
        let older = self.rescue.as_ref();
        let older = older.filter(|older| together && older.save.fits(name, &before));
        let attempt = Rescue::new(name, &before, &after, older);
        let history = self.history();
        self.talk(task, attempt.clone(), cx, move |connection| {
            let (history, attempt) = (history.as_ref(), attempt.as_ref());
            let attempt = attempt.map(|rescue| &*rescue.save);
            restore::save(connection, history, &before, &after, attempt)
        });
    }

    fn decide_history(
        &mut self,
        shown: &Rc<HistoryWarning>,
        proceed: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy() || self.failure != Some(Error::HistoryUnavailable) {
            return;
        }
        let approved = HistoryWarning::decide(
            &mut self.warning,
            shown,
            &self.device,
            self.draft.as_ref(),
            proceed,
        );
        if self.warning.is_none() {
            self.failure = None;
            cx.notify();
        }
        if let Some(approved) = approved {
            let history = self.history();
            self.talk(
                approved.task(),
                approved.attempt.clone(),
                cx,
                move |connection| approved.run(connection, history.as_ref()),
            );
        }
    }

    fn doubt_rescue(&mut self) {
        self.warning = None;
        self.rescue = self.rescue.take().map(Rescue::returned);
        self.rescanned = true;
    }

    fn history(&self) -> Option<History> {
        History::open(self.light.element, &self.device.instance)
    }

    fn restore_previous(&mut self, cx: &mut Context<Self>) {
        let Some(rescue) = self.rescue.clone().filter(|rescue| {
            rescue.sure
                && !self.busy()
                && self
                    .draft
                    .as_ref()
                    .is_none_or(|draft| draft.accepts_restore(&self.device.name, rescue))
        }) else {
            return;
        };
        let (name, history) = (self.device.name.clone(), self.history());
        self.talk(Task::Restore, None, cx, move |connection| {
            restore::bring_back(&rescue.save, &name, connection, history.as_ref())
        });
    }

    /// Gdy nie wiadomo, czy to ten sam egzemplarz, użytkownik najpierw widzi
    /// zmiany, a potem sam je zapisuje.
    fn load_rescue(&mut self, _: &mut Context<Self>) {
        let (Some(draft), Some(rescue), Some(connection)) =
            (&mut self.draft, &self.rescue, &self.device.connection)
        else {
            return;
        };
        if self.operation.is_some() || self.review.is_some() {
            return;
        }
        if !draft.accepts_restore(&self.device.name, rescue) {
            return;
        }
        let connection = connection.as_ref();
        let from = rescue.save.possible(&draft.stored, connection);
        let wanted = rescue.save.restore(&from, connection);
        *draft = Draft {
            stored: Rc::new(from),
            restored: Some(rescue.save.missing_in(&wanted)),
            edited: Rc::new(wanted),
            outcome: None,
            guessed: true,
        };
        self.remember_draft();
    }

    /// Wczytane wartości czekają na zapis jak każda inna zmiana, więc widać
    /// je, zanim trafią do urządzenia.
    fn load_earlier(&mut self, index: usize) {
        if self.busy() || self.is_changed() {
            return;
        }
        if let (Some(draft), Some(earlier)) = (&mut self.draft, self.earlier.get(index)) {
            draft.edited = Rc::new(earlier.wanted.clone());
            draft.outcome = None;
            draft.restored = Some(earlier.skipped);
            draft.guessed = false;
            self.remember_draft();
        }
    }

    /// Transmisja HID może trwać długo, więc nigdy nie blokuje okna.
    /// `attempt` pozwala cofnąć ten zapis, gdyby się nie dokończył.
    fn talk(
        &mut self,
        task: Task,
        attempt: Option<Rescue>,
        cx: &mut Context<Self>,
        request: impl FnOnce(&dyn Connection) -> Result<Settings, Error> + Send + 'static,
    ) {
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        if task != Task::Read && (self.review.is_some() || !self.cache.current(self.request_id)) {
            return;
        }
        let proposal = self.cache.proposal();
        self.operation = Some(task.status(self.stored().is_some()));
        self.rescanned = false;
        self.failure = None;
        self.warning = None;
        let warning =
            HistoryWarning::capture(&task, &self.device, self.draft.as_ref(), attempt.clone());
        self.confirming_reset = false;
        self.controls.menu = None;
        self.controls.dragging = None;
        let cache = self.cache.clone();
        let request_id = cache.begin();
        self.request_id = request_id;
        let saving = matches!(task, Task::Save(_) | Task::Reset | Task::Restore);
        let submitted = matches!(task, Task::Save(_));
        // Odłączenie w trakcie zapisu zamyka panel, więc oferta czeka już teraz.
        let older = match task {
            Task::Save(_) | Task::Reset => std::mem::replace(&mut self.rescue, attempt),
            _ => None,
        };
        let restored = self.rescue.clone().filter(|_| task == Task::Restore);
        let mut talk = Talk {
            task,
            name: self.device.name.clone(),
            history: self.history(),
            rescue: self.rescue.clone(),
            older,
        };
        let address = crate::report::address(&self.device.instance, self.device.kind).to_owned();
        let instance = self.device.instance.clone();
        let requested_instance = instance.clone();
        cx.spawn(async move |panel, cx| {
            let (result, rescue, earlier) = cx
                .background_spawn(async move {
                    // Klatki świateł i nagrywanie czekają, aż skończy się
                    // rozmowa o ustawieniach.
                    let request = |device: &dyn Connection| {
                        let _alone = ngine_core::device::exclusive(&instance)?;
                        request(device)
                    };
                    let start = Instant::now();
                    let result = talk.run(connection.as_ref(), request);
                    let error = result.as_ref().err().copied();
                    talk.task.note(&address, error, start.elapsed());
                    let earlier = match (&result, talk.history) {
                        (Ok(now), Some(history)) => {
                            restore::earlier(&history.points(), now, connection.as_ref())
                        }
                        _ => Vec::new(),
                    };
                    (result, talk.rescue, earlier)
                })
                .await;
            let result = result.map(Rc::new);
            cache.finish(request_id, result.as_ref().ok().cloned());
            if cache.current(request_id) && saving && result.is_ok() {
                cache.remember(None);
            }
            let _ = panel.update(cx, |panel, cx| {
                panel.operation = None;
                panel.preview = None;
                if !cache.current(request_id) {
                    // This panel was superseded or its target disappeared.
                    // Do not publish a stale read or allow a stale write.
                    panel.draft = None;
                    panel.review = cache.proposal().map(Review::waiting);
                    panel.failure = Some(Error::ChangedMeanwhile);
                    panel.doubt_rescue();
                    cx.notify();
                    return;
                }
                panel.earlier = earlier;
                panel.rescue = rescue;
                if panel.rescanned {
                    panel.doubt_rescue();
                }
                match result {
                    Ok(stored) => {
                        let mut outcome = saving.then(|| {
                            Outcome::after_save(&stored, proposal.as_ref().filter(|_| submitted))
                        });
                        panel.review = None;
                        if !saving
                            && let Some(proposal) = proposal
                            && let Some(connection) = &panel.device.connection
                        {
                            panel.review = proposal.compare(&stored, connection.as_ref());
                            if panel.review.is_none() {
                                cache.remember(None);
                                outcome = Some(Outcome::Matched);
                            }
                        }
                        if panel.draft.as_ref().is_none_or(|old| {
                            !stored.same_profile(&old.stored)
                                || old.stored.identity != stored.identity
                                || panel
                                    .switches
                                    .ids
                                    .iter()
                                    .any(|id| stored.switch(*id).next().is_none())
                        }) {
                            panel.switches = switches::Selection::default();
                        }
                        // Nowy efekt mógł właśnie odblokować kolory na żywo.
                        let connection = panel.device.connection.as_ref();
                        if saving
                            && connection.is_some_and(|connection| connection.paints_live())
                            && panel.draft.as_ref().is_some_and(|old| {
                                [Setting::Effect, Setting::Brightness]
                                    .iter()
                                    .any(|own| old.stored.value(*own) != stored.value(*own))
                            })
                        {
                            crate::Inventory::refresh(cx);
                        }
                        panel.read_instance = Some(requested_instance);
                        panel.draft = Some(Draft {
                            edited: stored.clone(),
                            outcome,
                            restored: restored.map(|rescue| rescue.save.missing_in(&stored)),
                            guessed: false,
                            stored,
                        });
                    }
                    Err(error) => {
                        // Odmowa przed zapisem nie unieważnia odczytu. Po naprawie
                        // katalogu historii lub zatrzymaniu animacji można ponowić próbę.
                        if !matches!(
                            error,
                            Error::HistoryUnavailable | Error::LightingUnavailable
                        ) {
                            panel.review = proposal.map(Review::waiting);
                            panel.draft = None;
                        }
                        if error == Error::HistoryUnavailable && !panel.rescanned {
                            panel.warning = warning.filter(|pending| {
                                pending.applies(&panel.device, panel.draft.as_ref())
                            });
                        }
                        panel.failure = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change(&mut self, setting: Setting, value: Value) {
        if self.busy() || self.review.is_some() {
            return;
        }
        if let (Some(draft), Some(connection)) = (&self.draft, &self.device.connection)
            && (draft.edited.value(setting) != Some(value)
                || matches!(setting, Setting::Magnetic(..)) && self.switches.ids.len() > 1)
            && let Some(edited) = ngine_core::device::switches::edit(
                connection.as_ref(),
                &draft.stored,
                &draft.edited,
                &self.switches.ids,
                setting,
                value,
            )
        {
            self.replace_edit(edited);
        }
    }

    fn replace_edit(&mut self, edited: Settings) {
        if let Some(draft) = &mut self.draft {
            if self.warning.take().is_some() {
                self.failure = None;
            }
            self.confirming_reset = false;
            draft.edited = Rc::new(edited);
            draft.outcome = None;
            self.remember_draft();
        }
    }

    /// Pierwsze kliknięcie tylko pyta. Punkt przywracania obejmuje to, co widać
    /// na stronie, a urządzenie może skasować więcej.
    fn restore_factory(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self
            .draft
            .as_ref()
            .filter(|_| !self.busy() && !self.is_changed())
        else {
            return;
        };
        if self.confirming_reset {
            let before = (*draft.stored).clone();
            // Bez odczytu nie wiadomo, co z ustawień zostało po przerwanym powrocie
            // do fabrycznych, więc nie ma czego porównać z punktem.
            let attempt = Rescue::new(&self.device.name, &before, &before, None)
                .filter(|_| before.origin == Origin::Device);
            let history = self.history();
            self.talk(Task::Reset, attempt.clone(), cx, move |connection| {
                let attempt = attempt.as_ref().map(|rescue| &*rescue.save);
                restore::reset(connection, history.as_ref(), &before, attempt)
            });
        } else {
            if self.warning.take().is_some() {
                self.failure = None;
            }
            self.confirming_reset = true;
        }
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.review.is_some() {
            return;
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        if draft.guessed && draft.stored.origin != Origin::Device {
            self.cache.remember(None);
            return self.read(cx);
        }
        draft.edited = draft.stored.clone();
        self.failure = None;
        self.warning = None;
        draft.restored = None;
        draft.guessed = false;
        self.remember_draft();
    }

    fn stored(&self) -> Option<&Settings> {
        self.draft
            .as_ref()
            .map(|d| d.stored.as_ref())
            .or(self.preview.as_deref())
    }

    fn edited(&self) -> Option<&Settings> {
        self.draft
            .as_ref()
            .map(|d| d.edited.as_ref())
            .or(self.preview.as_deref())
    }

    /// Mysz i klawiatura za jednym odbiornikiem mają ten sam egzemplarz USB.
    fn id(&self, part: impl std::fmt::Display) -> String {
        format!("{}-{part}", self.light.key)
    }

    fn topics(&self) -> Vec<Topic> {
        let mut topics = Vec::new();
        if self.light.has_editor() || self.digital.is_some() {
            topics.push(Topic::Lighting);
        }
        if self.has_pad() {
            topics.extend([Topic::Sticks, Topic::Calibration]);
        }
        for (setting, _) in self
            .edited()
            .into_iter()
            .flat_map(Settings::visible_controls)
        {
            let topic = match setting.topic() {
                Topic::FnKeys => Topic::Keys,
                other => other,
            };
            let topic = self.range.tab_topic(self.device.kind, topic);
            if !topics.contains(&topic) {
                topics.push(topic);
            }
        }
        topics.sort();
        topics
    }

    fn own_editors(&self) -> impl Iterator<Item = (usize, &Editor)> {
        let whole = !matches!(self.range, Range::Only(_));
        let editors = self.editors.iter().enumerate();
        editors.filter(move |(_, editor)| whole && editor.suits(Some(self.device.kind)))
    }

    /// Edytory, które stoją na zakładce tego tematu.
    fn joined(&self, topic: Topic) -> Vec<AnyView> {
        self.own_editors()
            .filter(|(_, editor)| {
                editor
                    .joins
                    .map(|t| self.range.tab_topic(self.device.kind, t))
                    == Some(topic)
            })
            .map(|(_, editor)| editor.view.0.clone())
            .collect()
    }

    fn tabs(&self) -> Vec<TabEntry> {
        let mut topics = self.topics();
        topics.retain(|topic| self.range.shows(*topic));
        let editors = self
            .own_editors()
            .filter(|(_, editor)| {
                editor
                    .joins
                    .is_none_or(|t| !topics.contains(&self.range.tab_topic(self.device.kind, t)))
            })
            .map(|(n, editor)| (Tab::Editor(n), editor.title, editor.icon, ""));
        topics
            .iter()
            .map(|topic| {
                let title = match (self.device.kind, topic) {
                    (DeviceKind::Mouse, Topic::Sensitivity) => t!("device.topic.mouse_settings"),
                    (DeviceKind::Gamepad, Topic::Buttons) => t!("pad.topic.buttons"),
                    _ => topic.title(),
                };
                (Tab::Topic(*topic), title, view::icon(*topic), "")
            })
            .chain(editors)
            .collect()
    }

    fn current_tab(&self) -> Option<Tab> {
        self.selected_tab(&self.tabs())
    }

    fn selected_tab(&self, tabs: &[TabEntry]) -> Option<Tab> {
        let chosen = tabs.iter().find(|item| Some(item.0) == self.tab);
        chosen.or(tabs.first()).map(|item| item.0)
    }

    fn open_tab(&mut self, tab: Tab, _: &mut Context<Self>) {
        self.light.poll_save(true);
        self.travel = None;
        self.show_preview = false;
        self.tab = Some(tab);
        let section = match tab {
            Tab::Topic(topic) => Some(cache::Section::Topic(topic)),
            Tab::Editor(i) => self
                .editors
                .get(i)
                .map(|editor| cache::Section::Editor(editor.id)),
        };
        self.cache.section.set(section.map(|s| (self.range, s)));
        self.menu = None;
    }

    fn reload_button(&self, cx: &mut Context<Self>) -> AnyElement {
        button(
            "reload-device",
            t!("device.reload"),
            !self.busy(),
            cx,
            Self::read,
        )
    }

    fn is_changed(&self) -> bool {
        self.review.is_some()
            || self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.edited != draft.stored)
    }

    fn origin(&self) -> Option<Origin> {
        self.stored().map(|stored| stored.origin)
    }

    fn finish_light_edit(&mut self, cx: &mut Context<Self>) {
        self.light.end_stroke();
        if self.light.poll_save(true) {
            cx.notify();
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.light.save();
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.find_canvas();
        self.visibility_observer.get_or_insert_with(|| {
            cx.observe_window_visibility(window, |panel, visibility, _, cx| {
                if !visibility.is_visible() {
                    // Po minimalizacji nie przyjdzie już następna klatka okna.
                    panel.rgb_visible.reset();
                    panel.light.suspend();
                } else if panel.shown {
                    cx.notify();
                }
            })
        });
        self.rgb_visible.reset();
        self.schedule_rgb(window, cx);
        if self.dragging.is_none() {
            self.grabbed = None;
        }
        let page = self.page(cx);
        page.track_focus(&self.focus)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|panel, _, window, cx| {
                    if panel.current_tab() == Some(Tab::Topic(Topic::Lighting))
                        && panel.field.is_none()
                        && !panel.aliases.editing()
                    {
                        window.focus(&panel.focus, cx);
                    }
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|panel, _, _, cx| panel.finish_light_edit(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|panel, _, _, cx| panel.finish_light_edit(cx)),
            )
            .on_key_down(cx.listener(|panel, event: &gpui::KeyDownEvent, _, cx| {
                if panel.alias_key(event, cx) || panel.field_key(event, cx) {
                    cx.stop_propagation();
                } else if event.keystroke.modifiers.control
                    && event.keystroke.key == "z"
                    && panel.field.is_none()
                    && panel.current_tab() == Some(Tab::Topic(Topic::Lighting))
                    && !panel.aliases.editing()
                    && panel.light.look.is_ours()
                {
                    panel.light.undo();
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
    }
}

#[cfg(test)]
mod tests;
