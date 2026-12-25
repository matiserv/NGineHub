//! Ekran główny pokazuje zgłoszenia urządzeń bez uruchamiania ich obsługi.
use crate::update::{self, Release, Status};
use gpui::{
    AnyElement, AnyView, App, Context, FontWeight, IntoElement, Render, Window, div, prelude::*,
    px, rgb,
};
use ngine_core::{layout::Layout, t};
use ngine_ui::{
    DeviceKind, Inventory, Navigation, Report, RgbSupport, device_art::device, widgets::*,
};

enum Updates {
    Idle,
    Checking,
    Downloading,
    Result(Result<Status, update::Error>),
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Package {
    #[default]
    Idle,
    Preparing,
    Ready,
    Failed,
}

struct Home {
    nav: Navigation,
    update: Updates,
    package: Package,
    expanded: Option<(u64, usize)>,
    save_failed: bool,
}

pub fn mount(nav: Navigation, cx: &mut App) -> AnyView {
    cx.new(|_| Home {
        nav,
        update: Updates::Idle,
        package: Package::default(),
        expanded: None,
        save_failed: false,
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

    fn prepare_package(&mut self, cx: &mut Context<Self>) {
        if self.package == Package::Preparing {
            return;
        }
        self.package = Package::Preparing;
        cx.spawn(async move |home, cx| {
            let result = cx
                .background_spawn(async { ngine_core::openrgb::prepare_package() })
                .await;
            let _ = home.update(cx, |home, cx| {
                home.package = if result.is_ok() {
                    Package::Ready
                } else {
                    Package::Failed
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn requirements(&self, report: &Report, cx: &mut Context<Self>) -> gpui::Div {
        let entry = report.entry;
        let mut info = column().gap_2().child(divider());
        let note = match entry.rgb {
            Some(RgbSupport::Controller(_)) => t!("hub.rgb.automatic"),
            Some(RgbSupport::External) => t!("hub.sdk.intro"),
            Some(RgbSupport::Engine(_)) => t!("hub.devices.engine"),
            _ => t!("hub.devices.embedded"),
        };
        info = info.child(hint(note));
        if report.device.kind == DeviceKind::Wheel {
            info = info.child(warning(t!("hub.devices.wheel")));
        }
        if report.device.kind == DeviceKind::Motherboard
            && !matches!(entry.rgb, Some(RgbSupport::External))
        {
            info = info.child(hint(if cx.global::<Inventory>().usb_rgb_board {
                t!("hub.devices.usb")
            } else {
                t!("hub.driver.optional")
            }));
        }
        if report.device.shared_rgb {
            let mut shortcuts = row().gap_2().flex_wrap();
            if matches!(entry.rgb, Some(RgbSupport::Controller(_))) {
                match self.package {
                    Package::Preparing => info = info.child(hint(t!("hub.devices.preparing"))),
                    Package::Ready => {
                        info = info.child(hint(t!("hub.devices.ready")).text_color(rgb(GOOD)))
                    }
                    state => {
                        if state == Package::Failed {
                            info = info.child(warning(t!("hub.rgb.package")));
                        }
                        shortcuts = shortcuts.child(button_with(
                            "prepare-rgb",
                            Icon::Download,
                            t!("hub.devices.prepare"),
                            true,
                            cx,
                            Self::prepare_package,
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
        let placement = Layout::default().get(kind.art());
        let scale = (86. / placement.width).min(62. / placement.height);
        let art = row()
            .w(px(94.))
            .h(px(70.))
            .flex_none()
            .justify_center()
            .child(device(
                kind.art(),
                placement.width * scale,
                placement.height * scale,
                entry.accent,
            ));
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
                !matches!(self.update, Updates::Downloading),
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
            |_, cx| Inventory::refresh(cx),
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
