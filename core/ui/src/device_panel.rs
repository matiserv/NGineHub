//! Jedna strona urządzenia dla wszystkich marek. Integracja podaje listę
//! urządzeń, a rysunek, zakładki, efekty, zapis i komunikaty należą do strony.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, AnyView, App, Context, Entity, IntoElement, Render, Window, prelude::*};
use ngine_core::{
    device::{Connection, Error, Origin, Setting, Settings, Topic, Value},
    fans::{self, FanControl},
    lights::Shape,
    t,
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
mod digital;
mod graphs;
mod light;
mod view;

pub(crate) use cache::cached_profiles;
use light::Light;
use view::Target;

/// Tak szybko odświeża się ruch na rysunku, a tak wolno nieruchomy obraz.
const FRAME: Duration = Duration::from_millis(40);
const STILL: Duration = Duration::from_millis(200);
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
    pub view: AnyView,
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

    // Keep the protocol topics distinct. Only the mouse panel groups them.
    fn tab_topic(self, kind: DeviceKind, topic: Topic) -> Topic {
        if kind == DeviceKind::Mouse && topic == Topic::Response && !matches!(self, Self::Only(_)) {
            Topic::Sensitivity
        } else {
            topic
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
) -> AnyView {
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
) -> AnyView {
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
) -> AnyView {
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
            joins: Some(Topic::Buttons),
            view,
        });
    }
    cx.new(|cx| {
        cx.observe_global::<crate::host::Refresh>(Page::reload)
            .detach();
        if let Some(crate::RgbSupport::Controller(hardware)) = integration.rgb {
            cx.observe_global::<FamilyRefresh>(move |page: &mut Page, cx| {
                let changed = cx.global::<FamilyRefresh>();
                if changed.family != hardware.family {
                    return;
                }
                if changed.controllers {
                    page.reconcile(cx, true);
                } else {
                    page.update_notes(cx);
                }
            })
            .detach();
        }
        cx.observe_global::<crate::Inventory>(Page::scanned)
            .detach();
        let mut page = Page {
            integration,
            devices: Box::new(devices),
            kind,
            instance,
            detected: Vec::new(),
            panels: Vec::new(),
            current: 0,
            editors: editors.into(),
            editor: 0,
            range: Range::now(cx),
        };
        page.detected = page.reports(cx);
        page.reload(cx);
        page.watch_notes(cx);
        page
    })
    .into()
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
    detected: Vec<crate::DetectedDevice>,
    panels: Vec<Entity<Panel>>,
    current: usize,
    editors: Rc<[Editor]>,
    /// Zakładka edytora, gdy żadne urządzenie nie jest podłączone.
    editor: usize,
    range: Range,
}

impl Page {
    fn reports(&self, cx: &App) -> Vec<crate::DetectedDevice> {
        cx.global::<crate::Inventory>()
            .reports
            .iter()
            .filter(|r| r.entry.id == self.integration.id)
            .map(|r| &r.device)
            .filter(|d| self.kind.is_none_or(|kind| kind == d.kind))
            .filter(|d| self.instance.is_none() || self.instance == d.instance)
            .cloned()
            .collect()
    }

    fn scanned(&mut self, cx: &mut Context<Self>) {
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
            .collect();
        let current = places.get(self.current).map(|place| place.key.clone());
        self.panels = devices
            .into_iter()
            .filter(|device| device.matches(self.kind, self.instance.as_deref()))
            .map(|device| {
                let key = light::key(&device);
                let old = places.iter().position(|place| place.key == key);
                // Odczyt w tle (np. po podłączeniu drugiej myszy) nie może
                // wyrzucić niezapisanych zmian ani przerwać trwającego zapisu.
                if let Some(index) = old {
                    let entity = &self.panels[index];
                    let panel = entity.read(cx);
                    if ((passive
                        && panel.device.lights == device.lights
                        && panel.failure.is_none())
                        || panel.busy
                        || panel.aliases.editing()
                        || panel.is_changed()
                        || panel
                            .digital
                            .as_ref()
                            .is_some_and(|editor| editor.pending || editor.changed()))
                        && panel.device.connection.is_some() == device.connection.is_some()
                        && panel.device.name == device.name
                    {
                        entity.update(cx, |panel, cx| {
                            panel.digital = digital::Editor::updated(
                                panel.digital.take(),
                                self.integration,
                                &device,
                                cx,
                            );
                            panel.light.lights = device.lights.clone();
                            panel.light.set_outputs(crate::rgb_outputs::for_panel(
                                self.integration,
                                &device,
                                cx,
                            ));
                            panel.aliases.zones =
                                crate::hardware::zones(self.integration, &device, cx);
                            panel.update_zone_map();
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
                    panel.digital =
                        digital::Editor::updated(None, self.integration, &panel.device, cx);
                    panel.aliases = aliases::Aliases::open(self.integration, &panel.device, cx);
                    panel.light.set_outputs(crate::rgb_outputs::for_panel(
                        self.integration,
                        &panel.device,
                        cx,
                    ));
                    panel.update_zone_map();
                    // Render the correct shared/local state in the very first frame.
                    panel.light.joins_desk = crate::devices::joins_desk(&panel.device.instance, cx);
                    panel
                        .light
                        .step(panel.current_tab() == Some(Tab::Topic(Topic::Lighting)));
                    panel
                })
            })
            .collect();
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
            panel.update(cx, |panel, _| panel.shown = n == index);
        }
        cx.notify();
    }

    fn select(&self, cx: &mut Context<Self>) {
        let Some(panel) = self.panels.get(self.current) else {
            return;
        };
        let instance = panel.read(cx).device.instance.clone();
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
            |page, cx| {
                crate::Inventory::refresh(cx);
                page.reload(cx);
            },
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
            .children(self.editors.get(chosen).map(|e| e.view.clone()))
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
        let page = device_page(id, panel_page().child(panel));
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

struct Draft {
    stored: Rc<Settings>,
    edited: Settings,
    just_saved: bool,
}

/// Zakładka strony. Edytory marki mają numer z listy integracji.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Topic(Topic),
    Editor(usize),
}

/// To, co przetrwa odświeżenie listy urządzeń.
#[derive(Clone)]
struct Place {
    key: String,
    tab: Option<Tab>,
    picked: Option<Target>,
}

struct Panel {
    device: Device,
    /// Rysunek tego modelu, jeśli marka go podała.
    artwork: Option<&'static Artwork>,
    cache: Rc<cache::Entry>,
    digital: Option<digital::Editor>,
    /// Tylko do wyświetlenia podczas odczytu. Nie służy do zapisu.
    preview: Option<Rc<Settings>>,
    /// Kopia robocza istnieje tylko po udanym odczycie.
    draft: Option<Draft>,
    failure: Option<Error>,
    busy: bool,
    tab: Option<Tab>,
    editors: Rc<[Editor]>,
    range: Range,
    /// Miejsce wskazane na rysunku.
    picked: Option<Target>,
    fn_layer: bool,
    /// Punkt wykresu trzymany myszą.
    grabbed: Option<Setting>,
    light: Light,
    aliases: aliases::Aliases,
    /// Tylko widoczne urządzenie liczy klatki podglądu.
    shown: bool,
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
            artwork,
            device,
            draft: None,
            failure: None,
            busy: false,
            tab: place.as_ref().and_then(|place| place.tab).or(last),
            editors,
            range,
            picked: place.and_then(|place| place.picked),
            fn_layer: false,
            grabbed: None,
            shown: true,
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
        panel.animate(cx);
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
        }
    }

    /// Rysunek pokazuje kolory wysyłane do urządzenia, więc strona sprawdza je
    /// tak często, jak często się zmieniają.
    fn animate(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |panel, cx| {
            let mut pause = FRAME;
            loop {
                cx.background_executor().timer(pause).await;
                let Ok(moving) = panel.update(cx, |panel, cx| {
                    if !panel.shown {
                        return false;
                    }
                    let gallery = panel.light.has_editor()
                        && panel.current_tab() == Some(Tab::Topic(Topic::Lighting));
                    panel.light.joins_desk = crate::devices::joins_desk(&panel.device.instance, cx);
                    let moving = panel.light.step(gallery);
                    if std::mem::take(&mut panel.light.just_saved) {
                        crate::sync::keep_engines(cx);
                    }
                    if moving {
                        cx.notify();
                    }
                    moving
                }) else {
                    return;
                };
                pause = if moving { FRAME } else { STILL };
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

    fn read(&mut self, cx: &mut Context<Self>) {
        self.talk(false, cx, |connection| connection.read());
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.draft else {
            return;
        };
        let (before, after) = ((*draft.stored).clone(), draft.edited.clone());
        self.talk(true, cx, move |connection| {
            connection.write(&before, &after)
        });
    }

    /// Transmisja HID może trwać długo, więc nigdy nie blokuje okna.
    fn talk(
        &mut self,
        saving: bool,
        cx: &mut Context<Self>,
        request: impl FnOnce(&dyn Connection) -> Result<Settings, Error> + Send + 'static,
    ) {
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.failure = None;
        self.confirming_reset = false;
        self.controls.menu = None;
        self.controls.dragging = None;
        let cache = self.cache.clone();
        let request_id = cache.begin();
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async move { request(connection.as_ref()) })
                .await
                .map(Rc::new);
            cache.finish(request_id, result.as_ref().ok().cloned());
            let _ = panel.update(cx, |panel, cx| {
                panel.busy = false;
                panel.preview = None;
                match result {
                    Ok(stored) => {
                        panel.draft = Some(Draft {
                            edited: (*stored).clone(),
                            stored,
                            just_saved: saving,
                        });
                    }
                    Err(error) => {
                        // Po nieudanej rozmowie nie wiadomo, co jest w urządzeniu.
                        panel.draft = None;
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
        if self.busy {
            return;
        }
        if let Some(draft) = &mut self.draft
            && draft.edited.set(setting, value)
        {
            if let Some(connection) = &self.device.connection {
                draft.edited = connection.reshape(setting, draft.edited.clone());
            }
            draft.just_saved = false;
        }
    }

    /// Pierwsze kliknięcie tylko pyta, bo utraconych ustawień nie da się cofnąć.
    fn restore_factory(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.draft.is_none() {
            return;
        }
        if self.confirming_reset {
            self.talk(true, cx, |connection| connection.restore_factory());
        } else {
            self.confirming_reset = true;
        }
    }

    fn undo(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.edited = (*draft.stored).clone();
        }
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
            .map(|d| &d.edited)
            .or(self.preview.as_deref())
    }

    /// Mysz i klawiatura za jednym odbiornikiem mają ten sam egzemplarz USB.
    fn id(&self, part: impl std::fmt::Display) -> String {
        format!("{}-{part}", self.light.key)
    }

    fn topics(&self) -> Vec<Topic> {
        let mut topics: Vec<Topic> = self
            .edited()
            .into_iter()
            .flat_map(Settings::topics)
            .map(|(topic, _)| topic)
            .collect();
        // Obie warstwy klawiszy są na jednej zakładce.
        if topics.contains(&Topic::FnKeys) && !topics.contains(&Topic::Keys) {
            topics.push(Topic::Keys);
        }
        topics.retain(|topic| *topic != Topic::FnKeys);
        if (self.light.has_editor() || self.digital.is_some()) && !topics.contains(&Topic::Lighting)
        {
            topics.push(Topic::Lighting);
        }
        for topic in &mut topics {
            *topic = self.range.tab_topic(self.device.kind, *topic);
        }
        topics.sort();
        topics.dedup();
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
            .map(|(_, editor)| editor.view.clone())
            .collect()
    }

    fn tabs(&self) -> Vec<(Tab, &'static str, Icon, &'static str)> {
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
                let title = if self.device.kind == DeviceKind::Mouse && *topic == Topic::Sensitivity
                {
                    t!("device.topic.mouse_settings")
                } else {
                    topic.title()
                };
                (Tab::Topic(*topic), title, view::icon(*topic), "")
            })
            .chain(editors)
            .collect()
    }

    fn current_tab(&self) -> Option<Tab> {
        let tabs = self.tabs();
        let chosen = tabs.iter().find(|item| Some(item.0) == self.tab);
        chosen.or(tabs.first()).map(|item| item.0)
    }

    fn open_tab(&mut self, tab: Tab, _: &mut Context<Self>) {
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
            !self.busy,
            cx,
            Self::read,
        )
    }

    fn is_changed(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.edited != *draft.stored)
    }

    fn origin(&self) -> Option<Origin> {
        self.stored().map(|stored| stored.origin)
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.light.save();
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                cx.listener(|panel, _, _, _| panel.light.end_stroke()),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|panel, _, _, _| panel.light.end_stroke()),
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
