//! Instalacja PawnIO jest odrębną operacją z własną zgodą i monitem UAC.
//! Nie ma ścieżki z automatycznego wykrywania do uruchomienia instalatora.
use super::Panel;
use crate::widgets::*;
use gpui::{Context, div, prelude::*, px};
use ngine_core::{openrgb::pawnio, t};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Driver {
    Optional,
    Confirm,
    Installing,
    Installed,
    Cancelled,
    Failed,
}

impl Driver {
    pub fn new() -> Self {
        if pawnio::installed() {
            Self::Installed
        } else {
            Self::Optional
        }
    }
    pub fn busy(self) -> bool {
        matches!(self, Self::Confirm | Self::Installing)
    }
    pub fn confirming(self) -> bool {
        self == Self::Confirm
    }
    pub fn cancel(&mut self) {
        *self = Self::Optional;
    }
}

impl Panel {
    pub(super) fn driver_options(&self, cx: &mut Context<Self>) -> gpui::Div {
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
                !self.busy(),
                cx,
                |panel, _| panel.driver = Driver::Confirm,
            )))
    }

    pub(super) fn driver_dialog(&self, cx: &mut Context<Self>) -> gpui::Div {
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
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(faded(0, 0.68))
            .flex()
            .justify_center()
            .items_center()
            .p_4()
            .child(
                card(t!("hub.driver.title"))
                    .w(px(620.))
                    .max_h_full()
                    .id("consent-dialog")
                    .overflow_y_scroll()
                    .child("PawnIO 2.2.0  ·  namazso.eu")
                    .child(hint(t!("hub.driver.access")))
                    .child(hint(t!("hub.driver.uac")))
                    .child(warning(t!("hub.driver.risk")))
                    .child(terms)
                    .child(divider())
                    .child(actions),
            )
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
        assert!(!state.busy());
    }
}
