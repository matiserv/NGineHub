//! A single read-only panel for offline screenshots. Do not start the host:
//! it normally subscribes to hardware changes and enumerates USB devices.
use super::PanelView;
use crate::widgets::{BACKGROUND, BODY_FONT, TEXT, column, device_page, panel_page};
use gpui::{
    App, Bounds, Context, QuitMode, Render, TitlebarOptions, Window, WindowBounds, WindowOptions,
    prelude::*, px, rgb, size,
};
use std::process::ExitCode;

pub enum View {
    Page(PanelView),
    Editor(PanelView),
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let body = match self {
            Self::Page(view) => view.0.clone().into_any_element(),
            Self::Editor(view) => {
                device_page("preview", panel_page().child(view.0.clone())).into_any_element()
            }
        };
        column()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .font_family(BODY_FONT)
            .text_sm()
            // Ignore edit commands, file pickers and clipboard actions.
            .capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .capture_key_down(|_, _, cx| cx.stop_propagation())
            .child(body)
    }
}

pub fn run(build: impl FnOnce(&mut App) -> View + 'static) -> ExitCode {
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            crate::spatial::init(cx);
            cx.set_global(crate::host::Preview);
            cx.set_global(crate::host::HubMode);
            cx.set_global(crate::Inventory::default());
            let mut initial = size(px(1200.), px(780.));
            if let Some(screen) = cx.primary_display() {
                let available = screen.bounds().size;
                initial.width = initial.width.min(available.width);
                initial.height = initial
                    .height
                    .min((available.height - px(64.)).max(px(480.)));
            }
            let bounds = Bounds::centered(None, initial, cx);
            let options = WindowOptions {
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("NGineHub".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let opened = cx.open_window(options, move |_, cx| {
                let view = build(cx);
                cx.new(|_| view)
            });
            cx.spawn(async move |cx| {
                if opened.await.is_err() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    ExitCode::SUCCESS
}
