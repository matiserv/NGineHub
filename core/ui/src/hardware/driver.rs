//! Instalacja PawnIO jest odrębną operacją z własną zgodą i monitem UAC.
//! Nie ma ścieżki z automatycznego wykrywania do uruchomienia instalatora.
use super::{Family, Hardware};
use crate::{DeviceKind, Integration, Inventory, device_panel::Editor, sync::Services, widgets::*};
use gpui::{App, AppContext, Context, FocusHandle, IntoElement, Render, Window, prelude::*};
use ngine_core::{layout::Element, openrgb::pawnio, t};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Driver {
    Optional,
    Confirm,
    Installing,
    Installed,
    Cancelled,
    Failed,
}

impl Driver {
    fn new() -> Self {
        if pawnio::installed() {
            Self::Installed
        } else {
            Self::Optional
        }
    }
    fn confirming(self) -> bool {
        self == Self::Confirm
    }
    fn cancel(&mut self) {
        *self = Self::Optional;
    }
}

/// Starsze płyty GIGABYTE mają światła na magistrali systemowej. Płyty z
/// kontrolerem USB i te, które OpenRGB już widzi, nie potrzebują sterownika.
pub(super) fn needed(
    integration: &Integration,
    hardware: Hardware,
    category: Option<&str>,
    cx: &App,
) -> bool {
    let shown = category.is_none_or(|id| id == DeviceKind::Motherboard.id());
    if hardware.family != Family::Gigabyte || !shown {
        return false;
    }
    let Some(inventory) = cx.try_global::<Inventory>() else {
        return false;
    };
    let board = inventory
        .devices(DeviceKind::Motherboard)
        .any(|report| report.entry.id == integration.id);
    let visible = cx
        .try_global::<Services>()
        .and_then(|services| services.sessions.roster(hardware.family))
        .is_some_and(|roster| {
            let mut devices = roster.devices.iter();
            devices.any(|device| device.part == Element::Motherboard)
        });
    board && !inventory.usb_rgb_board && !visible
}

pub(super) fn editor(cx: &mut App) -> Editor {
    Editor {
        id: "pawnio",
        title: "PawnIO",
        icon: Icon::Bolt,
        kinds: &[],
        joins: None,
        group: None,
        view: crate::panel::PanelView::new(cx.new(|cx| Panel {
            driver: Driver::new(),
            focus: cx.focus_handle(),
        })),
    }
}

struct Panel {
    driver: Driver,
    focus: FocusHandle,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = if self.driver.confirming() {
            self.consent(cx)
        } else {
            self.options(cx)
        };
        column()
            .child(view)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|panel, event: &gpui::KeyDownEvent, _, cx| {
                if panel.driver.confirming() && event.keystroke.key == "escape" {
                    panel.driver.cancel();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
    }
}

impl Panel {
    fn options(&self, cx: &mut Context<Self>) -> gpui::Div {
        let options = card("PawnIO · SMBus");
        match self.driver {
            Driver::Installed => return options.child(hint(t!("hub.driver.installed"))),
            Driver::Installing => return options.child(hint(t!("hub.driver.installing"))),
            _ => {}
        }
        options
            .child(hint(t!("hub.driver.optional")))
            .when(self.driver == Driver::Failed, |view| {
                view.child(warning(t!("hub.driver.error")))
            })
            .when(self.driver == Driver::Cancelled, |view| {
                view.child(hint(t!("hub.driver.cancelled")))
            })
            .child(row().child(button(
                "driver-info",
                t!("hub.driver.details"),
                true,
                cx,
                |panel, _| panel.driver = Driver::Confirm,
            )))
    }

    /// Osobna zgoda z opisem ryzyka. Dopiero jej przycisk uruchamia instalator.
    fn consent(&self, cx: &mut Context<Self>) -> gpui::Div {
        let terms = row()
            .gap_3()
            .child(button("site", "pawnio.eu", true, cx, |_, cx| {
                cx.open_url("https://pawnio.eu/")
            }))
            .child(button(
                "license",
                t!("hub.driver.license"),
                true,
                cx,
                |_, cx| cx.open_url("https://github.com/namazso/PawnIO#license"),
            ));
        let actions = row()
            .gap_3()
            .justify_end()
            .child(button(
                "decline",
                t!("hub.driver.decline"),
                true,
                cx,
                |panel, _| panel.driver.cancel(),
            ))
            .child(primary(
                "consent",
                Icon::Download,
                t!("hub.driver.consent"),
                cx,
                Self::install_driver,
            ));
        card(t!("hub.driver.title"))
            .child("PawnIO 2.2.0  ·  namazso.eu")
            .child(hint(t!("hub.driver.access")))
            .child(hint(t!("hub.driver.uac")))
            .child(warning(t!("hub.driver.risk")))
            .child(terms)
            .child(divider())
            .child(actions)
    }

    fn install_driver(&mut self, cx: &mut Context<Self>) {
        if !self.driver.confirming() {
            return;
        }
        self.driver = Driver::Installing;
        cx.spawn(async move |panel, cx| {
            let result = cx
                .background_spawn(async {
                    if pawnio::installed() {
                        return Driver::Installed;
                    }
                    let Ok(result) = std::thread::spawn(pawnio::install_after_consent).join()
                    else {
                        return Driver::Failed;
                    };
                    match result {
                        Ok(()) if pawnio::installed() => Driver::Installed,
                        Err(message) if message == pawnio::CANCELLED => Driver::Cancelled,
                        _ => Driver::Failed,
                    }
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.driver = result;
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_requires_the_confirmation_dialog() {
        for state in [
            Driver::Optional,
            Driver::Cancelled,
            Driver::Installed,
            Driver::Installing,
            Driver::Failed,
        ] {
            assert!(!state.confirming());
        }
        let mut state = Driver::Confirm;
        state.cancel();
        assert!(!state.confirming());
        assert!(state == Driver::Optional);
    }
}
