//! Dashboard uses the last completed inventory without starting device services.
mod dashboard;
#[cfg(windows)]
use crate::update::{self, Release, Status};
use crate::{DeviceItem, device_items, spatial::Spatial};
use crate::{
    DeviceKind, Inventory, Navigation, OpenRgbPackage, Report, RgbSupport, artwork::thumbnail,
    widgets::*,
};
pub(crate) use dashboard::{dirty, discard};
use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, Render, Window, div, prelude::*, px, rgb,
};
use ngine_core::t;

#[cfg(windows)]
pub(crate) struct PendingUpdate(pub Release);
#[cfg(windows)]
impl gpui::Global for PendingUpdate {}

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
    isolated: bool,
    dashboard: dashboard::Dashboard,
    expanded: Option<(u64, usize, usize)>,
    save_failed: bool,
}

pub fn mount(nav: Navigation, cx: &mut App) -> crate::panel::PanelView {
    mount_with(nav, cx, |_| {})
}

/// The isolated screenshot harness supplies its own readings in memory.
#[cfg(debug_assertions)]
pub fn preview_dashboard(
    nav: Navigation,
    cx: &mut App,
    edit: bool,
    sample: Option<(
        ngine_core::telemetry::Snapshot,
        ngine_core::desk::SyncProfile,
        ngine_core::layout::Layout,
    )>,
) -> crate::panel::PanelView {
    mount_with(nav, cx, move |board| board.preview_dashboard(edit, sample))
}

fn mount_with(
    nav: Navigation,
    cx: &mut App,
    prepare: impl FnOnce(&mut dashboard::Dashboard),
) -> crate::panel::PanelView {
    crate::panel::PanelView::new(cx.new(|cx| {
        cx.observe_global::<OpenRgbPackage>(|_, cx| cx.notify())
            .detach();
        let isolated = cx.has_global::<crate::host::Preview>();
        let mut dashboard = dashboard::Dashboard::new(isolated, cx);
        if isolated {
            prepare(&mut dashboard);
        }
        Home {
            nav,
            #[cfg(windows)]
            update: Updates::Idle,
            isolated,
            dashboard,
            expanded: None,
            save_failed: false,
        }
    }))
}

impl Home {
    #[cfg(windows)]
    fn check(&mut self, cx: &mut Context<Self>) {
        if self.isolated {
            self.update = Updates::Result(Ok(Status::Empty));
            return;
        }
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
        if self.isolated || !matches!(self.update, Updates::Result(Ok(Status::Available(_)))) {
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
            _ if entry.id == crate::extensions::ID => Some(t!("hub.sdk.intro")),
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
        if report.device.kind == DeviceKind::Motherboard && entry.id != crate::extensions::ID {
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
                t!("studio.title"),
                true,
                cx,
                |home, _| home.nav.shared_rgb(),
            )));
        }
        if cfg!(windows) && !self.isolated {
            if entry
                .startup
                .is_some_and(|start| !start.available() && !start.enabled())
            {
                return info.child(warning(t!("hub.devices.missing_engine")));
            }
            let on = crate::login::enabled(entry, cx);
            info = info.child(switch(
                "device-autostart",
                t!("hub.startup"),
                entry.name,
                on,
                cx,
                move |home, cx| {
                    let entries = cx.global::<crate::login::Registry>().0;
                    home.save_failed = !crate::login::set(entry, entries, !on, cx);
                },
            ));
        }
        info.when(self.save_failed, |v| v.child(warning(t!("hub.save_error"))))
    }

    fn item(
        &self,
        slot: usize,
        index: usize,
        item: &DeviceItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let report = &item.report;
        let key = (cx.global::<Inventory>().generation, slot, index);
        let expanded = self.expanded == Some(key);
        let enabled = item.connected && !self.downloading();
        let state = if !item.connected {
            t!("hub.devices.offline")
        } else if item.detection_only {
            t!("hub.devices.detected")
        } else {
            t!("hub.devices.found")
        };
        let colour = if !item.connected {
            WARNING
        } else if item.detection_only {
            TEXT_DIM
        } else {
            GOOD
        };
        let status = row()
            .gap_1p5()
            .child(div().rounded_full().size(px(6.)).bg(rgb(colour)))
            .child(hint(state).text_color(rgb(colour)))
            .when(item.connected && item.rgb(), |v| {
                v.child(icon(Icon::Lamp, 15., ACCENT)).child(hint("RGB"))
            })
            .children(battery_indicator(item.battery(cx)));
        let art = row()
            .flex_none()
            .justify_center()
            .w(px(100.))
            .h(px(86.))
            .rounded_lg()
            .bg(rgb(BACKGROUND))
            .child(thumbnail(report.entry, &report.device, 88., 70.));
        let copy = column()
            .min_w_0()
            .flex_1()
            .gap_1()
            .child(hint(item.description()))
            .child(
                div()
                    .font_family(DISPLAY)
                    .text_size(px(19.))
                    .line_height(px(23.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(item.name.clone()),
            )
            .child(status.flex_wrap());
        let target = report.clone();
        let tip = format!("{} · {}", t!("hub.devices.open"), item.name);
        let open = row()
            .enabled_id(format!("manage-{slot}-{index}"), enabled, cx)
            .rounded_lg()
            .p_2()
            .gap_3()
            .when(enabled, |v| {
                v.cursor_pointer()
                    .hover(|s| s.bg(rgb(RAISED)))
                    .tooltip(move |_, cx| tooltip(tip.clone().into(), cx))
                    .on_click(cx.listener(move |home, _, _, _| home.nav.manage(&target)))
            })
            .child(art)
            .child(copy)
            .when(enabled, |v| v.child(icon(Icon::Right, 21., ACCENT)));
        let actions = row()
            .px_2()
            .gap_2()
            .justify_between()
            .flex_wrap()
            .child(
                row()
                    .gap_2()
                    .child(icon(report.entry.symbol(), 17., report.entry.accent))
                    .child(hint(report.entry.name)),
            )
            .child(button_with(
                format!("needs-{slot}-{index}"),
                if expanded { Icon::Minus } else { Icon::Info },
                t!("hub.devices.needs"),
                true,
                cx,
                move |home, _| {
                    home.save_failed = false;
                    home.expanded = (!expanded).then_some(key);
                },
            ));
        panel_box()
            .flex_1()
            .min_w_0()
            .p_2()
            .pb_3()
            .gap_2()
            .child(open)
            .child(divider())
            .child(actions)
            .when(expanded, |v| v.child(self.requirements(report, cx).px_2()))
            .into_any_element()
    }
}
