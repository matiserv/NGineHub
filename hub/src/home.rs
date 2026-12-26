//! Ekran główny pokazuje zgłoszenia urządzeń bez uruchamiania ich obsługi.
#[cfg(windows)]
use crate::update::{self, Release, Status};
use gpui::{
    AnyElement, AnyView, App, Context, FontWeight, IntoElement, Render, Window, div, prelude::*,
    px, rgb,
};
use ngine_core::t;
use ngine_ui::{
    DeviceKind, Inventory, Navigation, OpenRgbPackage, Report, RgbSupport, artwork::thumbnail,
    widgets::*,
};

#[cfg(windows)]
enum Updates {
    Idle,
    Checking,
    Downloading,
    Result(Result<Status, update::Error>),
}

struct Home {
    nav: Navigation,
    #[cfg(windows)]
    update: Updates,
    expanded: Option<(u64, usize)>,
    save_failed: bool,
}

pub fn mount(nav: Navigation, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe_global::<OpenRgbPackage>(|_, cx| cx.notify())
            .detach();
        Home {
            nav,
            #[cfg(windows)]
            update: Updates::Idle,
            expanded: None,
            save_failed: false,
        }
    })
    .into()
}

impl Home {
    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(windows)]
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

    #[cfg(target_os = "linux")]
    fn footer(&self, _: &mut Context<Self>) -> AnyElement {
        row()
            .pt_4()
            .border_t_1()
            .border_color(rgb(LINE))
            .child(hint(concat!("NGineHub   /   v", env!("CARGO_PKG_VERSION"))))
            .into_any_element()
    }

    fn downloading(&self) -> bool {
        #[cfg(windows)]
        {
            matches!(self.update, Updates::Downloading)
        }
        #[cfg(target_os = "linux")]
        {
            false
        }
    }

    fn requirements(&self, report: &Report, cx: &mut Context<Self>) -> gpui::Div {
        let entry = report.entry;
        let mut info = column().gap_2().child(divider());
        let note = match entry.rgb {
            _ if entry.id == ngine_ui::extensions::ID => Some(t!("hub.sdk.intro")),
            Some(RgbSupport::Controller(_)) => None,
            Some(RgbSupport::Engine(_)) => Some(t!("hub.devices.engine")),
            _ => Some(t!("hub.devices.embedded")),
        };
        if let Some(note) = note {
            info = info.child(hint(note));
        }
        if report.device.kind == DeviceKind::Wheel {
            info = info.child(warning(t!("hub.devices.wheel")));
        }
        #[cfg(windows)]
        if report.device.kind == DeviceKind::Motherboard && entry.id != ngine_ui::extensions::ID {
            info = info.child(hint(if cx.global::<Inventory>().usb_rgb_board {
                t!("hub.devices.usb")
            } else {
                t!("hub.driver.optional")
            }));
        }
        if report.device.shared_rgb {
            let shortcuts = row().gap_2().flex_wrap();
            #[cfg(windows)]
            let mut shortcuts = shortcuts;
            if matches!(entry.rgb, Some(RgbSupport::Controller(_))) {
                match OpenRgbPackage::current(cx) {
                    // Światła łączą się same, więc nie ma o czym pisać.
                    OpenRgbPackage::Checking | OpenRgbPackage::Ready => {}
                    OpenRgbPackage::Preparing => {
                        info = info.child(hint(t!("hub.devices.preparing")))
                    }
                    #[cfg(target_os = "linux")]
                    _ => info = info.child(hint(t!("hub.linux.openrgb"))),
                    #[cfg(windows)]
                    state => {
                        info = info.child(if state == OpenRgbPackage::Failed {
                            warning(t!("hub.rgb.package"))
                        } else {
                            hint(t!("hub.rgb.download"))
                        });
                        shortcuts = shortcuts.child(button_with(
                            "prepare-rgb",
                            Icon::Download,
                            t!("hub.devices.prepare"),
                            true,
                            cx,
                            |_, cx| OpenRgbPackage::prepare(cx),
                        ));
                    }
                }
            }
            info = info.child(shortcuts.child(button_with(
                "shared-rgb",
                Icon::Lamp,
                t!("hub.desk.title"),
                true,
                cx,
                |home, _| home.nav.shared_rgb(),
            )));
        }
        if let Some(start) = entry.startup {
            if !start.available() {
                return info.child(warning(t!("hub.devices.missing_engine")));
            }
            let on = start.enabled();
            info = info.child(switch(
                "device-autostart",
                t!("hub.startup"),
                entry.name,
                on,
                cx,
                move |home, _| {
                    home.save_failed = start.set(!on).is_err();
                },
            ));
        }
        info.when(self.save_failed, |v| v.child(warning(t!("hub.save_error"))))
    }

    fn item(&self, index: usize, report: &Report, cx: &mut Context<Self>) -> AnyElement {
        let entry = report.entry;
        let kind = report.device.kind;
        let art = row()
            .w(px(94.))
            .h(px(70.))
            .flex_none()
            .justify_center()
            .child(thumbnail(entry, &report.device, 86., 62.));
        let details = column()
            .gap_1()
            .min_w_0()
            .flex_1()
            .child(
                row()
                    .gap_2()
                    .child(icon(kind.icon(), 15., TEXT_DIM))
                    .child(hint(kind.label())),
            )
            .child(
                div()
                    .text_size(px(17.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(report.device.name.clone()),
            )
            .child(hint(entry.name));
        let key = (cx.global::<Inventory>().generation, index);
        let expanded = self.expanded == Some(key);
        let selected = report.clone();
        let actions = row()
            .when(!expanded, |v| v.mt_auto())
            .gap_2()
            .justify_between()
            .flex_wrap()
            .child(button_with(
                format!("needs-{index}"),
                if expanded { Icon::Minus } else { Icon::Plus },
                t!("hub.devices.needs"),
                true,
                cx,
                move |home, _| {
                    home.save_failed = false;
                    home.expanded = (!expanded).then_some(key);
                },
            ))
            .child(button_with(
                format!("manage-{index}"),
                Icon::Right,
                t!("hub.devices.open"),
                !self.downloading(),
                cx,
                move |home, _| home.nav.manage(&selected),
            ));
        panel_box()
            .flex_1()
            .min_w_0()
            .gap_3()
            .p_4()
            .child(row().gap_4().child(art).child(details))
            .child(actions)
            .when(expanded, |v| v.child(self.requirements(report, cx)))
            .into_any_element()
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inventory = cx.global::<Inventory>().clone();
        let head = heading(t!("hub.devices.title"), t!("hub.devices.intro")).child(button_with(
            "scan",
            Icon::Undo,
            t!("hub.rgb.refresh"),
            !inventory.scanning,
            cx,
            |_, cx| {
                Inventory::refresh(cx);
                OpenRgbPackage::check(cx);
            },
        ));
        let mut page = panel_page().child(head);
        if inventory.reports.is_empty() {
            page = page.child(panel_box().child(hint(
                if !inventory.scanned || inventory.scanning {
                    t!("hub.rgb.read")
                } else {
                    t!("hub.devices.empty")
                },
            )));
        }
        let count = if window.viewport_size().width > px(1470.) {
            3
        } else {
            2
        };
        for (row_index, items) in inventory.reports.chunks(count).enumerate() {
            let expanded = self.expanded.is_some_and(|(generation, index)| {
                generation == inventory.generation && index / count == row_index
            });
            let mut line = div().flex().gap_4().when(expanded, |v| v.items_start());
            for (i, report) in items.iter().enumerate() {
                line = line.child(self.item(row_index * count + i, report, cx));
            }
            for _ in items.len()..count {
                line = line.child(div().flex_1());
            }
            page = page.child(line);
        }
        let content = page.child(self.footer(cx)).w_full().max_w(px(1440.));
        device_page("catalog", div().flex().justify_center().child(content))
    }
}
