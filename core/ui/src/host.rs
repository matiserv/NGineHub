//! Wszystkie programy tworzą ten sam typ okna. Integracje dostarczają
//! wyłącznie zawartość, bez własnej pętli zdarzeń i przycisków systemowych.
mod activation;
mod history;
mod prompt;
use crate::device_panel::{Editor, Only};
use crate::spatial::Spatial;
use crate::{DeviceKind, Inventory};
use crate::{instance, preferences, sound, sync, widgets::*};
use gpui::{
    AnyView, App, Bounds, Context, Entity, FocusHandle, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, NavigationDirection, QuitMode, Render, TitlebarOptions, Window,
    WindowBounds, WindowControlArea, WindowHandle, WindowOptions, div, prelude::*, px, rgb, size,
};
use history::{History, Page};
use ngine_core::i18n::{Language, language, set_language};
use ngine_core::{desk::SyncProfile, t, trace};
use std::process::ExitCode;

type Home = fn(Navigation, &mut App) -> AnyView;

#[derive(Clone, Copy)]
pub struct Integration {
    pub id: &'static str,
    pub devices: &'static [DeviceKind],
    pub detect: fn(&ngine_core::adapters::HardwareSnapshot) -> Vec<crate::DetectedDevice>,
    pub name: &'static str,
    pub vendor: &'static str,
    pub description: fn() -> &'static str,
    pub icon: Icon,
    pub accent: u32,
    pub mount: fn(Option<&str>, Navigation, &mut App) -> AnyView,
    /// Dla integracji z własnym zasobnikiem zamiast osobnego silnika.
    pub background: Option<fn(Navigation, &mut App)>,
    pub isolated: fn() -> bool,
    pub startup: Option<ngine_core::startup::Startup>,
    pub rgb: Option<sync::RgbSupport>,
    /// Integracja potrafi dostarczać znormalizowane zdarzenia gry do RGB.
    pub game_events: bool,
    /// Programowe profile klawiatury i myszy powiązane z fizycznym egzemplarzem.
    pub input_profiles: bool,
    /// Zakładki wspólnej strony Audio: miks, korektor, mikrofon.
    pub sound: Option<fn(&mut App) -> Vec<Editor>>,
    /// Ustawienia całej marki, które nie należą do jednego urządzenia.
    /// Trafiają do Ustawień, w hubie i w programie samodzielnym.
    pub settings: Option<fn(&mut App) -> AnyView>,
    /// Bateria każdego urządzenia, odpytywana w tle.
    pub batteries: Option<fn(&App) -> crate::Collect>,
    /// Własne rysunki modeli. Pozostałe mają wspólny rysunek rodzaju urządzenia.
    pub artwork: &'static [crate::artwork::Artwork],
}

impl Integration {
    pub(crate) fn symbol(&self) -> Icon {
        use ngine_core::badge::Badge;
        match Badge::of_brand(self.id) {
            Badge::Hub => self.icon,
            badge => Icon::Brand(badge),
        }
    }
}

enum Request {
    Device(
        DeviceKind,
        Option<&'static str>,
        Option<String>,
        Option<&'static str>,
    ),
    Scanned,
    Section(gpui::EntityId, &'static str, &'static str),
    Travel(NavigationDirection),
    Sync,
    /// Uruchamia markę bez zmiany strony.
    Start(&'static str),
    Layout,
    Show(&'static str, Option<&'static str>),
    Quit,
}

#[derive(Clone)]
pub struct Navigation(async_channel::Sender<Request>);
impl gpui::Global for Navigation {}

#[derive(Default)]
struct Claimed(Vec<&'static str>);
impl gpui::Global for Claimed {}

/// Profil może wystartować przy skanowaniu, zanim użytkownik otworzy kartę.
/// Kolejne uruchomienie panelu ma wtedy trafić do okna właściciela profili.
pub(crate) fn claim_integration(id: &'static str, activate: bool, cx: &mut App) -> bool {
    if cx.global::<Claimed>().0.contains(&id) {
        return true;
    }
    let nav = cx.global::<Navigation>().clone();
    let result = if activate {
        instance::claim(id, nav)
    } else {
        instance::claim_background(id, nav)
    };
    if result.unwrap_or(false) {
        cx.global_mut::<Claimed>().0.push(id);
        return true;
    }
    false
}

/// Odbiorcy odświeżają odczyty, pozostawiając robocze ustawienia w panelu.
pub(crate) struct Refresh;
impl gpui::Global for Refresh {}

struct RestoreSection(Option<&'static str>);
impl gpui::Global for RestoreSection {}

pub(crate) fn record_section<P: 'static>(
    previous: &'static str,
    next: &'static str,
    cx: &Context<P>,
) {
    if let Some(nav) = cx.try_global::<Navigation>() {
        let _ = nav
            .0
            .try_send(Request::Section(cx.entity_id(), previous, next));
    }
}

pub(crate) fn restored_section(cx: &mut App) -> Option<&'static str> {
    cx.try_global::<RestoreSection>()?.0?;
    cx.global_mut::<RestoreSection>().0.take()
}

impl Navigation {
    /// Uruchamia marki z własnym efektem, gdy wspólne RGB jest wyłączone.
    pub(crate) fn start_lights(&self) {
        let _ = self.0.try_send(Request::Sync);
    }

    fn travel(&self, direction: NavigationDirection) {
        let _ = self.0.try_send(Request::Travel(direction));
    }
    pub fn device(&self, kind: DeviceKind, provider: Option<&'static str>) {
        let _ = self.0.try_send(Request::Device(kind, provider, None, None));
    }
    pub(crate) fn device_section(&self, kind: DeviceKind, id: &'static str, section: &'static str) {
        let _ = self
            .0
            .try_send(Request::Device(kind, Some(id), None, Some(section)));
    }
    pub fn manage(&self, report: &crate::Report) {
        self.open_device(report, None);
    }
    pub fn manage_section(&self, report: &crate::Report, section: &'static str) {
        self.open_device(report, Some(section));
    }
    fn open_device(&self, report: &crate::Report, section: Option<&'static str>) {
        let _ = self.0.try_send(Request::Device(
            report.device.kind,
            Some(report.entry.id),
            report.device.instance.clone(),
            section,
        ));
    }
    pub fn show(&self, id: &'static str) {
        let _ = self.0.try_send(Request::Show(id, None));
    }
    pub fn show_section(&self, id: &'static str, section: &'static str) {
        let _ = self.0.try_send(Request::Show(id, Some(section)));
    }
    /// Skrót --layout otwiera tę samą sesję studia co przejście z menu.
    pub fn edit_layout(&self) {
        let _ = self.0.try_send(Request::Layout);
    }
    pub fn shared_rgb(&self) {
        self.show(RGB);
    }
    pub fn settings(&self) {
        self.show(SETTINGS);
    }
    pub(crate) fn start(&self, id: &'static str) {
        let _ = self.0.try_send(Request::Start(id));
    }
    pub(crate) fn home(&self) {
        self.show(HUB);
    }
    /// Wspólna strona dźwięku.
    pub fn audio(&self) {
        self.show(sound::PAGE);
    }
    pub(crate) fn apply_rgb(&self) {
        let _ = self.0.try_send(Request::Sync);
    }
    pub fn quit(&self) {
        let _ = self.0.try_send(Request::Quit);
    }
}

pub(crate) const HUB: &str = "nginehub";
const RGB: &str = "hub-rgb";
const SETTINGS: &str = "hub-settings";
const MORE: &str = "hub-more";

pub fn in_hub(cx: &App) -> bool {
    cx.has_global::<HubMode>()
}
/// Czy marka z własnym zasobnikiem trzyma program po zamknięciu okna.
#[cfg(windows)]
pub(crate) fn has_resident(cx: &App) -> bool {
    cx.try_global::<Resident>().is_some()
}
struct Resident;
impl gpui::Global for Resident {}

pub(crate) struct HubMode;
impl gpui::Global for HubMode {}

#[derive(Clone)]
struct Host {
    nav: Navigation,
    integrations: &'static [Integration],
    home: Option<Home>,
}

impl Host {
    fn mount(&self, page: &Page, cx: &mut App) -> AnyView {
        cx.set_global(crate::macro_page::Active(
            page.id == crate::macro_page::PAGE,
        ));
        cx.set_global(crate::devices::Selection(page.instance.clone()));
        cx.set_global(RestoreSection(page.section));
        cx.set_global(Only(None));
        let tab = page
            .device
            .map(DeviceKind::id)
            .or(page.launch_tab.as_deref());
        self.view(page.id, tab, cx)
    }

    fn find(&self, id: &str) -> Option<&'static Integration> {
        self.integrations
            .iter()
            .find(|entry| entry.id == id)
            .or_else(|| {
                (id == sound::PAGE)
                    .then(|| sound::owner(self.integrations))
                    .flatten()
            })
    }

    fn view(&self, id: &str, tab: Option<&str>, cx: &mut App) -> AnyView {
        if id == HUB
            && let Some(kind) = tab.and_then(DeviceKind::from_id)
        {
            let entries = self.integrations;
            let nav = self.nav.clone();
            return cx.new(|_| ChooseDevice { entries, nav, kind }).into();
        }
        if matches!(id, RGB | SETTINGS) {
            preferences::mount(self.integrations, self.nav.clone(), id == RGB, cx)
        } else if id == crate::macro_page::PAGE {
            crate::macro_page::mount(self.integrations, cx)
        } else if id == crate::game_profiles::PAGE {
            crate::game_profiles::mount(self.integrations, self.nav.clone(), cx)
        } else if id == MORE {
            let (entries, nav) = (self.integrations, self.nav.clone());
            cx.new(|_| MoreIntegrations { entries, nav }).into()
        } else if id == crate::screens::PAGE {
            crate::screens::mount(self.nav.clone(), cx)
        } else if id == sound::PAGE {
            sound::mount(self.integrations, self.nav.clone(), cx)
        } else if let Some(entry) = self.find(id) {
            (entry.mount)(tab, self.nav.clone(), cx)
        } else {
            self.home.expect("missing home")(self.nav.clone(), cx)
        }
    }
}

pub fn standalone(entry: &'static Integration) -> ExitCode {
    run(std::slice::from_ref(entry), None)
}

pub fn run(integrations: &'static [Integration], home: Option<Home>) -> ExitCode {
    let first = &integrations[0];
    let id = if home.is_some() { HUB } else { first.id };
    let isolated = integrations.iter().all(|entry| (entry.isolated)());
    // Programy marek uruchamiają `nginehub.exe --only marka` z dalszymi argumentami.
    let mut arguments = std::env::args().skip(1).peekable();
    if arguments.next_if(|first| first == "--only").is_some() {
        arguments.next();
        #[cfg(windows)]
        crate::brand::separate(id);
    }
    let argument = arguments
        .next()
        .filter(|arg| ngine_platform::CAPABILITIES.tray || arg != "--tray");
    if matches!(argument.as_deref(), Some("--quit" | "--zakoncz")) {
        return if instance::quit(id) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    // Autostart huba ma sens tylko z włączonym działaniem w tle.
    if home.is_none()
        && argument.as_deref() == Some("--tray")
        && first.startup.is_some()
        && (first.detect)(&Default::default()).is_empty()
    {
        return ExitCode::SUCCESS;
    }
    let sdk = argument.as_deref() == Some("--sdk") && home.is_some();
    if sdk && (isolated || !ngine_core::api::Programs::load().is_ok_and(|config| config.enabled)) {
        return ExitCode::FAILURE;
    }
    let quiet = sdk || (argument.as_deref() == Some("--tray") && home.is_some());
    if quiet && !sdk && !ngine_core::alerts::Preferences::load().is_ok_and(|saved| saved.background)
    {
        return ExitCode::SUCCESS;
    }
    let (tx, rx) = async_channel::unbounded();
    let nav = Navigation(tx);
    if !isolated {
        // Nazwa żyje do końca procesu, tak jak wątek i obsługa awarii.
        let program: &'static str = if home.is_some() {
            HUB
        } else {
            crate::report::window_name(first.id).leak()
        };
        trace::log_panics(program);
        let owner = if sdk {
            instance::claim_background
        } else {
            instance::claim
        };
        match owner(id, nav.clone()) {
            Ok(true) => trace::serve(program),
            Ok(false) => return ExitCode::SUCCESS,
            Err(error) => {
                trace::error(
                    "window",
                    format_args!("another copy cannot be asked: {error}"),
                );
                return ExitCode::FAILURE;
            }
        }
    }
    let _screens = (!isolated && home.is_some()).then(crate::screens::Running::start);
    let host = Host {
        nav: nav.clone(),
        integrations,
        home,
    };
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            let mut active = Vec::new();
            cx.set_prompt_builder(prompt::build);
            crate::spatial::init(cx);
            cx.set_global(nav.clone());
            cx.set_global(Claimed::default());
            cx.set_global(Refresh);
            if home.is_some() {
                cx.set_global(HubMode);
            }
            if sound::owner(integrations).is_some() {
                cx.set_global(sound::Present);
            }
            preferences::diagnostics::monitor(cx);
            Inventory::monitor(integrations, isolated, cx);
            if home.is_some() {
                let scanner = nav.clone();
                cx.observe_global::<Inventory>(move |cx| {
                    let inventory = cx.global::<Inventory>();
                    if inventory.scanned && !inventory.scanning {
                        let _ = scanner.0.try_send(Request::Scanned);
                    }
                })
                .detach();
            }
            if !isolated && integrations.iter().any(|entry| entry.input_profiles) {
                crate::bindings::monitor(cx);
            }
            let services = sync::Services::default();
            if integrations.iter().any(|entry| {
                matches!(entry.rgb, Some(sync::RgbSupport::Controller(_))) && !(entry.isolated)()
            }) {
                services.sessions.monitor(cx);
            }
            cx.set_global(services);
            sync::monitor(integrations, cx);
            #[cfg(windows)]
            if !isolated && (home.is_some() || first.id == "audiongine") {
                crate::mix_input::start(nav.clone());
            }
            crate::status::monitor(integrations, nav.clone(), isolated, cx);
            if home.is_some() {
                crate::remote::monitor(isolated, cx);
                if (!quiet || sdk) && !isolated {
                    sound::resume();
                }
            }
            if home.is_none()
                && let Some(start) = first.background
            {
                start(nav.clone(), cx);
                active.push(first.id);
            }
            if home.is_some() && SyncProfile::load().is_ok_and(|p| p.enabled) {
                nav.apply_rgb();
            }
            if !sdk && (argument.as_deref() != Some("--tray") || (active.is_empty() && !quiet)) {
                nav.show(id);
                if argument.as_deref() == Some("--layout") {
                    nav.edit_layout();
                }
            }
            cx.spawn(async move |cx| {
                let mut window: Option<WindowHandle<Shell>> = None;
                let mut tab = argument.filter(|arg| !arg.starts_with("--"));
                while let Ok(request) = rx.recv().await {
                    let mut device = None;
                    let mut instance = None;
                    let section;
                    let target = match request {
                        Request::Scanned => {
                            if let Some(window) = window {
                                let _ = window.update(cx, |shell, window, cx| {
                                    let previous = shell.history.current().clone();
                                    let Some(kind) = previous.waiting_for() else {
                                        return;
                                    };
                                    let Some(report) = cx.global::<Inventory>().only_device(kind)
                                    else {
                                        return;
                                    };
                                    let entry = report.entry;
                                    let instance = report.device.instance.clone();
                                    if !active.contains(&entry.id) {
                                        if !activate(entry, &nav, isolated, false, cx) {
                                            return;
                                        }
                                        active.push(entry.id);
                                    }
                                    shell.history.resolve_device(entry.id, instance);
                                    shell.display(&previous, window, cx);
                                });
                            }
                            continue;
                        }
                        Request::Device(kind, explicit, key, tab) => {
                            section = tab;
                            device = Some(kind);
                            let mut provider = explicit;
                            instance = key;
                            if instance.is_none() {
                                cx.update(|cx| {
                                    if let Some(report) = cx
                                        .global::<Inventory>()
                                        .devices(kind)
                                        .find(|r| explicit.is_none_or(|id| r.entry.id == id))
                                    {
                                        provider = Some(report.entry.id);
                                        instance = report.device.instance.clone();
                                    }
                                });
                            }
                            provider
                                .filter(|id| {
                                    host.find(id)
                                        .is_some_and(|entry| entry.devices.contains(&kind))
                                })
                                .unwrap_or(HUB)
                        }
                        Request::Sync if isolated && home.is_some() => continue,
                        Request::Sync => {
                            cx.update(|cx| {
                                let profile = SyncProfile::load().unwrap_or_default();
                                let inventory = cx.global::<Inventory>().clone();
                                if home.is_some() {
                                    let layout = profile
                                        .enabled
                                        .then(ngine_core::layout::Layout::load)
                                        .and_then(Result::ok);
                                    for entry in integrations {
                                        if let Some(sync::RgbSupport::Embedded) = entry.rgb
                                            && !active.contains(&entry.id)
                                            && (sync::on_desk(
                                                entry.id,
                                                &inventory,
                                                layout.as_ref(),
                                            ) || sync::is_lit_here(entry, &inventory))
                                            && (isolated || claim_integration(entry.id, false, cx))
                                            && let Some(start) = entry.background
                                        {
                                            start(nav.clone(), cx);
                                            cx.set_global(Resident);
                                            active.push(entry.id);
                                        }
                                    }
                                }
                                cx.global_mut::<sync::Services>().apply(
                                    integrations,
                                    profile,
                                    &inventory,
                                );
                                crate::remote::rgb_applied(&profile, cx);
                            });
                            continue;
                        }
                        Request::Start(id) => {
                            if home.is_some()
                                && let Some(entry) = host.find(id)
                                && !active.contains(&entry.id)
                                && cx.update(|cx| activate(entry, &nav, isolated, false, cx))
                            {
                                active.push(entry.id);
                                // Strona otwarta przed startem czeka na sterownik.
                                cx.update(|cx| cx.set_global(Refresh));
                            }
                            continue;
                        }
                        Request::Quit => {
                            if let Some(window) = window
                                && window
                                    .update(cx, |shell, window, cx| {
                                        shell.navigate(Destination::Quit, window, cx);
                                    })
                                    .is_ok()
                            {
                                continue;
                            }
                            return cx.update(|cx| cx.quit());
                        }
                        Request::Show(target, tab) => {
                            section = tab;
                            target
                        }
                        Request::Section(source, previous, next) => {
                            if let Some(window) = window {
                                let _ = window.update(cx, |shell, _, cx| {
                                    if shell.view.entity_id() == source {
                                        shell.history.section(previous, next);
                                        shell.transition = Some(std::time::Instant::now());
                                        cx.notify();
                                    }
                                });
                            }
                            continue;
                        }
                        Request::Travel(direction) => {
                            if let Some(window) = window {
                                let _ = window.update(cx, |shell, window, cx| {
                                    shell.navigate(Destination::Travel(direction), window, cx);
                                });
                            }
                            continue;
                        }
                        Request::Layout => {
                            if let Some(window) = window {
                                let _ = window.update(cx, |shell, window, cx| {
                                    shell.navigate(
                                        Destination::Visit(Page::new(RGB, None, None)),
                                        window,
                                        cx,
                                    );
                                    if let Ok(editor) =
                                        shell.view.clone().downcast::<preferences::Settings>()
                                    {
                                        editor.update(cx, |view, cx| view.open_map(cx));
                                    }
                                });
                            }
                            continue;
                        }
                    };
                    if home.is_some()
                        && target != sound::PAGE
                        && let Some(entry) = host.find(target)
                        && !active.contains(&entry.id)
                    {
                        if !cx.update(|cx| activate(entry, &nav, isolated, true, cx)) {
                            continue;
                        }
                        active.push(entry.id);
                    }
                    let mut page = Page::new(target, device, instance);
                    page.section = section;
                    if let Some(handle) = window
                        && handle
                            .update(cx, |shell, window, cx| {
                                shell.navigate(Destination::Visit(page.clone()), window, cx);
                                activation::reveal(window, cx);
                            })
                            .is_ok()
                    {
                        continue;
                    }
                    let opened = cx
                        .update(|cx| {
                            let host = host.clone();
                            page.launch_tab = tab.take();
                            let mut initial = size(px(1200.), px(780.));
                            if let Some(screen) = cx.primary_display() {
                                let available = screen.bounds().size;
                                initial.width = initial.width.min(available.width);
                                initial.height = initial
                                    .height
                                    .min((available.height - px(64.)).max(px(480.)));
                            }
                            let bounds = Bounds::centered(None, initial, cx);
                            let title = if home.is_some() {
                                "NGineHub"
                            } else {
                                first.name
                            };
                            let options = WindowOptions {
                                focus: !isolated,
                                #[cfg(target_os = "linux")]
                                app_id: Some("nginehub".into()),
                                #[cfg(target_os = "linux")]
                                window_decorations: Some(gpui::WindowDecorations::Server),
                                window_bounds: Some(WindowBounds::Windowed(bounds)),
                                window_min_size: Some(size(
                                    px(980.).min(initial.width),
                                    px(580.).min(initial.height),
                                )),
                                titlebar: Some(TitlebarOptions {
                                    title: Some(title.into()),
                                    appears_transparent: true,
                                    ..Default::default()
                                }),
                                ..Default::default()
                            };
                            cx.open_window(options, move |window, cx| {
                                #[cfg(windows)]
                                crate::brand::set_icon(
                                    window,
                                    home.is_none()
                                        .then(|| ngine_core::badge::Badge::of_brand(first.id)),
                                );
                                if !isolated {
                                    activation::reveal(window, cx);
                                }
                                let view = host.mount(&page, cx);
                                let shell = cx.new(|cx| Shell {
                                    host,
                                    view,
                                    transition: None,
                                    confirming_layout: false,
                                    history: History::new(page),
                                    focus: cx.focus_handle(),
                                    standalone: None,
                                    rgb: None,
                                    error: false,
                                });
                                let weak = shell.downgrade();
                                window.on_window_should_close(cx, move |window, cx| {
                                    weak.update(cx, |shell, cx| {
                                        shell.can_leave(&Destination::Close, window, cx)
                                    })
                                    .unwrap_or(true)
                                });
                                shell
                            })
                        })
                        .await;
                    match opened {
                        Ok(handle) => window = Some(handle),
                        Err(error) => {
                            trace::error("window", format_args!("not opened: {error}"));
                            return cx.update(|cx| cx.quit());
                        }
                    }
                }
            })
            .detach();
        });
    ExitCode::SUCCESS
}

/// Kliknięcie ikony silnika w zasobniku wraca do tego samego okna, nawet po
/// powrocie na stronę integracji. `false`, gdy marka działa w innym oknie,
/// które `raise` pokazuje na wierzchu.
fn activate(
    entry: &'static Integration,
    nav: &Navigation,
    isolated: bool,
    raise: bool,
    cx: &mut App,
) -> bool {
    if !isolated && !claim_integration(entry.id, raise, cx) {
        return false;
    }
    if let Some(start) = entry.background {
        start(nav.clone(), cx);
        cx.set_global(Resident);
    }
    true
}

#[derive(Clone)]
enum Destination {
    Visit(Page),
    Travel(NavigationDirection),
    Close,
    Quit,
}

struct Shell {
    host: Host,
    view: AnyView,
    transition: Option<std::time::Instant>,
    confirming_layout: bool,
    history: History,
    focus: FocusHandle,
    // Dwa widoki z lokalnymi szkicami. Historia nie zatrzymuje innych paneli.
    standalone: Option<AnyView>,
    rgb: Option<AnyView>,
    error: bool,
}

/// Marki, których sprzęt widać, i cała reszta. Pakiety SDK użytkownika są
/// zawsze wśród reszty, obok pozostałych integracji.
fn by_presence(
    entries: &'static [Integration],
    cx: &App,
) -> (Vec<&'static Integration>, Vec<&'static Integration>) {
    let reports = cx
        .try_global::<Inventory>()
        .map_or(&[][..], |inventory| &inventory.reports);
    entries.iter().partition(|entry| {
        entry.id != crate::extensions::ID
            && reports.iter().any(|report| report.entry.id == entry.id)
    })
}

fn title(entry: &Integration) -> &'static str {
    if entry.id == crate::extensions::ID {
        t!("hub.sdk.title")
    } else {
        entry.name
    }
}

struct MoreIntegrations {
    entries: &'static [Integration],
    nav: Navigation,
}

impl Render for MoreIntegrations {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = panel_page().child(heading(t!("hub.more.title"), t!("hub.more.intro")));
        let audio =
            sound::owner(self.entries).filter(|a| !self.entries.iter().any(|e| e.id == a.id));
        for entry in audio.into_iter().chain(by_presence(self.entries, cx).1) {
            let page = if entry.sound.is_some() {
                sound::PAGE
            } else {
                entry.id
            };
            let open = button_with(
                entry.id,
                Icon::Right,
                t!("hub.devices.open"),
                true,
                cx,
                move |view: &mut Self, _| view.nav.show(page),
            );
            let name = row()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(icon(entry.symbol(), 32., entry.accent))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(card_title(title(entry)))
                        .child(hint((entry.description)())),
                );
            content = content
                .child(panel_box().child(row().justify_between().gap_4().child(name).child(open)));
        }
        crate::spatial::scroll("more", div().id("more").size_full().child(content))
    }
}

/// Nie uruchamiamy losowej integracji, jeśli żaden sterownik nie rozpoznał sprzętu.
struct ChooseDevice {
    entries: &'static [Integration],
    nav: Navigation,
    kind: DeviceKind,
}

impl Render for ChooseDevice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let devices: Vec<_> = cx
            .global::<Inventory>()
            .devices(self.kind)
            .cloned()
            .collect();
        if !devices.is_empty() {
            let mut page = panel_page().child(heading(self.kind.label(), t!("hub.devices.intro")));
            for (index, report) in devices.into_iter().enumerate() {
                let name = report.entry.name;
                page = page.child(
                    card_with(
                        report.device.name.clone(),
                        button_with(
                            format!("choose-{index}"),
                            Icon::Right,
                            t!("hub.devices.open"),
                            true,
                            cx,
                            move |view, _| view.nav.manage(&report),
                        ),
                    )
                    .child(hint(name)),
                );
            }
            return crate::spatial::scroll("choose", div().id("choose").size_full().child(page));
        }
        let mut content = panel_page().child(heading(self.kind.label(), t!("hub.devices.missing")));
        for entry in self
            .entries
            .iter()
            .filter(|e| e.devices.contains(&self.kind))
        {
            content = content.child(
                card_with(
                    entry.name,
                    button_with(
                        entry.id,
                        Icon::Right,
                        t!("hub.devices.open"),
                        true,
                        cx,
                        move |view, _| {
                            view.nav.device(view.kind, Some(entry.id));
                        },
                    ),
                )
                .child(hint((entry.description)())),
            );
        }
        crate::spatial::scroll("choose", div().id("choose").size_full().child(content))
    }
}

impl Shell {
    fn rgb_editor(&self) -> Option<Entity<preferences::Settings>> {
        let view = if self.history.current().id == RGB {
            &self.view
        } else {
            self.rgb.as_ref()?
        };
        view.clone().downcast().ok()
    }

    fn can_leave(
        &mut self,
        destination: &Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui::{PromptButton, PromptLevel};
        if self.confirming_layout {
            return false;
        }
        // Zmiana panelu zachowuje szkic. Dopiero zamknięcie okna kończy sesję.
        if !matches!(destination, Destination::Quit | Destination::Close) {
            return true;
        }
        let Some(editor) = self.rgb_editor() else {
            return true;
        };
        if !editor.read(cx).dirty() {
            return true;
        }
        // Zachowaj pierwsze żądanie. Kolejne kliknięcie, Esc lub komunikat
        // z zasobnika nie może wybrać za użytkownika odrzucenia zmian.
        self.confirming_layout = true;
        let destination = destination.clone();
        let choice = window.prompt(
            PromptLevel::Warning,
            t!("layout.dirty"),
            Some(t!("studio.leave")),
            &[
                PromptButton::ok(t!("studio.save")),
                PromptButton::new(t!("layout.discard")),
                PromptButton::cancel(t!("layout.cancel")),
            ],
            cx,
        );
        cx.spawn_in(window, async move |shell, cx| {
            let answer = choice.await.ok();
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.confirming_layout = false;
                let Some(editor) = shell.rgb_editor() else {
                    return;
                };
                let leave = match answer {
                    Some(0) => editor.update(cx, |studio, cx| {
                        let result = studio.save_rgb();
                        cx.notify();
                        result
                    }),
                    Some(1) => true,
                    _ => false,
                };
                if leave {
                    shell.proceed(destination, window, cx);
                } else if answer == Some(0) {
                    shell.navigate(Destination::Visit(Page::new(RGB, None, None)), window, cx);
                }
            });
        })
        .detach();
        false
    }

    fn navigate(&mut self, destination: Destination, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.history.current();
        match &destination {
            Destination::Visit(page)
                if current.same_panel(page)
                    && (page.section.is_none() || current.section == page.section) =>
            {
                return;
            }
            Destination::Travel(direction) if !self.history.can_step(*direction) => return,
            _ => {}
        }
        if self.can_leave(&destination, window, cx) {
            self.proceed(destination, window, cx);
        }
    }

    fn proceed(&mut self, destination: Destination, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.history.current().clone();
        match destination {
            Destination::Visit(page) => self.history.visit(page),
            Destination::Travel(direction) => self.history.step(direction),
            Destination::Close => return window.remove_window(),
            Destination::Quit => return cx.quit(),
        }
        self.display(&previous, window, cx);
    }

    fn display(&mut self, previous: &Page, window: &mut Window, cx: &mut Context<Self>) {
        self.transition = Some(std::time::Instant::now());
        crate::spatial::prune(cx);
        let page = self.history.current();
        window.focus(&self.focus, cx);
        if !previous.same_panel(page) {
            // Strony ustawień i RGB nie kończą sesji programu samodzielnego.
            let standalone_id = self
                .host
                .home
                .is_none()
                .then_some(self.host.integrations[0].id);
            if previous.id == RGB {
                self.rgb = Some(self.view.clone());
            } else if Some(previous.id) == standalone_id {
                self.standalone = Some(self.view.clone());
            }
            let retained = if page.id == RGB {
                self.rgb.take()
            } else if Some(page.id) == standalone_id {
                self.standalone.take()
            } else {
                None
            };
            self.view = match retained {
                Some(view) => {
                    cx.set_global(crate::macro_page::Active(false));
                    cx.set_global(crate::devices::Selection(page.instance.clone()));
                    cx.set_global(RestoreSection(page.section));
                    cx.set_global(Only(None));
                    view
                }
                None => self.host.mount(page, cx),
            };
        } else if page.section != previous.section {
            cx.set_global(RestoreSection(page.section));
        }
        cx.notify();
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        Inventory::refresh(cx);
        if cx.has_global::<crate::OpenRgbPackage>() {
            crate::OpenRgbPackage::check(cx);
        }
        cx.set_global(Refresh);
        cx.refresh_windows();
        cx.notify();
    }

    fn shortcut(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if crate::bindings::recording(window, cx) {
            return;
        }
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        if modifiers.shift || modifiers.platform || modifiers.function {
            return;
        }
        let action = match (key.key.as_str(), modifiers.alt, modifiers.control) {
            ("left", true, false) | ("back", false, false) => Some(NavigationDirection::Back),
            ("right", true, false) | ("forward", false, false) => {
                Some(NavigationDirection::Forward)
            }
            ("f5", false, false) | ("r", false, true) => None,
            _ => return,
        };
        // Przechwytujemy przed edytorem, aby Alt+strzałka nie przesuwało sprzętu.
        cx.stop_propagation();
        window.prevent_default();
        if !event.is_held {
            if let Some(direction) = action {
                self.host.nav.travel(direction);
            } else {
                self.refresh(cx);
            }
        }
    }

    fn mouse_navigation(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "linux")]
        if event.button == MouseButton::Left
            && !window.is_maximized()
            && matches!(
                window.window_decorations(),
                gpui::Decorations::Client { .. }
            )
            && let Some(edge) = resize_edge(event.position, window.viewport_size())
        {
            window.start_window_resize(edge);
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if let MouseButton::Navigate(direction) = event.button
            && !crate::bindings::recording(window, cx)
        {
            self.host.nav.travel(direction);
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn history_buttons(&self, cx: &mut Context<Self>) -> gpui::Div {
        use NavigationDirection::{Back, Forward};
        row()
            .flex_none()
            .pl_2()
            .gap_1()
            .child(icon_button(
                "nav-back",
                Icon::Left,
                t!("hub.nav.back"),
                self.history.can_step(Back),
                cx,
                |shell, _| shell.host.nav.travel(Back),
            ))
            .child(icon_button(
                "nav-forward",
                Icon::Right,
                t!("hub.nav.forward"),
                self.history.can_step(Forward),
                cx,
                |shell, _| shell.host.nav.travel(Forward),
            ))
            .child(icon_button(
                "nav-refresh",
                Icon::Refresh,
                t!("hub.nav.refresh"),
                true,
                cx,
                |shell, cx| shell.refresh(cx),
            ))
    }

    fn device_switcher(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let page = self.history.current();
        let kind = page.device?;
        let devices: Vec<_> = cx.global::<Inventory>().devices(kind).cloned().collect();
        // Po odpięciu aktywnej sztuki nie zmieniaj celu poleceń samoczynnie.
        // Pokaż przycisk wyboru nawet wtedy, gdy pozostała już tylko jedna.
        if page.waiting_for().is_some()
            || devices.is_empty()
            || (devices.len() == 1
                && page.id == devices[0].entry.id
                && page.instance == devices[0].device.instance)
        {
            return None;
        }
        let mut bar = row().gap_2().flex_none().flex_wrap().px_6().pt_4();
        for (index, report) in devices.into_iter().enumerate() {
            let selected = page.id == report.entry.id && page.instance == report.device.instance;
            let name = report.device.name.clone();
            let click = move |view: &mut Self, _: &mut Context<Self>| view.host.nav.manage(&report);
            let id = format!("device-{index}");
            bar = bar.child(if selected {
                primary(id, kind.icon(), name, cx, click)
            } else {
                button_with(id, kind.icon(), name, true, cx, click)
            });
        }
        Some(bar)
    }

    /// Akumulatory na pasku okna. Kliknięcie otwiera stronę urządzenia.
    fn batteries(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let status = cx.try_global::<crate::status::Status>()?;
        if !status.preferences.title_bar {
            return None;
        }
        let all = crate::status::shown(cx);
        if all.is_empty() {
            return None;
        }
        let chips = all.into_iter().enumerate().map(|(n, shown)| {
            let percent = shown.battery.percent;
            let charging = shown.battery.charging == Some(true);
            let color = match percent {
                _ if charging => GOOD,
                0..=10 => DANGER,
                11..=20 => WARNING,
                _ => TEXT_DIM,
            };
            let tip = shown.text();
            row()
                .spatial_id(("battery", n), cx)
                .gap_1()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .text_color(rgb(color))
                .hover(|style| style.bg(rgb(RAISED)))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(report) = crate::status::report(&shown.key, cx) {
                        shell.host.nav.manage(&report);
                    }
                }))
                .tooltip(move |_, cx| tooltip(tip.clone().into(), cx))
                .child(icon(shown.kind.icon(), 14., color))
                .children(charging.then(|| icon(Icon::Bolt, 11., color)))
                .child(format!("{percent}%"))
        });
        Some(row().flex_none().mr_2().children(chips))
    }

    fn navigation(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut tabs = vec![(HUB, t!("hub.devices.title"), Icon::Grid, "")];
        for kind in DeviceKind::ALL {
            if self
                .host
                .integrations
                .iter()
                .any(|e| e.devices.contains(&kind))
            {
                tabs.push((
                    kind.id(),
                    kind.label(),
                    kind.icon(),
                    t!("hub.devices.group"),
                ));
            }
        }
        tabs.push((RGB, t!("studio.title"), Icon::Lamp, "NGineHub"));
        tabs.push((
            crate::game_profiles::PAGE,
            t!("game_profiles.title"),
            Icon::Gamepad,
            "NGineHub",
        ));
        tabs.push((
            crate::macro_page::PAGE,
            t!("binding_editor.macros"),
            Icon::Record,
            "NGineHub",
        ));
        tabs.push((SETTINGS, t!("hub.settings"), Icon::Gear, "NGineHub"));
        if let Some(entry) = sound::owner(self.host.integrations) {
            tabs.push((sound::PAGE, entry.name, entry.symbol(), t!("hub.title")));
        }
        tabs.push((
            crate::screens::PAGE,
            "ScreenNGine",
            Icon::Screen,
            t!("hub.title"),
        ));
        let (found, rest) = by_presence(self.host.integrations, cx);
        for entry in found {
            tabs.push((entry.id, entry.name, entry.symbol(), t!("hub.title")));
        }
        tabs.push((MORE, t!("hub.more.title"), Icon::Plus, t!("hub.title")));
        let page = self.history.current();
        let current = match page.device {
            Some(kind) => kind.id(),
            None if rest.iter().any(|entry| entry.id == page.id) => MORE,
            None => page.id,
        };
        main_sidebar(&tabs, current, cx, |view, id, _| {
            if let Some(kind) = DeviceKind::from_id(id) {
                view.host.nav.device(kind, None);
            } else {
                view.host.nav.show(id);
            }
        })
    }
}

// Nie każdy kompozytor Wayland rysuje obramowanie i uchwyty zmiany rozmiaru.
#[cfg(target_os = "linux")]
fn resize_edge(
    at: gpui::Point<gpui::Pixels>,
    size: gpui::Size<gpui::Pixels>,
) -> Option<gpui::ResizeEdge> {
    use gpui::ResizeEdge::*;
    let border = px(4.);
    let (left, right) = (at.x < border, at.x >= size.width - border);
    let (top, bottom) = (at.y < border, at.y >= size.height - border);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => TopLeft,
        (_, true, true, _) => TopRight,
        (true, _, _, true) => BottomLeft,
        (_, true, _, true) => BottomRight,
        (true, _, _, _) => Left,
        (_, true, _, _) => Right,
        (_, _, true, _) => Top,
        (_, _, _, true) => Bottom,
        _ => return None,
    })
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let client = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        );
        let shell = cx.weak_entity();
        let control = |area, symbol, id, danger: bool| {
            let shell = shell.clone();
            row()
                .id(id)
                .window_control_area(area)
                .when(cfg!(target_os = "linux"), |button| {
                    button.on_click(move |_, window, cx| match area {
                        WindowControlArea::Min => window.minimize_window(),
                        WindowControlArea::Max => window.zoom_window(),
                        WindowControlArea::Close => {
                            let _ = shell.update(cx, |shell, cx| {
                                shell.navigate(Destination::Close, window, cx)
                            });
                        }
                        WindowControlArea::Drag => (),
                    })
                })
                .occlude()
                .w(px(46.))
                .h_full()
                .justify_center()
                .hover(move |style| style.bg(rgb(if danger { 0xc42b1c } else { RAISED })))
                .child(icon(symbol, 14., TEXT_DIM))
        };
        let middle = if window.is_maximized() {
            Icon::Copy
        } else {
            Icon::Square
        };
        let hub = self.host.home.is_some();
        let has_sound = sound::owner(self.host.integrations).is_some();
        let id = self.history.current().id;
        let languages = Language::ALL.map(|lang| {
            let selected = lang == language();
            navigation_style(row().spatial_id(lang.code(), cx), selected)
                .h(px(27.))
                .text_xs()
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.error = set_language(lang).is_err();
                    Inventory::refresh(cx);
                    cx.refresh_windows();
                    cx.notify();
                }))
                .child(if selected {
                    lang.name().to_owned()
                } else {
                    lang.code().to_uppercase()
                })
        });
        let first = &self.host.integrations[0];
        let title = row()
            .flex_none()
            .h(px(42.))
            .bg(rgb(SIDEBAR))
            .child(self.history_buttons(cx))
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .when(cfg!(target_os = "linux") && client, |bar| {
                        bar.on_mouse_down(MouseButton::Left, |event, window, _| {
                            if event.click_count == 2 {
                                window.zoom_window();
                            } else {
                                window.start_window_move();
                            }
                        })
                        .on_mouse_down(
                            MouseButton::Right,
                            |event, window, _| {
                                window.show_window_menu(event.position);
                            },
                        )
                    })
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .px_4()
                    .when(hub, |bar| {
                        const LOGO: &str = include_str!("../../../docs/images/nginehub-logo.svg");
                        bar.child(
                            gpui::img(crate::artwork::vector(LOGO, 353., 88.))
                                .w(px(128.36))
                                .h(px(32.))
                                .flex_none(),
                        )
                    })
                    .when(!hub, |bar| {
                        bar.child(icon(first.symbol(), 26., first.accent)).child(
                            div()
                                .font_family(DISPLAY)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(first.name),
                        )
                    }),
            )
            .when(!hub && !first.devices.is_empty(), |bar| {
                bar.child(button_with(
                    "rgb",
                    Icon::Lamp,
                    t!("studio.title"),
                    id != RGB,
                    cx,
                    |view, _| view.host.nav.shared_rgb(),
                ))
                .children(has_sound.then(|| {
                    button_with(
                        "audio",
                        Icon::Volume,
                        "Audio",
                        id != sound::PAGE,
                        cx,
                        |view, _| view.host.nav.audio(),
                    )
                }))
            })
            .when(!hub, |bar| {
                bar.child(icon_button(
                    "settings",
                    Icon::Gear,
                    t!("hub.settings"),
                    id != SETTINGS,
                    cx,
                    |view, _| view.host.nav.settings(),
                ))
            })
            .children(self.batteries(cx))
            .children(languages)
            .child(div().w_3())
            .when(cfg!(windows) || client, |bar| {
                bar.child(control(WindowControlArea::Min, Icon::Minus, "min", false))
                    .child(control(WindowControlArea::Max, middle, "max", false))
                    .child(control(
                        WindowControlArea::Close,
                        Icon::Close,
                        "close",
                        true,
                    ))
            });
        // One short transition for deliberate navigation. No movement or
        // animation on telemetry, RGB frames or background scans.
        let opacity = if let Some(start) = self.transition {
            let t = (start.elapsed().as_secs_f32() / 0.115).min(1.);
            if t < 1. {
                window.request_animation_frame();
            } else {
                self.transition = None;
            }
            1. - 0.16 * (1. - t).powi(2)
        } else {
            1.
        };
        let body = &self.view;
        column()
            .size_full()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::shortcut))
            .capture_any_mouse_down(cx.listener(Self::mouse_navigation))
            .on_key_down(crate::spatial::key)
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .font_family(BODY_FONT)
            .text_sm()
            .child(title)
            .when(self.error, |v| {
                v.child(warning(ngine_core::t!("hub.language_error")))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(hub, |body| body.child(self.navigation(cx)))
                    .child(
                        column()
                            .min_w_0()
                            .flex_1()
                            .h_full()
                            .children(self.device_switcher(cx))
                            .child(
                                div()
                                    .min_h_0()
                                    .flex_1()
                                    .opacity(opacity)
                                    .child(body.clone()),
                            ),
                    ),
            )
    }
}
