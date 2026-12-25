//! Próba siły zwrotnej.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div};
use lifengine_core::{Command, ForceTest};

use crate::panel::Panel;
use crate::widgets::*;

const TESTS: [(ForceTest, &str, &str); 5] = [
    (ForceTest::Left, "force-left", "Pchnij w lewo"),
    (ForceTest::Right, "force-right", "Pchnij w prawo"),
    (ForceTest::Spring, "force-spring", "Sprężyna"),
    (ForceTest::Damper, "force-damper", "Tłumienie"),
    (ForceTest::Vibration, "force-vibration", "Wibracja"),
];
/// Poniżej tego kierownica nie ruszy z miejsca.
const LOWEST: f32 = 10.0;
/// Tyle samo wynosi granica w silniku.
const HIGHEST: f32 = 35.0;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let library = if panel.state.force_library {
        card(ngine_core::t!("life.force.in_game")).child(ngine_core::t!("life.force.library"))
    } else {
        card(ngine_core::t!("life.force.in_game"))
            .child(warning(ngine_core::t!("life.force.library_missing")))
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
            (f32::from(panel.power) - LOWEST) / (HIGHEST - LOWEST),
            format!("{}%", panel.power),
            ACCENT,
            panel,
            cx,
            |panel, value, _| {
                panel.power = (LOWEST + value * (HIGHEST - LOWEST)).round() as u8;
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
        .child(hint(ngine_core::t!("life.force.limit")))
        .children(
            panel
                .state
                .game
                .is_some()
                .then(|| hint(ngine_core::t!("life.force.game"))),
        )
}
