//! Ustawienia samego programu.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};
use lifengine_core::Command;

use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let autostart = panel.state.autostart;
    let wheel = panel.wheels.any();
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("life.program.title"),
            ngine_core::t!("life.program.help"),
        ))
        .child(
            card(ngine_core::t!("life.program.engine"))
                .child(hint(ngine_core::t!("life.program.engine_hint")))
                .child(switch(
                    "autostart",
                    ngine_core::t!("life.program.autostart"),
                    ngine_core::t!("life.program.autostart_hint"),
                    autostart,
                    cx,
                    move |panel, _| panel.send(Command::Autostart(!autostart)),
                ))
                .children(wheel.then(|| hint(ngine_core::t!("life.wheel.autostart_hint"))))
                .child(div().flex().child(button(
                    "quit",
                    ngine_core::t!("life.program.stop"),
                    true,
                    cx,
                    |panel, _| {
                        panel.send(Command::Quit);
                    },
                ))),
        )
        .children(hub(panel, cx))
        .into_any_element()
}

fn hub(panel: &Panel, cx: &mut Cx) -> Option<gpui::Div> {
    let on = panel.state.hub_autostart?;
    Some(
        card("G HUB")
            .child(switch(
                "hub-autostart",
                ngine_core::t!("life.program.hub_start"),
                ngine_core::t!("life.program.hub_hint"),
                on,
                cx,
                move |panel, _| panel.send(Command::HubAutostart(!on)),
            ))
            .child(hint(ngine_core::t!("life.program.hub_keep")))
            .children(
                panel
                    .wheels
                    .any()
                    .then(|| hint(ngine_core::t!("life.wheel.hub_keep"))),
            ),
    )
}
