//! Kolory wysyłane poza wątkiem okna. Kontrolery i urządzenia z własnym
//! protokołem świecą także bez wspólnego RGB, według zapisanego wyglądu.
mod controllers;
mod direct;
mod lamp;

use crate::{Integration, Inventory, hardware::Hardware, openrgb::Sessions};
use gpui::App;
use ngine_core::{
    desk::SyncProfile,
    layout::{Element, Layout},
    lights::{Output, Shape},
    openrgb::Family,
    pacing::{Alarm, Waker},
    t,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Deref,
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub enum RgbSupport {
    /// Osobny silnik czyta wspólny profil również po zamknięciu okna.
    Engine(fn() -> bool),
    /// Sterownik zostaje w procesie huba.
    Embedded,
    /// Integracja ogranicza listę kontrolerów do własnych urządzeń.
    Controller(Hardware),
    /// Urządzenia, z którymi program rozmawia sam. Funkcja otwiera jeden
    /// egzemplarz USB, a kolory liczy i wysyła wspólny wątek huba.
    Direct(OpenLights),
    /// Jak `Direct`, ale dopóki działa program producenta, światła są jego.
    Yielding(OpenLights, Rival),
}

pub type OpenLights = fn(&str) -> Option<DirectLights>;
/// Nazwa działającego programu producenta. Pytamy przed każdą klatką, więc
/// odpowiedź musi być tania.
pub type Rival = fn() -> Option<&'static str>;

pub struct DirectLights {
    pub element: Element,
    pub shape: Shape,
    pub output: Box<dyn Output>,
}

impl RgbSupport {
    fn uses_inventory(self) -> bool {
        match self {
            Self::Direct(_) | Self::Yielding(..) | Self::Controller(_) => true,
            Self::Engine(_) | Self::Embedded => false,
        }
    }

    pub(crate) fn is_direct(self) -> bool {
        matches!(self, Self::Direct(_) | Self::Yielding(..))
    }
}

/// OpenRGB, którego nie uruchomił NGineHub, steruje wszystkim naraz, więc
/// oddajemy mu całe światła, dopóki działa.
fn foreign_session() -> Option<Status> {
    use ngine_core::openrgb;
    openrgb::external_active().then(|| {
        if openrgb::external_seen() {
            Status::Yielding("OpenRGB")
        } else {
            Status::Paused
        }
    })
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Status {
    Starting,
    Active,
    Paused,
    /// Światłami steruje program o tej nazwie.
    Yielding(&'static str),
    Missing,
    Package,
    Failed,
}

impl Status {
    /// Zdanie dla użytkownika, gdy urządzenie nie dostaje kolorów.
    pub fn obstacle(self) -> Option<String> {
        Some(match self {
            Self::Failed => t!("lights.failed").into(),
            Self::Paused => t!("hub.rgb.paused").into(),
            Self::Yielding(name) => t!("hub.rgb.yielding", name),
            Self::Starting | Self::Active | Self::Missing | Self::Package => return None,
        })
    }
}

/// Zakres pracy sterownika. Ukrycie np. RAM nie zatrzymuje animacji płyty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Parts {
    board: bool,
    gpu: bool,
    ram: bool,
}

impl Parts {
    fn visible(layout: &Layout) -> Self {
        Self {
            board: layout.includes(Element::Motherboard, None),
            gpu: layout.includes(Element::Gpu, None),
            ram: layout.includes(Element::Ram, None),
        }
    }

    fn for_family(self, family: Family) -> Self {
        match family {
            Family::Razer | Family::RgbNgine => Self::default(),
            Family::Gigabyte => self,
            Family::Gainward | Family::CoolerMaster => Self {
                gpu: self.gpu,
                ..Self::default()
            },
            // Pamięci te marki nie robią, a sterownik cudzych modułów jest wyłączony.
            Family::Asus | Family::Msi => Self { ram: false, ..self },
        }
    }

    fn includes(self, part: Element) -> bool {
        match part {
            Element::Motherboard => self.board,
            Element::Gpu => self.gpu,
            Element::Ram => self.ram,
            _ => false,
        }
    }

    fn any(self) -> bool {
        self.board || self.gpu || self.ram
    }
}

/// Dotychczasowe sterowniki PC mają po jednym wspólnym punkcie na rodzaj
/// części. Osobne wyjścia, w tym kontrolery SDK bez USB, wybieramy po kluczu.
#[derive(Clone, Default, PartialEq, Eq)]
struct Targets {
    parts: Parts,
    instances: Arc<[(Element, String)]>,
    /// Uprawnione wyjścia rgbNgine, także dla lokalnych efektów poza mapą.
    routes: Arc<[String]>,
}

impl Targets {
    fn from_inventory(id: &str, inventory: &crate::Inventory, layout: &Layout, pc: bool) -> Self {
        let devices = inventory
            .lighting()
            .filter(|r| r.entry.id == id && r.device.shared_rgb)
            .filter_map(|r| {
                let part = r.device.kind.art();
                let instance = r
                    .device
                    .instance
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())?;
                (allowed(part, pc) && layout.includes(part, Some(instance)))
                    .then(|| (part, instance.to_owned()))
            })
            .collect();
        Self {
            instances: devices,
            ..Default::default()
        }
    }

    fn set_routes(&mut self, inventory: &Inventory, allowed: impl Fn(&str) -> bool) {
        let mut routes: Vec<_> = inventory
            .lighting()
            .filter(|r| crate::hardware::is_rgbngine(r.entry) && r.device.shared_rgb)
            .filter_map(|r| r.device.instance.as_deref())
            .filter(|id| !id.trim().is_empty() && allowed(id))
            .map(str::to_owned)
            .collect();
        routes.sort_unstable();
        routes.dedup();
        self.instances = self
            .instances
            .iter()
            .filter(|(_, key)| routes.binary_search(key).is_ok())
            .cloned()
            .collect();
        self.routes = routes.into();
    }

    fn includes(&self, part: Element, instance: Option<&str>) -> bool {
        (instance.is_none() && self.parts.includes(part))
            || self
                .instances
                .iter()
                .any(|(kind, id)| *kind == part && Some(id.as_str()) == instance)
    }

    fn any(&self) -> bool {
        self.parts.any() || !self.instances.is_empty()
    }
}

/// Ta sama zgoda na podzespoły PC obowiązuje sterowniki marek i SDK.
pub(crate) fn is_built_in(part: Element) -> bool {
    matches!(
        part,
        Element::Motherboard | Element::Gpu | Element::Ram | Element::Case | Element::Fan
    )
}

fn allowed(part: Element, pc: bool) -> bool {
    pc || !is_built_in(part)
}

#[derive(Clone)]
struct Job {
    status: Status,
    targets: Targets,
    revision: u64,
}

/// Zgłoszenie dla jednego wątku. Śpiącego budzi zmiana zgłoszenia i jego
/// zniknięcie.
struct Order {
    job: Mutex<Job>,
    /// Brak, gdy świeci osobny silnik.
    waker: Option<Waker>,
}

impl Deref for Order {
    type Target = Mutex<Job>;
    fn deref(&self) -> &Self::Target {
        &self.job
    }
}

impl Order {
    fn wake(&self) {
        if let Some(waker) = &self.waker {
            waker.wake();
        }
    }
}

impl Drop for Order {
    fn drop(&mut self) {
        self.wake();
    }
}

type State = Arc<Order>;

/// Praca jednego wątku kończy się, gdy zniknie jego zgłoszenie. Wyłączone
/// wspólne RGB nie ma stanu, który warto pokazać.
fn synced(state: &State) -> Option<Status> {
    let job = state.lock().unwrap();
    job.targets.any().then_some(job.status)
}

fn report(handle: &Weak<Order>, seen: &Job, status: Status) {
    if let Some(state) = handle.upgrade() {
        let mut job = state.lock().unwrap();
        // Wynik sprzed zmiany mapy nie opisuje nowego zgłoszenia.
        if job.revision == seen.revision {
            job.status = status;
        }
    }
}

struct Direct {
    integration: &'static str,
    state: State,
    /// Zgoda na zapisy w pamięci, z którą ruszył ten wątek.
    stored: Option<bool>,
}

/// Które urządzenia z integracji otwiera ten proces. Te ze zgodą na zapisy
/// w pamięci otwiera zawsze.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    All,
    Native,
    Stored,
}

/// Jak otworzyć światła marki i komu ustępują.
#[derive(Clone, Copy)]
struct Opener(OpenLights, Rival);

impl Opener {
    fn alone(open: OpenLights) -> Self {
        Self(open, || None)
    }
}

#[derive(Default)]
pub(crate) struct Services {
    pub sessions: Sessions,
    /// Marki, których sprzęt obsługuje ten proces, a nie osobny program.
    owned: RefCell<HashSet<&'static str>>,
    workers: RefCell<HashMap<&'static str, State>>,
    controllers: RefCell<HashMap<&'static str, State>>,
    direct: RefCell<HashMap<String, Direct>>,
    // Szybkie odłączenie i podłączenie nie może otworzyć urządzenia, którego
    // poprzedni wątek jeszcze nie oddał.
    turns: RefCell<HashMap<String, Arc<Mutex<()>>>>,
    running: RefCell<Vec<thread::JoinHandle<()>>>,
    /// Silniki uruchomione dla własnych efektów, bez wspólnego RGB.
    kept: Arc<Mutex<HashSet<&'static str>>>,
}

impl gpui::Global for Services {}

/// Czy ostatni skan znalazł sprzęt, któremu program może wysyłać kolory.
pub(crate) fn on_desk(id: &str, inventory: &Inventory, layout: Option<&Layout>) -> bool {
    layout.is_some_and(|layout| {
        let targets = Targets::from_inventory(id, inventory, layout, true);
        // Urządzenie ze zgodą obsługuje ten proces, a nie silnik marki.
        let mut own = targets.instances.iter();
        own.any(|(part, id)| !inventory.grants.contains_key(&direct::Port::key(*part, id)))
    })
}

fn needs_engine(
    entry: &Integration,
    profile: &SyncProfile,
    inventory: &Inventory,
    layout: Option<&Layout>,
) -> bool {
    !(entry.isolated)()
        && (on_desk(entry.id, inventory, layout)
            || (entry.game_events
                && ngine_core::game::Rules::from_profile(profile, layout).sources() != 0))
}

fn present(entry: &Integration, inventory: &Inventory) -> bool {
    if crate::hardware::is_rgbngine(entry) {
        // Dopiero własny serwer zgłosi kontrolery, również na komputerze
        // bez obsługiwanych urządzeń USB.
        return enabled(Family::RgbNgine);
    }
    inventory.lighting().any(|report| {
        // Własny efekt może mieć też urządzenie, które nie bierze udziału we
        // wspólnym RGB. Wątek otwiera je dopiero, gdy taki efekt istnieje.
        let is_direct = report.entry.rgb.is_some_and(RgbSupport::is_direct);
        report.entry.id == entry.id && (report.device.shared_rgb || is_direct)
    })
}

/// Dla rgbNgine USB jest sygnałem do ponownego wykrycia sprzętu. Lista
/// klientów SDK nie może być wejściem dla skanu, który dopiero ją utworzy.
/// Dla integracji dedykowanych zachowujemy dotychczasowe filtrowanie.
fn sdk_request(
    id: &str,
    family: Family,
    inventory: &Inventory,
    active: bool,
) -> Option<Vec<String>> {
    if !active {
        return None;
    }
    if family == Family::RgbNgine {
        let mut ids: Vec<_> = inventory
            .usb
            .iter()
            .filter(|device| !device.id.trim().is_empty())
            .map(|device| device.id.clone())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        return Some(ids);
    }
    let mut devices = inventory
        .lighting()
        .filter(|r| r.entry.id == id && r.device.shared_rgb)
        .map(|r| r.device.instance.as_deref())
        .filter(|instance| {
            instance.is_none_or(|key| {
                !key.trim().is_empty() && crate::hardware::sdk_allowed(key, family)
            })
        })
        .peekable();
    devices.peek()?;
    Some(devices.flatten().map(str::to_owned).collect())
}

fn enabled(family: Family) -> bool {
    family != Family::RgbNgine || ngine_core::openrgb::usb::enabled()
}

/// Marki do uruchomienia po skanie i opcjonalne wykrywanie przez SDK.
fn waiting(
    entries: &'static [Integration],
    inventory: &Inventory,
    owned: &HashSet<&'static str>,
) -> Vec<&'static Integration> {
    if !inventory.scanned || inventory.scanning {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| {
            crate::login::allows(entry.id)
                && !(entry.isolated)()
                && !owned.contains(entry.id)
                && matches!(
                    entry.rgb,
                    Some(
                        RgbSupport::Controller(_)
                            | RgbSupport::Direct(_)
                            | RgbSupport::Yielding(..),
                    )
                )
                && present(entry, inventory)
        })
        .collect()
}

fn readable(entries: &'static [Integration], inventory: &Inventory) -> Vec<Hardware> {
    entries
        .iter()
        .filter(|entry| crate::login::allows(entry.id) && !(entry.isolated)())
        .filter(|entry| {
            inventory.lighting().any(|r| {
                r.entry.id == entry.id
                    && !r
                        .device
                        .instance
                        .as_deref()
                        .is_some_and(crate::hardware::native)
            })
        })
        .filter_map(|entry| match entry.rgb {
            Some(RgbSupport::Controller(hardware)) if enabled(hardware.family) => Some(hardware),
            _ => None,
        })
        .collect()
}

/// Własny efekt marki z osobnym silnikiem też ma świecić od startu programu,
/// a nie dopiero po otwarciu jej strony.
pub(crate) fn keep_engines(cx: &App) {
    let (Some(services), Some(inventory)) =
        (cx.try_global::<Services>(), cx.try_global::<Inventory>())
    else {
        return;
    };
    for (id, start) in lit_engines(inventory, has_own_look) {
        if crate::login::allows(id) && services.kept.lock().unwrap().insert(id) {
            let kept = services.kept.clone();
            thread::spawn(move || {
                // Następny skan albo zapis spróbuje jeszcze raz.
                if !start() {
                    kept.lock().unwrap().remove(id);
                }
            });
        }
    }
    // Marki działające w tym procesie uruchamia pętla okna.
    let mut embedded = inventory.lighting().map(|report| report.entry);
    let waits = embedded.any(|entry| {
        crate::login::allows(entry.id)
            && is_lit_here(entry, inventory)
            && services.kept.lock().unwrap().insert(entry.id)
    });
    if waits && let Some(nav) = cx.try_global::<crate::Navigation>() {
        nav.start_lights();
    }
}

fn has_own_look(key: &str) -> bool {
    ngine_core::lights::load(key).is_ok_and(|look| look.is_ours())
}

/// Czy marka bez osobnego programu ma podłączone urządzenie z własnym efektem.
pub(crate) fn is_lit_here(entry: &Integration, inventory: &Inventory) -> bool {
    matches!(entry.rgb, Some(RgbSupport::Embedded))
        && !(entry.isolated)()
        && inventory.lighting().any(|report| {
            let device = &report.device;
            let look = device.instance.as_deref().map(|instance| {
                has_own_look(&ngine_core::lights::key(device.kind.art(), instance))
            });
            report.entry.id == entry.id && look == Some(true)
        })
}

pub(crate) fn suspend(entry: &Integration, cx: &App) {
    let Some(s) = cx.try_global::<Services>() else { return };
    s.workers.borrow_mut().remove(entry.id);
    s.controllers.borrow_mut().remove(entry.id);
    s.kept.lock().unwrap().remove(entry.id);
    s.direct.borrow_mut().retain(|_, device| device.integration != entry.id);
    if let Some(RgbSupport::Controller(hardware)) = entry.rgb {
        s.sessions.forget(hardware.family);
    }
}

/// Przeładowanie jednej marki na życzenie. Zamyka jej uchwyty, szuka sprzętu od
/// nowa i każe otwartej stronie jeszcze raz go odczytać. Ustawienia, szkice
/// i pozostałe marki zostają bez zmian.
pub(crate) fn restart(entry: &'static Integration, cx: &mut App) {
    ngine_core::trace::note("hub", format_args!("{}: reloaded on request", entry.id));
    if !(entry.isolated)()
        && let (Some(services), Some(inventory)) =
            (cx.try_global::<Services>(), cx.try_global::<Inventory>())
    {
        services.restart(entry, SyncProfile::load().unwrap_or_default(), inventory);
        keep_engines(cx);
    }
    Inventory::refresh(cx);
    crate::device_panel::reload(cx);
}

/// Skan po poprzednim przeładowaniu jeszcze trwa albo to tylko podgląd.
pub(crate) fn can_restart(entry: &Integration, cx: &App) -> bool {
    !(entry.isolated)()
        && crate::login::allows(entry.id)
        && cx
            .try_global::<Inventory>()
            .is_some_and(|inventory| !inventory.scanning)
}

type Start = fn() -> bool;

fn lit_engines(
    inventory: &Inventory,
    is_ours: impl Fn(&str) -> bool,
) -> Vec<(&'static str, Start)> {
    let mut engines: Vec<(&'static str, Start)> = Vec::new();
    for report in inventory.lighting() {
        let entry = report.entry;
        let Some(RgbSupport::Engine(start)) = entry.rgb else {
            continue;
        };
        let known = engines.iter().any(|(id, _)| *id == entry.id);
        let Some(instance) = report.device.instance.as_deref() else {
            continue;
        };
        let key = ngine_core::lights::key(report.device.kind.art(), instance);
        if !known && !(entry.isolated)() && is_ours(&key) {
            engines.push((entry.id, start));
        }
    }
    engines
}

/// Uruchamia światła razem z programem, bez klikania. Hub przejmuje markę
/// tylko wtedy, gdy nie działa jej osobny program.
pub(crate) fn monitor(entries: &'static [Integration], cx: &mut App) {
    let mut read = 0;
    cx.observe_global::<Inventory>(move |cx| {
        let inventory = cx.global::<Inventory>();
        if inventory.scanned && !inventory.scanning {
            // Karty z OpenRGB znają połączenia dopiero po zapisaniu skanu.
            crate::wear::collect(inventory, cx);
        }
        // Opisy na otwartej stronie pochodzą z tego samego skanu co lista.
        if !inventory.scanning && read != inventory.generation {
            read = inventory.generation;
            for hardware in readable(entries, inventory) {
                crate::hardware::refresh(hardware, cx);
            }
        }
        let inventory = cx.global::<Inventory>();
        if inventory.scanned && !inventory.scanning {
            keep_engines(cx);
            // The first scan can finish after the startup Sync event. Repeat
            // selection on hotplug, including when a previously absent brand arrives.
            if crate::in_hub(cx)
                && SyncProfile::load().is_ok_and(|p| p.enabled)
                && let Some(nav) = cx.try_global::<crate::Navigation>()
            {
                nav.start_lights();
            }
        }
        let new = waiting(entries, inventory, &cx.global::<Services>().owned.borrow());
        if new.is_empty() {
            return;
        }
        let inventory = inventory.clone();
        let hub = crate::in_hub(cx);
        for entry in new {
            if !hub || crate::host::claim_integration(entry.id, false, cx) {
                cx.global::<Services>().owned.borrow_mut().insert(entry.id);
            }
        }
        cx.global::<Services>().refresh_usb(entries, &inventory);
    })
    .detach();
    // Nowa sesja albo lista kontrolerów. Wątek marki śpi, gdy nic się nie rusza.
    cx.observe_global::<crate::openrgb::Changed>(|cx| {
        if let Some(services) = cx.try_global::<Services>() {
            for order in services.controllers.borrow().values() {
                order.wake();
            }
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        cx.global::<Services>().shut_down();
        std::future::ready(())
    })
    .detach();
}

impl Services {
    pub fn status(&self, id: &str) -> Option<Status> {
        if let Some(state) = self.workers.borrow().get(id) {
            return Some(state.lock().unwrap().status);
        }
        if let Some(state) = self.controllers.borrow().get(id) {
            return synced(state);
        }
        let direct = self.direct.borrow();
        let all = direct.values().filter(|device| device.integration == id);
        let all: Vec<_> = all.filter_map(|device| synced(&device.state)).collect();
        // Jedna działająca sztuka wystarcza, a awaria jest ważniejsza od startu.
        let first = |wanted: fn(&Status) -> bool| all.iter().copied().find(wanted);
        first(|status| *status == Status::Active)
            .or_else(|| first(|status| matches!(status, Status::Yielding(_))))
            .or_else(|| first(|status| *status == Status::Paused))
            .or_else(|| first(|status| *status == Status::Failed))
            .or(all.first().copied())
    }

    /// Stan jednej sztuki. Stan marki nie powie o awarii, gdy obok działa
    /// druga taka sama.
    pub fn device_status(&self, part: Element, instance: &str) -> Option<Status> {
        let direct = self.direct.borrow();
        let device = direct.get(&direct::Port::key(part, instance))?;
        Some(device.state.lock().unwrap().status)
    }

    pub fn apply(
        &self,
        integrations: &'static [Integration],
        profile: SyncProfile,
        inventory: &Inventory,
    ) {
        crate::preferences::diagnostics::sync_changed(profile.enabled, profile.pc);
        self.update(integrations, profile, inventory, false);
    }

    /// Skan USB nie powinien włączać ani restartować silników innych producentów.
    pub fn refresh_usb(&self, entries: &'static [Integration], inventory: &Inventory) {
        if !entries
            .iter()
            .any(|e| e.rgb.is_some_and(RgbSupport::uses_inventory) && !(e.isolated)())
            && inventory.grants.is_empty()
            && self.direct.borrow().is_empty()
        {
            return;
        }
        self.update(
            entries,
            SyncProfile::load().unwrap_or_default(),
            inventory,
            true,
        );
    }

    fn restart(&self, entry: &'static Integration, profile: SyncProfile, inventory: &Inventory) {
        self.workers.borrow_mut().remove(entry.id);
        self.kept.lock().unwrap().remove(entry.id);
        // Nowy wątek czeka w `turns`, aż poprzedni odda światła i uchwyt.
        self.direct
            .borrow_mut()
            .retain(|_, device| device.integration != entry.id);
        if let Some(RgbSupport::Controller(hardware)) = entry.rgb
            && enabled(hardware.family)
        {
            self.sessions.retry(hardware.family);
            self.sessions.survey(hardware.family);
        }
        self.update(std::slice::from_ref(entry), profile, inventory, false);
    }

    fn update(
        &self,
        integrations: &'static [Integration],
        profile: SyncProfile,
        inventory: &Inventory,
        usb_only: bool,
    ) {
        let layout = profile.enabled.then(Layout::load).and_then(Result::ok);
        let parts = layout.as_ref().filter(|_| profile.pc).map(Parts::visible);
        for entry in integrations {
            if !crate::login::allows(entry.id) {
                continue;
            }
            let uses_inventory = entry.rgb.is_some_and(RgbSupport::uses_inventory);
            if !uses_inventory && inventory.scanned && !(entry.isolated)() {
                let targets = layout
                    .as_ref()
                    .map(|layout| Targets::from_inventory(entry.id, inventory, layout, profile.pc));
                let none = Opener::alone(|_| None);
                let targets = targets.unwrap_or_default();
                self.direct(entry.id, none, targets, inventory, usb_only, Reach::Stored);
            }
            let Some(support) = entry.rgb else { continue };
            if usb_only && !support.uses_inventory() {
                continue;
            }
            let mut targets = match &layout {
                Some(layout) if support.uses_inventory() => {
                    Targets::from_inventory(entry.id, inventory, layout, profile.pc)
                }
                _ => Targets::default(),
            };
            match support {
                RgbSupport::Engine(start) => {
                    if !needs_engine(entry, &profile, inventory, layout.as_ref()) {
                        self.workers.borrow_mut().remove(entry.id);
                    } else if self
                        .status(entry.id)
                        .is_none_or(|s| matches!(s, Status::Failed))
                    {
                        self.engine(entry.id, support, start);
                    }
                }
                RgbSupport::Embedded => {
                    let mut workers = self.workers.borrow_mut();
                    if !on_desk(entry.id, inventory, layout.as_ref()) {
                        workers.remove(entry.id);
                    } else {
                        workers.insert(entry.id, job(Status::Active, targets));
                    }
                }
                RgbSupport::Controller(hardware) => {
                    if !self.owned.borrow().contains(entry.id) {
                        continue;
                    }
                    targets.parts = parts.unwrap_or_default().for_family(hardware.family);
                    if inventory.scanned && hardware.family != Family::RgbNgine {
                        self.direct(
                            entry.id,
                            Opener::alone(crate::hardware::open_native),
                            targets.clone(),
                            inventory,
                            usb_only,
                            Reach::Native,
                        );
                    }
                    self.controllers(entry.id, hardware, targets, inventory, usb_only);
                }
                RgbSupport::Direct(_) | RgbSupport::Yielding(..) => {
                    let opener = match support {
                        RgbSupport::Yielding(open, rival) => Opener(open, rival),
                        RgbSupport::Direct(open) => Opener::alone(open),
                        _ => continue,
                    };
                    if self.owned.borrow().contains(entry.id) && inventory.scanned {
                        self.direct(entry.id, opener, targets, inventory, usb_only, Reach::All);
                    }
                }
            }
        }
    }

    fn engine(&self, id: &'static str, support: RgbSupport, start: fn() -> bool) {
        let state = job(Status::Starting, Targets::default());
        let handle = Arc::downgrade(&state);
        self.workers.borrow_mut().insert(id, state);
        thread::spawn(move || {
            let result = if start() { Ok(()) } else { Err(Status::Failed) };
            finish(&handle, support, result);
        });
    }

    fn controllers(
        &self,
        id: &'static str,
        hardware: Hardware,
        mut targets: Targets,
        inventory: &Inventory,
        usb_only: bool,
    ) {
        let mut controllers = self.controllers.borrow_mut();
        let active = enabled(hardware.family);
        if !inventory.scanned && active {
            // Pierwszy skan ustala pierwszeństwo integracji dedykowanych.
            if let Some(state) = controllers.get(id) {
                retarget(state, targets, usb_only);
            }
            return;
        }
        let Some(expected) = sdk_request(id, hardware.family, inventory, active) else {
            if controllers.remove(id).is_some() {
                self.sessions.forget(hardware.family);
            }
            return;
        };
        self.sessions.want(hardware, expected);
        if hardware.family == Family::RgbNgine {
            let roster = self.sessions.roster(hardware.family);
            targets.set_routes(inventory, |key| {
                crate::hardware::sdk_allowed(key, hardware.family)
                    && roster.as_ref().is_some_and(|r| {
                        self.sessions
                            .accepts(hardware.family, r.revision, Some(key))
                    })
            });
        }
        if let Some(state) = controllers.get(id) {
            retarget(state, targets, usb_only);
            return;
        }
        let alarm = Alarm::default();
        let state = job_for(&alarm, targets);
        let handle = Arc::downgrade(&state);
        controllers.insert(id, state);
        let sessions = self.sessions.clone();
        self.spawn(move || controllers::run(hardware, &handle, &sessions, &alarm));
    }

    fn direct(
        &self,
        id: &'static str,
        Opener(open, rival): Opener,
        targets: Targets,
        inventory: &Inventory,
        usb_only: bool,
        reach: Reach,
    ) {
        let mut devices = self.direct.borrow_mut();
        let mine = inventory
            .lighting()
            .filter(|report| report.entry.id == id)
            .filter_map(|report| {
                let instance = report.device.instance.clone()?;
                if !crate::hardware::direct_allowed(&instance, id) {
                    return None;
                }
                let part = report.device.kind.art();
                let key = direct::Port::key(part, &instance);
                let stored = inventory.grants.get(&key).map(|grant| grant.allowed);
                let is_ours = match reach {
                    Reach::All => true,
                    Reach::Native => stored.is_some() || crate::hardware::native(&instance),
                    Reach::Stored => stored.is_some(),
                };
                is_ours.then_some((key, (part, instance, stored)))
            });
        let found: HashMap<_, _> = mine.collect();
        // Zmiana zgody wymaga nowego wątku. Poprzedni odda najpierw światła.
        devices.retain(|key, device| {
            device.integration != id || found.get(key).is_some_and(|f| f.2 == device.stored)
        });
        for (key, (part, instance, stored)) in found {
            if let Some(device) = devices.get(&key) {
                retarget(&device.state, targets.clone(), usb_only);
                continue;
            }
            let alarm = Alarm::default();
            let state = job_for(&alarm, targets.clone());
            let handle = Arc::downgrade(&state);
            let turn = self
                .turns
                .borrow_mut()
                .entry(key.clone())
                .or_default()
                .clone();
            devices.insert(
                key,
                Direct {
                    integration: id,
                    state,
                    stored,
                },
            );
            let port = direct::Port {
                open,
                rival,
                integration: id,
                conflicting_session: if id == "network" {
                    || None
                } else {
                    foreign_session
                },
                part,
                instance,
                turn,
                stored: stored.map(|_| crate::wear::MEMORY),
            };
            self.spawn(move || {
                ngine_core::openrgb::with_native_lights(|| match stored {
                    Some(false) => direct::give_back(&port, &handle, &alarm),
                    _ => direct::run(&port, &handle, &alarm, lamp::Painter::default()),
                })
            });
        }
    }

    fn spawn(&self, work: impl FnOnce() + Send + 'static) {
        let mut running = self.running.borrow_mut();
        running.retain(|worker| !worker.is_finished());
        running.push(thread::spawn(work));
    }

    /// Oddaje światła przed zamknięciem programu. Zawieszone urządzenie nie
    /// zatrzyma go dłużej niż na chwilę.
    fn shut_down(&self) {
        self.controllers.borrow_mut().clear();
        self.direct.borrow_mut().clear();
        let deadline = Instant::now() + Duration::from_millis(1500);
        let running = self.running.take();
        while running.iter().any(|worker| !worker.is_finished()) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        self.sessions.shut_down();
    }
}

fn job(status: Status, targets: Targets) -> State {
    order(status, targets, None)
}

fn job_for(alarm: &Alarm, targets: Targets) -> State {
    order(Status::Starting, targets, Some(alarm.waker()))
}

fn order(status: Status, targets: Targets, waker: Option<Waker>) -> State {
    Arc::new(Order {
        job: Mutex::new(Job {
            status,
            targets,
            revision: 0,
        }),
        waker,
    })
}

fn retarget(state: &State, targets: Targets, usb_only: bool) {
    let mut job = state.lock().unwrap();
    if usb_only && job.targets == targets {
        return;
    }
    job.targets = targets;
    job.status = Status::Starting;
    job.revision = job.revision.wrapping_add(1);
    drop(job);
    state.wake();
}

fn finish(handle: &Weak<Order>, support: RgbSupport, result: Result<(), Status>) {
    if let Some(state) = handle.upgrade() {
        if let Err(error) = result {
            crate::preferences::diagnostics::sync_error(support, error);
        }
        state.lock().unwrap().status = result.err().unwrap_or(Status::Active);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DetectedDevice, DeviceKind, Report};
    use ngine_core::{desk::SyncFrame, lights::Spot};

    #[test]
    fn pc_uses_only_the_components_on_the_map_and_supported_by_its_driver() {
        let mut layout = Layout::default();
        layout.set_visible(Element::Motherboard, false);
        layout.set_visible(Element::Gpu, false);
        layout.set_visible(Element::Ram, false);
        layout.set_visible(Element::Case, true);
        let parts = Parts::visible(&layout);
        assert!(!parts.for_family(Family::Gigabyte).any());
        assert!(!parts.for_family(Family::Gainward).any());
        layout.set_visible(Element::Ram, true);
        let ram = Parts::visible(&layout);
        assert!(ram.for_family(Family::Gigabyte).includes(Element::Ram));
        assert!(!ram.for_family(Family::Gainward).any());
        layout.set_visible(Element::Motherboard, true);
        layout.set_visible(Element::Gpu, true);
        let all = Parts::visible(&layout);
        assert!(!all.for_family(Family::RgbNgine).any());
        let gainward = all.for_family(Family::Gainward);
        assert!(gainward.includes(Element::Gpu));
        assert!(!gainward.includes(Element::Motherboard));
        assert!(!gainward.includes(Element::Ram));
        assert!(
            all.for_family(Family::Gigabyte)
                .includes(Element::Motherboard)
        );
        assert!(!all.includes(Element::Case));
    }

    #[test]
    fn one_brand_can_drive_parts_and_usb_devices_together() {
        let all = Parts {
            board: true,
            gpu: true,
            ram: true,
        };
        let mut asus = Targets {
            parts: all.for_family(Family::Asus),
            instances: vec![(Element::Mouse, "a".to_owned())].into(),
            ..Default::default()
        };
        assert!(asus.includes(Element::Gpu, None));
        assert!(!asus.includes(Element::Ram, None));
        assert!(asus.includes(Element::Mouse, Some("a")));
        assert!(!asus.includes(Element::Mouse, Some("b")));
        // Bez zgody na części komputera zostają same urządzenia USB.
        asus.parts = Parts::default();
        assert!(asus.any() && !asus.includes(Element::Motherboard, None));
    }

    fn integration(id: &'static str, rgb: RgbSupport, isolated: fn() -> bool) -> Integration {
        Integration {
            id,
            devices: &[DeviceKind::Mouse],
            detect: |_| Vec::new(),
            catalogue: Vec::new,
            name: id,
            vendor: id,
            description: || "",
            icon: crate::icons::Icon::Mouse,
            accent: 0,
            controls: None,
            mount: |_, _, _| unreachable!(),
            background: None,
            isolated,
            startup: None,
            rgb: Some(rgb),
            game_events: false,
            input_profiles: false,
            sound: None,
            settings: None,
            batteries: None,
            artwork: &[],
        }
    }

    const RAZER: Hardware = Hardware {
        family: Family::Razer,
        read: || Ok(Vec::new()),
        matches: |_| true,
        position: |_| Element::Mouse,
        instance: |_| None,
    };

    #[test]
    fn usb_lighting_on_a_brand_card_uses_the_sdk_route_even_off_the_map() {
        use crate::devices::tests::{DPI, USB_RGB, mouse, organize};
        let inventory = organize(vec![
            mouse(&DPI, "usb-a"),
            mouse(&DPI, "usb-b"),
            mouse(&USB_RGB, "usb-a"),
            mouse(&USB_RGB, "usb-b"),
        ]);
        let part = Element::Mouse;
        let mut layout = Layout::default();
        layout.assign(part, "usb-a", "Twin #1");
        layout.assign(part, "usb-b", "Twin #2");
        let first = layout.slots(part).next().unwrap();
        layout.set_visible(first, false);
        let targets = Targets::from_inventory(USB_RGB.id, &inventory, &layout, false);
        assert!(!targets.includes(part, Some("usb-a")));
        assert!(targets.includes(part, Some("usb-b")));
        assert!(!Targets::from_inventory(DPI.id, &inventory, &layout, true).any());
        // Zmiana widoczności urządzeń nie restartuje wykrywania SDK.
        assert_eq!(
            sdk_request(USB_RGB.id, Family::RgbNgine, &inventory, true),
            Some(vec![])
        );
    }

    #[test]
    fn sdk_route_changes_retarget_local_looks_without_adding_them_to_the_desk() {
        use crate::devices::tests::{USB_RGB, mouse, organize};
        let mut modes_only = mouse(&USB_RGB, "modes");
        modes_only.device.shared_rgb = false;
        let inventory = organize(vec![
            mouse(&USB_RGB, "direct"),
            mouse(&USB_RGB, "sdk"),
            modes_only,
        ]);
        let mut local = Targets::default();
        local.set_routes(&inventory, |id| id != "direct");
        assert_eq!(local.routes.as_ref(), ["sdk"]);
        assert!(!local.any());
        let state = job(Status::Active, local.clone());
        local.set_routes(&inventory, |_| false);
        retarget(&state, local, true);
        assert_eq!(state.lock().unwrap().revision, 1);
        let mut shared = Targets::from_inventory(USB_RGB.id, &inventory, &Layout::default(), true);
        shared.set_routes(&inventory, |id| id != "direct");
        assert!(shared.includes(Element::Mouse, Some("sdk")));
        assert!(!shared.includes(Element::Mouse, Some("direct")));
        assert!(!shared.includes(Element::Mouse, Some("modes")));
    }

    #[test]
    fn sdk_discovery_starts_without_usb_and_does_not_depend_on_its_own_reports() {
        use crate::devices::tests::{USB_RGB, mouse};
        use ngine_core::adapters::UsbInstance;
        let scan = |inv: &Inventory, active| sdk_request(USB_RGB.id, Family::RgbNgine, inv, active);
        let mut inventory = Inventory {
            scanned: true,
            ..Default::default()
        };
        assert_eq!(scan(&inventory, true), Some(vec![]));
        assert_eq!(scan(&inventory, false), None);
        assert_eq!(sdk_request("razer", Family::Razer, &inventory, true), None);
        inventory.reports.push(mouse(&USB_RGB, "sdk-only"));
        assert_eq!(scan(&inventory, true), Some(vec![]));
        let usb = |id: &str| UsbInstance {
            vid: 123,
            pid: 987,
            id: id.into(),
        };
        inventory.usb = [usb("b"), usb("a"), usb("b"), usb("")].into();
        assert_eq!(scan(&inventory, true), Some(vec!["a".into(), "b".into()]));
        inventory.usb = [usb("b")].into();
        assert_eq!(scan(&inventory, true), Some(vec!["b".into()]));
    }

    #[test]
    fn sdk_parts_require_pc_consent_and_their_own_map_slot() {
        use crate::devices::tests::{USB_RGB, mouse, organize};
        for kind in crate::DeviceKind::ALL {
            let part = kind.art();
            let mut first = mouse(&USB_RGB, "a");
            first.device.kind = kind;
            let mut second = first.clone();
            second.device.instance = Some("b".into());
            let inventory = organize(vec![first, second]);
            let mut layout = Layout::default();
            layout.set_visible(part, true);
            crate::studio::assign_instances(&mut layout, &inventory);
            let hidden = layout
                .slots(part)
                .find(|&s| layout.instance_id(s) == Some("b"))
                .unwrap();
            layout.set_visible(hidden, false);
            for pc in [false, true] {
                let targets = Targets::from_inventory(USB_RGB.id, &inventory, &layout, pc);
                assert_eq!(
                    targets.includes(part, Some("a")),
                    pc || !is_built_in(part),
                    "{part:?}"
                );
                assert!(!targets.includes(part, Some("b")));
                assert!(!targets.includes(part, None));
            }
        }
    }

    #[test]
    fn sdk_rejects_anonymous_hardware_even_if_the_map_includes_mice() {
        use crate::devices::tests::{USB_RGB, mouse};
        let mut unknown = mouse(&USB_RGB, "not-an-address");
        unknown.device.instance = None;
        let inventory = Inventory {
            reports: vec![unknown, mouse(&USB_RGB, "  ")],
            scanned: true,
            ..Default::default()
        };
        assert!(!Targets::from_inventory(USB_RGB.id, &inventory, &Layout::default(), true).any());
    }

    #[test]
    fn shared_rgb_only_starts_brands_with_included_rgb_devices() {
        let entry = Box::leak(Box::new(integration(
            "hyperngine",
            RgbSupport::Embedded,
            || false,
        )));
        let mut inventory = Inventory::default();
        let mut layout = Layout::default();
        layout.set_visible(Element::Mouse, true);
        assert!(!on_desk(entry.id, &inventory, Some(&layout)));
        inventory.reports.push(Report {
            entry,
            device: DetectedDevice {
                kind: DeviceKind::Mouse,
                name: "Mouse".into(),
                instance: Some("usb".into()),
                shared_rgb: false,
            },
        });
        assert!(!on_desk(entry.id, &inventory, Some(&layout)));
        inventory.reports[0].device.shared_rgb = true;
        assert!(!on_desk("steelngine", &inventory, Some(&layout)));
        assert!(!on_desk(entry.id, &inventory, None));
        assert!(on_desk(entry.id, &inventory, Some(&layout)));
        layout.set_visible(Element::Mouse, false);
        assert!(!on_desk(entry.id, &inventory, Some(&layout)));
    }

    #[test]
    fn game_receiver_starts_without_brand_hardware_for_master_or_group_only() {
        use ngine_core::{
            desk::SyncMode,
            game::{Rules, Source},
        };
        let inventory = Inventory::default();
        let mut entry = integration("server", RgbSupport::Engine(|| true), || false);
        let mut master = SyncProfile {
            enabled: true,
            mode: SyncMode::Game,
            ..Default::default()
        };
        assert!(!needs_engine(&entry, &master, &inventory, None));
        entry.game_events = true;
        assert!(needs_engine(&entry, &master, &inventory, None));
        assert_eq!(
            Rules::from_profile(&master, None).sources(),
            Source::GameSense.mask()
        );
        let effect = master;
        master.mode = SyncMode::Wave;
        let mut library = ngine_core::desk::studio::Library::new(master, Layout::default());
        let group = library.add_group("Mouse").unwrap();
        assert!(library.toggle_group(group));
        assert!(library.toggle_member(group, Element::Mouse.into()));
        library.active_mut().effects.insert(group, effect);
        let layout = library.effective_layout();
        assert!(!needs_engine(&entry, &master, &inventory, None));
        assert!(needs_engine(&entry, &master, &inventory, Some(&layout)));
        master.enabled = false;
        assert!(!needs_engine(&entry, &master, &inventory, Some(&layout)));
        master.enabled = true;
        entry.isolated = || true;
        assert!(!needs_engine(&entry, &master, &inventory, Some(&layout)));
    }

    #[test]
    fn an_engine_starts_with_the_program_only_for_its_own_effect() {
        let entries: &'static [Integration] = Box::leak(Box::new([
            integration("lit", RgbSupport::Engine(|| true), || false),
            integration("preview", RgbSupport::Engine(|| true), || true),
            integration("alone", RgbSupport::Engine(|| true), || false),
            integration("direct", RgbSupport::Direct(|_| None), || false),
        ]));
        let mut inventory = Inventory::default();
        for entry in entries {
            for instance in ["a", "b"] {
                inventory.reports.push(Report {
                    entry,
                    device: DetectedDevice {
                        kind: DeviceKind::Mouse,
                        name: "Mouse".into(),
                        instance: Some(format!("{}-{instance}", entry.id)),
                        shared_rgb: true,
                    },
                });
            }
        }
        let started = lit_engines(&inventory, |key| !key.contains("alone"));
        let started: Vec<_> = started.into_iter().map(|(id, _)| id).collect();
        assert_eq!(started, ["lit"]);
    }

    #[test]
    fn lights_start_with_the_program_only_for_connected_hardware() {
        let entries: &'static [Integration] = Box::leak(Box::new([
            integration("ours", RgbSupport::Controller(RAZER), || false),
            integration("direct", RgbSupport::Direct(|_| None), || false),
            integration("preview", RgbSupport::Controller(RAZER), || true),
            integration("absent", RgbSupport::Controller(RAZER), || false),
            integration("dark", RgbSupport::Controller(RAZER), || false),
            integration("engine", RgbSupport::Engine(|| true), || false),
        ]));
        let mut inventory = Inventory::default();
        for entry in entries.iter().filter(|entry| entry.id != "absent") {
            inventory.reports.push(Report {
                entry,
                device: DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: "Mouse".into(),
                    instance: Some("a".into()),
                    shared_rgb: entry.id != "dark",
                },
            });
        }
        let ids = |inventory: &Inventory, owned: &HashSet<_>| {
            let new = waiting(entries, inventory, owned);
            new.iter().map(|entry| entry.id).collect::<Vec<_>>()
        };
        let mut owned = HashSet::new();
        assert!(ids(&inventory, &owned).is_empty());
        inventory.scanned = true;
        assert_eq!(ids(&inventory, &owned), ["ours", "direct"]);
        owned.insert("ours");
        assert_eq!(ids(&inventory, &owned), ["direct"]);
        inventory.scanning = true;
        assert!(ids(&inventory, &owned).is_empty());
    }

    #[test]
    fn status_describes_shared_rgb_and_not_the_own_look() {
        let services = Services::default();
        let part = |targets| job(Status::Active, targets);
        let mouse = Targets {
            instances: vec![(Element::Mouse, "a".to_owned())].into(),
            ..Default::default()
        };
        let mut controllers = services.controllers.borrow_mut();
        controllers.insert("own", part(Targets::default()));
        controllers.insert("shared", part(mouse.clone()));
        drop(controllers);
        assert!(services.status("own").is_none());
        assert!(matches!(services.status("shared"), Some(Status::Active)));
        for (key, status) in [("a", Status::Starting), ("b", Status::Failed)] {
            let device = Direct {
                integration: "direct",
                state: job(status, mouse.clone()),
                stored: None,
            };
            services.direct.borrow_mut().insert(key.into(), device);
        }
        assert!(matches!(services.status("direct"), Some(Status::Failed)));
        // Powód wstrzymania mówi więcej niż awaria drugiej sztuki.
        let device = Direct {
            integration: "direct",
            state: job(Status::Yielding("Vendor"), mouse.clone()),
            stored: None,
        };
        services.direct.borrow_mut().insert("c".into(), device);
        assert!(services.status("direct") == Some(Status::Yielding("Vendor")));
    }

    #[test]
    fn a_working_twin_does_not_hide_the_failure_of_the_other_one() {
        let services = Services::default();
        let both = Targets {
            instances: ["one", "two"].map(|id| (Element::Strip, id.into())).into(),
            ..Default::default()
        };
        for (id, status) in [("one", Status::Active), ("two", Status::Failed)] {
            let device = Direct {
                integration: "twins",
                state: job(status, both.clone()),
                stored: None,
            };
            let key = direct::Port::key(Element::Strip, id);
            services.direct.borrow_mut().insert(key, device);
        }
        assert!(services.status("twins") == Some(Status::Active));
        let obstacle = |id| services.device_status(Element::Strip, id)?.obstacle();
        assert!(obstacle("one").is_none());
        assert!(obstacle("two").is_some());
        assert!(obstacle("three").is_none());
    }

    #[test]
    fn consent_starts_a_worker_also_without_a_lighting_driver() {
        let plain = Integration {
            rgb: None,
            ..integration("plain", RgbSupport::Direct(|_| None), || false)
        };
        let entries: &'static [Integration] = Box::leak(Box::new([plain]));
        let services = Services::default();
        let mut inventory = Inventory {
            scanned: true,
            ..Default::default()
        };
        for id in ["consented", "other"] {
            inventory.reports.push(Report {
                entry: &entries[0],
                device: DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: "Mouse".into(),
                    instance: Some(id.into()),
                    shared_rgb: id == "consented",
                },
            });
        }
        let profile = SyncProfile {
            enabled: false,
            ..Default::default()
        };
        let key = direct::Port::key(Element::Mouse, "consented");
        let mut update = |allowed: Option<bool>| {
            let grant = |allowed| crate::wear::Grant {
                allowed,
                canvas: None,
            };
            let grants = allowed.map(|allowed| (key.clone(), grant(allowed)));
            inventory.grants = Arc::new(grants.into_iter().collect());
            services.update(entries, profile, &inventory, false);
            let direct = services.direct.borrow();
            let found = direct.iter();
            found
                .map(|(key, device)| (key.clone(), device.stored, device.state.clone()))
                .collect::<Vec<_>>()
        };
        assert!(update(None).is_empty());
        let allowed = update(Some(true));
        assert_eq!(allowed.len(), 1);
        assert_eq!((&allowed[0].0, allowed[0].1), (&key, Some(true)));
        let same = update(Some(true));
        assert!(Arc::ptr_eq(&same[0].2, &allowed[0].2));
        // Cofnięta zgoda kończy poprzedni wątek, a nowy tylko oddaje światła.
        let refused = update(Some(false));
        assert_eq!(refused[0].1, Some(false));
        assert!(!Arc::ptr_eq(&refused[0].2, &allowed[0].2));
        assert!(update(None).is_empty());
    }

    #[test]
    fn reloading_one_brand_replaces_only_its_own_lights() {
        let entries: &'static [Integration] = Box::leak(Box::new([
            integration("reloaded", RgbSupport::Direct(|_| None), || false),
            integration("untouched", RgbSupport::Direct(|_| None), || false),
        ]));
        let services = Services::default();
        let mut inventory = Inventory {
            scanned: true,
            ..Default::default()
        };
        for entry in entries {
            services.owned.borrow_mut().insert(entry.id);
            inventory.reports.push(Report {
                entry,
                device: DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: "Mouse".into(),
                    instance: Some(entry.id.into()),
                    shared_rgb: true,
                },
            });
        }
        let profile = SyncProfile {
            enabled: false,
            ..Default::default()
        };
        services.update(entries, profile, &inventory, false);
        let state = |id: &str| {
            let direct = services.direct.borrow();
            let mut all = direct.values().filter(|device| device.integration == id);
            all.next().map(|device| device.state.clone())
        };
        let before = (state("reloaded").unwrap(), state("untouched").unwrap());
        services.restart(&entries[0], profile, &inventory);
        assert!(!Arc::ptr_eq(&before.0, &state("reloaded").unwrap()));
        assert!(Arc::ptr_eq(&before.1, &state("untouched").unwrap()));
    }

    #[test]
    fn a_scan_without_changes_keeps_the_running_animation() {
        let mouse = Targets {
            instances: vec![(Element::Mouse, "a".to_owned())].into(),
            ..Default::default()
        };
        let alarm = Alarm::default();
        let state = job_for(&alarm, mouse.clone());
        let is_rung = || alarm.wait(Instant::now());
        retarget(&state, mouse.clone(), true);
        assert_eq!(state.lock().unwrap().revision, 0);
        assert!(!is_rung());
        retarget(&state, mouse, false);
        assert_eq!(state.lock().unwrap().revision, 1);
        assert!(is_rung());
        // Spóźniony wynik poprzedniej mapy nie zmienia nowego stanu.
        let seen = Job {
            revision: 0,
            ..state.lock().unwrap().clone()
        };
        report(&Arc::downgrade(&state), &seen, Status::Failed);
        assert!(matches!(state.lock().unwrap().status, Status::Starting));
        // Zniknięcie zgłoszenia też budzi wątek, bo ma oddać światła.
        assert!(!is_rung());
        drop(state);
        assert!(is_rung());
    }

    #[test]
    fn usb_sync_follows_each_mouse_and_the_keyboard_matrix_without_pc_opt_in() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "Basilisk #1");
        layout.assign(Element::Mouse, "b", "Basilisk #2");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.set_visible(second, false);
        let selected = Targets {
            instances: vec![(Element::Mouse, "a".to_owned())].into(),
            ..Default::default()
        };
        assert!(selected.includes(Element::Mouse, Some("a")));
        assert!(!selected.includes(Element::Mouse, Some("b")));
        assert!(!selected.includes(Element::Mouse, None));
        let profile = SyncProfile {
            enabled: true,
            mode: ngine_core::desk::SyncMode::Rainbow,
            ..Default::default()
        };
        assert!(!profile.pc && !Family::Razer.has_parts());
        let frame = SyncFrame::new(profile, layout, vec![], 250);
        let spots = [(1., 0.), (0.5, 0.5), (0., 0.)].map(|(x, y)| Spot::new(x, y));
        let sample = |part, spots: &[Spot]| {
            let mut colors = Vec::new();
            frame.sample_spots_into(part, None, spots, &mut colors);
            colors
        };
        let pixels = sample(Element::Keyboard, &spots);
        assert_eq!(
            pixels[0],
            frame.instance_point(Element::Keyboard, None, 1., 0.)
        );
        assert_eq!(
            pixels[1],
            frame.instance_point(Element::Keyboard, None, 0.5, 0.5)
        );
        assert_ne!(pixels[0], pixels[2]);
        let line = [0.25, 0.75].map(|y| Spot::new(0.5, y));
        assert_eq!(
            sample(Element::Strip, &line),
            [0.25, 0.75].map(|t| frame.instance_color(Element::Strip, None, t))
        );
    }
}
