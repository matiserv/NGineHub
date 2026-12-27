//! Ustawienia samego programu.

use crate::driving::Command;
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};

use crate::driving::Advice;
use crate::driving::{Cx, Panel};
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let wheel = panel.wheels.any();
    column()
        .gap_4()
        .child(heading(
            panel.source.integration.name,
            ngine_core::t!("life.program.help"),
        ))
        .child(
            card(ngine_core::t!("life.program.engine"))
                .child(hint(ngine_core::t!("life.program.engine_hint")))
                .children(wheel.then(|| hint(panel.advice(Advice::WheelStartup))))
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
        card(panel.source.software)
            .child(switch(
                "hub-autostart",
                panel.advice(Advice::Startup),
                panel.advice(Advice::StartupConflict),
                on,
                cx,
                move |panel, _| panel.send(Command::HubAutostart(!on)),
            ))
            .child(hint(panel.advice(Advice::FirmwareUpdates)))
            .children(
                panel
                    .wheels
                    .any()
                    .then(|| hint(panel.advice(Advice::Drivers))),
            ),
    )
}
