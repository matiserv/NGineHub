//! Wszystkie programy tworzą ten sam typ okna. Integracje dostarczają
//! wyłącznie zawartość, bez własnej pętli zdarzeń i przycisków systemowych.
use crate::{DeviceKind, Inventory};
use crate::{instance, preferences, sync, widgets::*};
use gpui::{
    AnyView, App, Bounds, Context, FontWeight, IntoElement, QuitMode, Render, TitlebarOptions,
    Window, WindowBounds, WindowControlArea, WindowHandle, WindowOptions, div, prelude::*, px, rgb,
    size,
};
use ngine_core::i18n::{Language, language, set_language};
use ngine_core::{desk::SyncProfile, t};
use std::process::ExitCode;

type Home = fn(Navigation, &mut App) -> AnyView;

/// Strona, którą integracja udostępnia bezpośrednio w nawigacji huba.
/// Identyfikator jest też argumentem przekazanym przy montowaniu widoku.
pub struct Feature {
    pub id: &'static str,
    pub title: fn() -> &'static str,
    pub icon: Icon,
}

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
    pub features: &'static [Feature],
}

enum Request {
    Device(DeviceKind, Option<&'static str>, Option<String>),
    Sync,
    Layout(bool),
    Show(&'static str),
    Quit,
}

#[derive(Clone)]
pub struct Navigation(async_channel::Sender<Request>);

impl Navigation {
    pub fn device(&self, kind: DeviceKind, provider: Option<&'static str>) {
        let _ = self.0.try_send(Request::Device(kind, provider, None));
    }
    pub fn manage(&self, report: &crate::Report) {
        let _ = self.0.try_send(Request::Device(
            report.device.kind,
            Some(report.entry.id),
            report.device.instance.clone(),
        ));
    }
    pub fn show(&self, id: &'static str) {
        let _ = self.0.try_send(Request::Show(id));
    }
    /// Edytor jest częścią wspólnego okna. Pozostawiamy otwarty panel
    /// w pamięci, aby zachować jego stan i połączenie z urządzeniem.
    pub fn edit_layout(&self) {
        let _ = self.0.try_send(Request::Layout(true));
    }
    pub(crate) fn close_layout(&self) {
        let _ = self.0.try_send(Request::Layout(false));
    }
    pub fn shared_rgb(&self) {
        self.show(RGB);
    }
    pub fn settings(&self) {
        self.show(SETTINGS);
    }
    pub(crate) fn apply_rgb(&self) {
        let _ = self.0.try_send(Request::Sync);
    }
    pub fn quit(&self) {
        let _ = self.0.try_send(Request::Quit);
    }
}

const HUB: &str = "nginehub";
const RGB: &str = "hub-rgb";
const SETTINGS: &str = "hub-settings";
const LAYOUT: &str = "hub-layout";

pub fn in_hub(cx: &App) -> bool {
    cx.has_global::<HubMode>()
}
pub(crate) struct HubMode;
impl gpui::Global for HubMode {}

#[derive(Clone)]
struct Host {
    nav: Navigation,
    integrations: &'static [Integration],
    home: Option<Home>,
}

impl Host {
    fn find(&self, id: &str) -> Option<&'static Integration> {
        self.integrations
            .iter()
            .find(|entry| entry.id == id || entry.features.iter().any(|page| page.id == id))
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
        } else if let Some(entry) = self.find(id) {
            let section = if id != entry.id { Some(id) } else { tab };
            (entry.mount)(section, self.nav.clone(), cx)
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
    let argument = std::env::args().nth(1);
    if matches!(argument.as_deref(), Some("--quit" | "--zakoncz")) {
        return if instance::quit(id) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let (tx, rx) = async_channel::unbounded();
    let nav = Navigation(tx);
    if !isolated {
        match instance::claim(id, nav.clone()) {
            Ok(true) => {}
            Ok(false) => return ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{id}: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    let host = Host {
        nav: nav.clone(),
        integrations,
        home,
    };
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            let mut active = Vec::new();
            if home.is_some() {
                cx.set_global(HubMode);
            }
            Inventory::monitor(integrations, cx);
            cx.set_global(sync::Services::default());
            if home.is_none()
                && let Some(start) = first.background
            {
                start(nav.clone(), cx);
                active.push(first.id);
            }
            if home.is_some() && SyncProfile::load().is_ok_and(|p| p.enabled) {
                nav.apply_rgb();
            }
            if argument.as_deref() != Some("--tray") || active.is_empty() {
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
                    let target = match request {
                        Request::Device(kind, explicit, key) => {
                            device = Some(kind);
                            let mut provider = explicit;
                            instance = key;
                            if explicit.is_none() {
                                cx.update(|cx| {
                                    if let Some(report) =
                                        cx.global::<Inventory>().devices(kind).next()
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
                                if profile.enabled && home.is_some() {
                                    for entry in integrations {
                                        if let Some(sync::RgbSupport::Embedded) = entry.rgb
                                            && !active.contains(&entry.id)
                                            && (isolated
                                                || instance::claim_background(
                                                    entry.id,
                                                    nav.clone(),
                                                )
                                                .unwrap_or(false))
                                            && let Some(start) = entry.background
                                        {
                                            start(nav.clone(), cx);
                                            active.push(entry.id);
                                        }
                                    }
                                }
                                cx.global::<sync::Services>().apply(integrations, profile);
                            });
                            continue;
                        }
                        Request::Quit => return cx.update(|cx| cx.quit()),
                        Request::Show(target) => target,
                        Request::Layout(open) => {
                            if let Some(window) = window {
                                let _ = window.update(cx, |shell, window, cx| {
                                    if open && shell.editor.is_none() {
                                        shell.editor = Some(crate::studio::mount(
                                            shell.host.nav.clone(),
                                            window,
                                            cx,
                                        ));
                                    } else if !open {
                                        shell.editor = None;
                                    }
                                    cx.notify();
                                });
                            }
                            continue;
                        }
                    };
                    if home.is_some()
                        && let Some(entry) = host.find(target)
                        && !active.contains(&entry.id)
                    {
                        // Kliknięcie ikony silnika w zasobniku wraca do tego
                        // samego okna, nawet po powrocie na stronę integracji.
                        if !isolated && !instance::claim(entry.id, nav.clone()).unwrap_or(false) {
                            continue;
                        }
                        if let Some(start) = entry.background {
                            cx.update(|cx| start(nav.clone(), cx));
                        }
                        active.push(entry.id);
                    }
                    if let Some(handle) = window
                        && handle
                            .update(cx, |shell, window, cx| {
                                if shell.editor.take().is_some() {
                                    cx.notify();
                                }
                                if target != shell.id
                                    || shell.device != device
                                    || shell.instance != instance
                                {
                                    shell.instance = instance.clone();
                                    cx.set_global(crate::devices::Selection(instance.clone()));
                                    shell.view = host.view(target, device.map(DeviceKind::id), cx);
                                    shell.id = target;
                                    shell.device = device;
                                    cx.notify();
                                }
                                window.activate_window();
                            })
                            .is_ok()
                    {
                        continue;
                    }
                    let opened = cx
                        .update(|cx| {
                            let host = host.clone();
                            let tab = device
                                .map(|kind| kind.id().to_owned())
                                .or_else(|| tab.take());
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
                                if !isolated {
                                    window.activate_window();
                                }
                                cx.set_global(crate::devices::Selection(instance.clone()));
                                let view = host.view(target, tab.as_deref(), cx);
                                cx.new(|_| Shell {
                                    host,
                                    view,
                                    editor: None,
                                    id: target,
                                    device,
                                    instance,
                                    error: false,
                                })
                            })
                        })
                        .await;
                    match opened {
                        Ok(handle) => window = Some(handle),
                        Err(error) => {
                            eprintln!("GPUI: {error}");
                            return cx.update(|cx| cx.quit());
                        }
                    }
                }
            })
            .detach();
        });
    ExitCode::SUCCESS
}

struct Shell {
    host: Host,
    view: AnyView,
    editor: Option<AnyView>,
    id: &'static str,
    device: Option<DeviceKind>,
    instance: Option<String>,
    error: bool,
}

/// Nie uruchamiamy losowej integracji, jeśli żaden sterownik nie rozpoznał sprzętu.
struct ChooseDevice {
    entries: &'static [Integration],
    nav: Navigation,
    kind: DeviceKind,
}

impl Render for ChooseDevice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inventory = cx.global::<Inventory>();
        if inventory.devices(self.kind).next().is_some() {
            return div()
                .id("choose")
                .child(panel_page().child(heading(self.kind.label(), t!("hub.devices.intro"))));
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
        div()
            .id("choose")
            .size_full()
            .overflow_y_scroll()
            .child(content)
    }
}

impl Shell {
    fn device_switcher(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let kind = self.device?;
        let devices: Vec<_> = cx.global::<Inventory>().devices(kind).cloned().collect();
        // Po odpięciu aktywnej sztuki nie zmieniaj celu poleceń samoczynnie.
        // Pokaż przycisk wyboru nawet wtedy, gdy pozostała już tylko jedna.
        if self.editor.is_some()
            || devices.is_empty()
            || (devices.len() == 1
                && self.id == devices[0].entry.id
                && self.instance == devices[0].device.instance)
        {
            return None;
        }
        let mut bar = row().gap_2().flex_none().flex_wrap().px_6().pt_4();
        for (index, report) in devices.into_iter().enumerate() {
            let selected = self.id == report.entry.id && self.instance == report.device.instance;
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
        tabs.push((RGB, t!("hub.desk.title"), Icon::Lamp, "NGineHub"));
        tabs.push((LAYOUT, t!("layout.open"), Icon::Frame, "NGineHub"));
        for page in self
            .host
            .integrations
            .iter()
            .flat_map(|entry| entry.features)
        {
            tabs.push((page.id, (page.title)(), page.icon, "NGineHub"));
        }
        tabs.push((SETTINGS, t!("hub.settings"), Icon::Gear, "NGineHub"));
        for entry in self.host.integrations {
            tabs.push((entry.id, entry.name, entry.icon, t!("hub.title")));
        }
        let current = self.device.map(DeviceKind::id).unwrap_or(self.id);
        main_sidebar(&tabs, current, cx, |view, id, _| {
            if id == LAYOUT {
                view.host.nav.edit_layout();
            } else if let Some(kind) = DeviceKind::from_id(id) {
                view.host.nav.device(kind, None);
            } else {
                view.host.nav.show(id);
            }
        })
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let control = |area, symbol, id, danger: bool| {
            row()
                .id(id)
                .window_control_area(area)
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
        let back = !hub && matches!(self.id, SETTINGS | RGB) && self.editor.is_none();
        let languages = Language::ALL.map(|lang| {
            let selected = lang == language();
            row()
                .id(lang.code())
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .text_color(rgb(if selected { TEXT } else { TEXT_DIM }))
                .when(selected, |v| v.bg(rgb(RAISED)))
                .hover(|v| v.bg(rgb(TRACK)))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.error = set_language(lang).is_err();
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
        let (name, symbol, color) = if hub {
            ("NGineHub", Icon::Grid, ACCENT)
        } else {
            (first.name, first.icon, first.accent)
        };
        let title = row()
            .flex_none()
            .h(px(42.))
            .bg(rgb(SIDEBAR))
            .when(back, |bar| {
                bar.child(
                    row()
                        .id("home")
                        .cursor_pointer()
                        .gap_1()
                        .pl_3()
                        .pr_2()
                        .h_full()
                        .hover(|v| v.bg(rgb(RAISED)))
                        .on_click(cx.listener(|shell, _, _, _| shell.host.nav.show(first.id)))
                        .child(icon(Icon::Left, 16., TEXT_DIM))
                        .child(t!("layout.back")),
                )
            })
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .px_4()
                    .child(icon(symbol, 18., color))
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    ),
            )
            .when(!hub && self.editor.is_none(), |bar| {
                bar.child(button_with(
                    "rgb",
                    Icon::Lamp,
                    t!("hub.desk.title"),
                    self.id != RGB,
                    cx,
                    |view, _| view.host.nav.shared_rgb(),
                ))
                .child(icon_button(
                    "settings",
                    Icon::Gear,
                    t!("hub.settings"),
                    self.id != SETTINGS,
                    cx,
                    |view, _| view.host.nav.settings(),
                ))
                .child(
                    row()
                        .id("open-layout")
                        .gap_2()
                        .px_3()
                        .py_1()
                        .mr_2()
                        .rounded_md()
                        .text_xs()
                        .text_color(rgb(TEXT))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(RAISED)))
                        .on_click(cx.listener(|shell, _, _, _| shell.host.nav.edit_layout()))
                        .child(icon(Icon::Frame, 15., ACCENT))
                        .child(ngine_core::t!("layout.open")),
                )
            })
            .children(languages)
            .child(div().w_3())
            .child(control(WindowControlArea::Min, Icon::Minus, "min", false))
            .child(control(WindowControlArea::Max, middle, "max", false))
            .child(control(
                WindowControlArea::Close,
                Icon::Close,
                "close",
                true,
            ));
        column()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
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
                    .when(hub && self.editor.is_none(), |body| {
                        body.child(self.navigation(cx))
                    })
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
                                    .child(self.editor.as_ref().unwrap_or(&self.view).clone()),
                            ),
                    ),
            )
    }
}
