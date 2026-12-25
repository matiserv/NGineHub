//! Wszystkie programy tworzą ten sam typ okna. Integracje dostarczają
//! wyłącznie zawartość, bez własnej pętli zdarzeń i przycisków systemowych.
use crate::{instance, widgets::*};
use gpui::{
    AnyView, App, Bounds, Context, FontWeight, IntoElement, QuitMode, Render, TitlebarOptions,
    Window, WindowBounds, WindowControlArea, WindowHandle, WindowOptions, div, prelude::*, px, rgb,
    size,
};
use ngine_core::i18n::{Language, language, set_language};
use std::process::ExitCode;

type Home = fn(&'static [Integration], Navigation, &mut App) -> AnyView;

pub struct Integration {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    pub description: fn() -> &'static str,
    pub icon: Icon,
    pub accent: u32,
    pub mount: fn(Option<&str>, Navigation, &mut App) -> AnyView,
    /// Dla integracji z własnym zasobnikiem zamiast osobnego silnika.
    pub background: Option<fn(Navigation, &mut App)>,
    pub isolated: fn() -> bool,
}

enum Request {
    Layout(bool),
    Show(&'static str),
    Quit,
}

#[derive(Clone)]
pub struct Navigation(async_channel::Sender<Request>);

impl Navigation {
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
    pub fn quit(&self) {
        let _ = self.0.try_send(Request::Quit);
    }
}

const HUB: &str = "nginehub";

#[derive(Clone)]
struct Host {
    nav: Navigation,
    integrations: &'static [Integration],
    home: Option<Home>,
}

impl Host {
    fn find(&self, id: &str) -> Option<&'static Integration> {
        self.integrations.iter().find(|entry| entry.id == id)
    }

    fn view(&self, id: &str, tab: Option<&str>, cx: &mut App) -> AnyView {
        if let Some(entry) = self.find(id) {
            (entry.mount)(tab, self.nav.clone(), cx)
        } else {
            self.home.expect("missing home")(self.integrations, self.nav.clone(), cx)
        }
    }
}

pub fn standalone(entry: &'static Integration) -> ExitCode {
    run(std::slice::from_ref(entry), None)
}

pub fn run(integrations: &'static [Integration], home: Option<Home>) -> ExitCode {
    let first = &integrations[0];
    let id = if home.is_some() { HUB } else { first.id };
    let isolated = home.is_none() && (first.isolated)();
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
            if home.is_none()
                && let Some(start) = first.background
            {
                start(nav.clone(), cx);
                active.push(first.id);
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
                    let target = match request {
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
                        && !active.contains(&target)
                    {
                        // Kliknięcie ikony silnika w zasobniku wraca do tego
                        // samego okna, nawet po powrocie na stronę integracji.
                        if !instance::claim(target, nav.clone()).unwrap_or(false) {
                            continue;
                        }
                        if let Some(start) = entry.background {
                            cx.update(|cx| start(nav.clone(), cx));
                        }
                        active.push(target);
                    }
                    if let Some(handle) = window
                        && handle
                            .update(cx, |shell, window, cx| {
                                if target != shell.id {
                                    shell.view = host.view(target, None, cx);
                                    shell.id = target;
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
                            let tab = tab.take();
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
                                let view = host.view(target, tab.as_deref(), cx);
                                cx.new(|_| Shell {
                                    host,
                                    view,
                                    editor: None,
                                    id: target,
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
    error: bool,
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
        let current = self.host.find(self.id);
        let back = self.host.home.is_some() && current.is_some() && self.editor.is_none();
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
        let (name, symbol, color) = current.map_or(("NGineHub", Icon::Grid, ACCENT), |e| {
            (e.name, e.icon, e.accent)
        });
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
                        .on_click(cx.listener(|shell, _, _, _| shell.host.nav.show(HUB)))
                        .child(icon(Icon::Left, 16., TEXT_DIM))
                        .child("NGineHub"),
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
            .when(self.editor.is_none(), |bar| {
                bar.child(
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
                    .flex_1()
                    .min_h_0()
                    .child(self.editor.as_ref().unwrap_or(&self.view).clone()),
            )
    }
}
