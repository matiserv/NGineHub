//! Próba siły zwrotnej.

use crate::driving::Command;
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};
use ngine_core::driving::ForceTest;

use crate::driving::Advice;
use crate::driving::{Cx, Panel};
use crate::widgets::*;

const TESTS: [(ForceTest, &str, &str); 5] = [
    (ForceTest::Left, "force-left", "Pchnij w lewo"),
    (ForceTest::Right, "force-right", "Pchnij w prawo"),
    (ForceTest::Spring, "force-spring", "Sprężyna"),
    (ForceTest::Damper, "force-damper", "Tłumienie"),
    (ForceTest::Vibration, "force-vibration", "Wibracja"),
];
pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let library = if panel.state.force_library {
        card(ngine_core::t!("life.force.in_game")).child(panel.advice(Advice::ForceLibrary))
    } else {
        card(ngine_core::t!("life.force.in_game"))
            .child(warning(panel.advice(Advice::MissingLibrary)))
    };
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("life.force.title"),
            ngine_core::t!("life.force.help"),
        ))
        .child(library)
        .child(test(panel, cx))
        .into_any_element()
}

fn test(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let (low, high) = panel.source.force_limits;
    let (low, width) = (f32::from(low), f32::from(high.saturating_sub(low)));
    let ready = panel.state.wheel.is_live() && panel.state.game.is_none();
    let buttons: Vec<_> = TESTS
        .into_iter()
        .map(|(test, id, name)| {
            button(
                id,
                ngine_core::i18n::label(name),
                ready,
                cx,
                move |panel, _| {
                    panel.send(Command::Force(test, panel.power));
                },
            )
        })
        .collect();
    card(ngine_core::t!("life.force.test"))
        .child(warning(ngine_core::t!("life.force.warning")))
        .child(slider(
            "force-power",
            ngine_core::t!("life.force.power"),
            (f32::from(panel.power) - low) / width.max(1.),
            format!("{}%", panel.power),
            ACCENT,
            panel,
            cx,
            move |panel, value, _| {
                panel.power = (low + value * width).round() as u8;
            },
        ))
        .child(div().flex().flex_wrap().gap_2().children(buttons))
        .child(div().flex().child(button(
            "force-stop",
            ngine_core::t!("life.force.stop"),
            true,
            cx,
            |panel, _| panel.send(Command::StopForce),
        )))
        .child(hint(panel.advice(Advice::ForceLimits)))
        .children(
            panel
                .state
                .game
                .is_some()
                .then(|| hint(ngine_core::t!("life.force.game"))),
        )
}
