use super::*;
use crate::tray;
use gpui::QuitMode;
use ngine_core::{alerts::TrayStyle, badge::Badge};
use tray::{Action, Menu, Tray};

/// Ikony i tryb zamykania według ustawień.
pub(super) fn apply(cx: &mut App) {
    let batteries = shown(cx);
    let status = cx.global::<Status>();
    if !status.outside {
        return;
    }
    // The macro tray already provides Open, Settings and Quit plus Pause/Resume.
    let macros = crate::bindings::has_hub_tray(cx);
    let background = (status.preferences.background || status.module_host) && !macros;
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
    icon: Tray,
}

pub(super) struct Icons {
    _listener: tray::Listener,
    hub: Option<Tray>,
    batteries: Vec<Icon>,
}

const ID: &str = "hub";

impl Icons {
    fn new(nav: Navigation) -> Self {
        let listener = tray::listen(ID, move |action| match action {
            Action::Open => nav.home(),
            Action::Settings => nav.settings(),
            Action::Quit => nav.quit(),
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
            self.hub = Some(Tray::new(
                ID,
                Menu::Hub,
                "NGineHub",
                tray::Icon::active(Badge::Hub),
            )?);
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
            let picture = tray::Icon::Battery {
                percent: shown.battery.percent,
                charging,
                digits,
            };
            match old {
                Some(icon) => {
                    icon.icon.update(&look.3, picture)?;
                    icon.look = look;
                }
                None => self.batteries.push(Icon {
                    key: shown.key.clone(),
                    icon: Tray::new(ID, Menu::Hub, &look.3, picture)?,
                    look,
                }),
            }
        }
        Ok(())
    }
}
