//! Wspólne menu dla panelu samodzielnego i huba z aktywnymi profilami.
use super::{Runtime, refresh};
use crate::{Navigation, tray};
use gpui::{App, QuitMode};
use ngine_core::{badge::Badge, t};
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuItem, PredefinedMenuItem},
};

struct MenuState {
    _icon: TrayIcon,
    _listener: tray::Listener,
}
impl gpui::Global for MenuState {}

fn start(
    name: &'static str,
    id: &'static str,
    badge: Badge,
    nav: Navigation,
    cx: &mut App,
) -> anyhow::Result<()> {
    let menu = Menu::new();
    let open = MenuItem::with_id("bindings/open", t!("profiles.open", name), true, None);
    let pause = MenuItem::with_id("bindings/pause", t!("profiles.pause"), true, None);
    let resume = MenuItem::with_id("bindings/resume", t!("profiles.resume"), true, None);
    let quit = MenuItem::with_id("bindings/quit", t!("profiles.quit", name), true, None);
    menu.append(&open)?;
    if crate::in_hub(cx) {
        menu.append(&MenuItem::with_id(
            "bindings/settings",
            t!("hub.settings"),
            true,
            None,
        ))?;
    }
    menu.append_items(&[&pause, &resume, &PredefinedMenuItem::separator(), &quit])?;
    let (tx, rx) = async_channel::unbounded();
    let listener = tray::listen("bindings", move |action| {
        let _ = tx.try_send(action.to_owned());
    });
    let icon = TrayIconBuilder::new()
        .with_id("bindings")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(name)
        .with_icon(tray::icon(badge, true, false)?)
        .build()?;
    cx.set_global(MenuState {
        _icon: icon,
        _listener: listener,
    });
    cx.set_quit_mode(QuitMode::Explicit);
    cx.spawn(async move |cx| {
        while let Ok(command) = rx.recv().await {
            match command.as_str() {
                "open" => nav.show(id),
                "settings" => nav.settings(),
                "quit" => nav.quit(),
                "pause" => cx.update(|cx| {
                    let runtime = cx.global_mut::<Runtime>();
                    runtime.paused = true;
                    runtime.pending_resume = false;
                    runtime.service = None;
                    runtime.general = None;
                    cx.refresh_windows();
                }),
                "resume" => cx.update(|cx| {
                    refresh(cx, true);
                    cx.refresh_windows();
                }),
                _ => {}
            }
        }
    })
    .detach();
    Ok(())
}

pub(super) fn present(cx: &App) -> bool {
    cx.has_global::<MenuState>()
}

pub(super) fn hub(cx: &mut App) {
    if !crate::in_hub(cx) {
        return;
    }
    let runtime = cx.global::<Runtime>();
    let needed = runtime.general.is_some() || runtime.service.is_some() || runtime.paused;
    if needed == present(cx) {
        return;
    }
    if needed {
        let nav = cx.global::<Navigation>().clone();
        if let Err(e) = start("NGineHub", "nginehub", Badge::Hub, nav, cx) {
            ngine_core::trace::error("tray", e);
        }
    } else {
        cx.remove_global::<MenuState>();
    }
    crate::status::refresh_tray(cx);
}

pub fn background(entry: &'static crate::Integration, badge: Badge, nav: Navigation, cx: &mut App) {
    if !cx.has_global::<MenuState>() && start(entry.name, entry.id, badge, nav.clone(), cx).is_err()
    {
        nav.show(entry.id);
    }
}
