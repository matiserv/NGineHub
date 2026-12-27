use super::*;
use crate::tray;
use gpui::QuitMode;
use ngine_core::{
    alerts::TrayStyle,
    badge::{self, Badge},
};
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuItem, PredefinedMenuItem},
};

/// Ikony i tryb zamykania według ustawień.
pub(super) fn apply(cx: &mut App) {
    let batteries = shown(cx);
    let status = cx.global::<Status>();
    if !status.outside {
        return;
    }
    // The macro tray already provides Open, Settings and Quit plus Pause/Resume.
    let macros = crate::bindings::has_hub_tray(cx);
    let background = status.preferences.background && !macros;
    let style = status.preferences.tray;
    let nav = cx.global::<Navigation>().clone();
    let status = cx.global_mut::<Status>();
    let drawn = if background || style != TrayStyle::Off {
        let icons = status.icons.get_or_insert_with(|| Icons::new(nav.clone()));
        icons.update(background, style, &batteries)
    } else {
        status.icons = None;
        Ok(())
    };
    if let Err(error) = &drawn {
        ngine_core::trace::error("tray", error);
    }
    if macros || (background && drawn.is_ok()) {
        cx.set_quit_mode(QuitMode::Explicit);
        return;
    }
    // Program bez ikony i bez okna byłby niewidoczny.
    if !crate::host::has_resident(cx) {
        cx.set_quit_mode(QuitMode::LastWindowClosed);
    }
    if background && cx.windows().is_empty() {
        nav.home();
    }
}

/// Ikona baterii i to, co pokazuje, żeby nie rysować jej bez zmiany.
struct Icon {
    key: String,
    look: (TrayStyle, u8, bool, String),
    icon: TrayIcon,
}

pub(super) struct Icons {
    _listener: tray::Listener,
    hub: Option<TrayIcon>,
    batteries: Vec<Icon>,
}

const ID: &str = "hub";

fn build(tip: &str, picture: tray_icon::Icon) -> anyhow::Result<TrayIcon> {
    let item =
        |action: &str, text: &str| MenuItem::with_id(format!("{ID}/{action}"), text, true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &item("open", t!("alerts.tray.open")),
        &item("settings", t!("hub.settings")),
        &PredefinedMenuItem::separator(),
        &item("quit", t!("alerts.tray.quit")),
    ])?;
    Ok(TrayIconBuilder::new()
        .with_id(ID)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(picture)
        .with_tooltip(tip)
        .build()?)
}

impl Icons {
    fn new(nav: Navigation) -> Self {
        let listener = tray::listen(ID, move |action| match action {
            "open" => nav.home(),
            "settings" => nav.settings(),
            "quit" => nav.quit(),
            _ => {}
        });
        Self {
            _listener: listener,
            hub: None,
            batteries: Vec::new(),
        }
    }

    fn update(&mut self, hub: bool, style: TrayStyle, all: &[Shown]) -> anyhow::Result<()> {
        if !hub {
            self.hub = None;
        } else if self.hub.is_none() {
            let picture = tray::icon(Badge::Hub, true, false)?;
            self.hub = Some(build("NGineHub", picture)?);
        }
        let all = if style == TrayStyle::Off { &[] } else { all };
        self.batteries
            .retain(|icon| all.iter().any(|shown| shown.key == icon.key));
        for shown in all {
            let charging = shown.battery.charging == Some(true);
            let look = (style, shown.battery.percent, charging, shown.text());
            let old = self.batteries.iter_mut().find(|icon| icon.key == shown.key);
            if old.as_ref().is_some_and(|icon| icon.look == look) {
                continue;
            }
            let digits = style == TrayStyle::Percent;
            let picture = tray::picture(|size| {
                badge::battery(size, shown.battery.percent, charging, digits)
            })?;
            match old {
                Some(icon) => {
                    icon.icon.set_icon(Some(picture))?;
                    icon.icon.set_tooltip(Some(&look.3))?;
                    icon.look = look;
                }
                None => self.batteries.push(Icon {
                    key: shown.key.clone(),
                    icon: build(&look.3, picture)?,
                    look,
                }),
            }
        }
        Ok(())
    }
}
