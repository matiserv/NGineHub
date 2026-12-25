//! Katalog jest statyczny. Otwieranie huba nie uruchamia skanowania HID,
//! procesów dostawców ani połączeń z GitHubem.
use std::time::Instant;

use crate::update::{self, Release, Status};
use gpui::{
    AnyElement, AnyView, App, Context, FontWeight, IntoElement, Render, Window, div, prelude::*,
    px, rgb,
};
use ngine_core::{desk, layout::LayoutCache, t};
use ngine_ui::{Integration, Navigation, widgets::*};

enum Updates {
    Idle,
    Checking,
    Downloading,
    Result(Result<Status, update::Error>),
}

struct Home {
    entries: &'static [Integration],
    nav: Navigation,
    update: Updates,
    preview: Option<Instant>,
    layout: LayoutCache,
}

pub fn mount(entries: &'static [Integration], nav: Navigation, cx: &mut App) -> AnyView {
    cx.new(|_| Home {
        entries,
        nav,
        update: Updates::Idle,
        preview: None,
        layout: LayoutCache::default(),
    })
    .into()
}

impl Home {
    fn check(&mut self, cx: &mut Context<Self>) {
        self.update = Updates::Checking;
        cx.spawn(async move |home, cx| {
            let result = cx.background_spawn(async { update::check() }).await;
            let _ = home.update(cx, |home, cx| {
                home.update = Updates::Result(result);
                cx.notify();
            });
        })
        .detach();
    }

    fn install(&mut self, release: Release, cx: &mut Context<Self>) {
        if !matches!(self.update, Updates::Result(Ok(Status::Available(_)))) {
            return;
        }
        self.update = Updates::Downloading;
        cx.spawn(async move |home, cx| {
            match cx
                .background_spawn(async move { update::install(&release) })
                .await
            {
                Ok(()) => cx.update(|cx| cx.quit()),
                Err(error) => {
                    let _ = home.update(cx, |home, cx| {
                        home.update = Updates::Result(Err(error));
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let version = concat!("NGineHub   /   v", env!("CARGO_PKG_VERSION"));
        let mut footer = row()
            .gap_4()
            .pt_4()
            .border_t_1()
            .border_color(rgb(LINE))
            .child(hint(version))
            .child(div().flex_1());
        let status = match &self.update {
            Updates::Idle => "",
            Updates::Checking => t!("hub.update.checking"),
            Updates::Downloading => t!("hub.update.busy"),
            Updates::Result(Ok(Status::Current)) => t!("hub.update.current"),
            Updates::Result(Ok(Status::Empty)) => t!("hub.update.empty"),
            Updates::Result(Err(update::Error::Verification)) => t!("hub.update.unsafe"),
            Updates::Result(Err(update::Error::Other)) => t!("hub.update.error"),
            Updates::Result(Ok(Status::Available(release))) => {
                let release = release.clone();
                return footer
                    .child(hint(t!("hub.update.available", release.version)))
                    .child(primary(
                        "install",
                        Icon::Download,
                        t!("hub.update.install"),
                        cx,
                        move |home, cx| home.install(release.clone(), cx),
                    ))
                    .into_any_element();
            }
        };
        if !status.is_empty() {
            footer = footer.child(hint(status));
        }
        let busy = matches!(self.update, Updates::Checking | Updates::Downloading);
        footer
            .child(button_with(
                "check",
                Icon::Download,
                t!("hub.update.check"),
                !busy,
                cx,
                Self::check,
            ))
            .into_any_element()
    }

    fn integration(&self, entry: &'static Integration, cx: &mut Context<Self>) -> AnyElement {
        let color = entry.accent;
        let mark = row()
            .justify_center()
            .size(px(44.))
            .rounded_lg()
            .bg(faded(color, 0.13))
            .child(icon(entry.icon, 24., color));
        let header = row()
            .gap_3()
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .text_color(rgb(TEXT_DIM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.))
                    .child(entry.vendor),
            )
            .child(icon(Icon::Right, 20., TEXT_DIM));
        panel_box()
            .id(entry.id)
            .flex_1()
            .min_w_0()
            .gap_4()
            .p_6()
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(0x1d2025)).border_color(faded(color, 0.7)))
            .on_click(cx.listener(move |home, _, _, _| {
                if !matches!(home.update, Updates::Downloading) {
                    home.nav.show(entry.id);
                }
            }))
            .child(header)
            .child(
                column()
                    .gap_1()
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .text_size(px(25.))
                            .child(entry.name),
                    )
                    .child(
                        div()
                            .text_color(rgb(TEXT_DIM))
                            .line_height(px(20.))
                            .child((entry.description)()),
                    ),
            )
            .into_any_element()
    }

    fn demo(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let age = self.preview.map(|time| time.elapsed().as_secs_f32());
        let preview = ngine_ui::studio::overview(self.layout.current(), 2.2, age);
        column()
            .flex_1()
            .min_w_0()
            .rounded_xl()
            .p_6()
            .gap_3()
            .bg(rgb(0x121417))
            .child(
                row()
                    .justify_between()
                    .child(card_title(t!("hub.desk.title")))
                    .child(icon(Icon::Motion, 19., ACCENT)),
            )
            .child(hint(desk::hint()))
            .child(row().justify_center().child(preview))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(button_with(
                        "edit-layout",
                        Icon::Frame,
                        t!("layout.open"),
                        true,
                        cx,
                        |home, _| home.nav.edit_layout(),
                    ))
                    .child(button_with(
                        "preview",
                        Icon::Play,
                        t!("hub.desk.demo"),
                        true,
                        cx,
                        |home, _| {
                            home.preview = Some(Instant::now());
                        },
                    )),
            )
            .into_any_element()
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(start) = self.preview {
            if start.elapsed().as_secs_f32() <= desk::RIPPLE_LIFETIME {
                window.request_animation_frame();
            } else {
                self.preview = None;
            }
        }
        let mut cards: Vec<_> = self
            .entries
            .iter()
            .map(|item| self.integration(item, cx))
            .collect();
        cards.push(self.demo(cx));
        let mut cards = cards.into_iter().peekable();
        let mut grid = column().gap_4();
        while cards.peek().is_some() {
            let mut line = div().flex().gap_4();
            for _ in 0..3 {
                line = match cards.next() {
                    Some(tile) => line.child(tile),
                    None => line.child(div().flex_1()),
                };
            }
            grid = grid.child(line);
        }
        let layout = column()
            .w_full()
            .max_w(px(1250.))
            .p_8()
            .gap_6()
            .child(
                column()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(32.))
                            .font_family(DISPLAY)
                            .child(t!("hub.title")),
                    )
                    .child(div().text_color(rgb(TEXT_DIM)).child(t!("hub.subtitle"))),
            )
            .child(grid)
            .child(self.footer(cx));
        div()
            .id("catalog")
            .size_full()
            .overflow_y_scroll()
            .child(div().flex().justify_center().child(layout))
    }
}
