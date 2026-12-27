//! Stan słuchawek. Ustawienia i światła ma wspólna strona.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px};
use steelngine_core::family::HeadsetState;
use steelngine_core::nova::{self, NovaState};

use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel) -> AnyElement {
    let nova = panel
        .state
        .nova
        .as_ref()
        .filter(|n| panel.shows_headset(n.model));
    let headset = panel
        .state
        .headset
        .as_ref()
        .filter(|h| panel.shows_headset(h.model));
    let note = if nova.is_some() || headset.is_some() {
        ngine_core::t!("steel.headset.state_info")
    } else {
        ngine_core::t!("steel.headset.connect")
    };
    column()
        .gap_4()
        .child(heading(ngine_core::t!("steel.panel.headphones"), note))
        .children(nova.filter(|n| !nova::is_wired(n.model)).map(nova_status))
        .children(headset.and_then(other_status))
        .into_any_element()
}

fn figure(name: &'static str, value: String) -> impl IntoElement {
    column()
        .flex_1()
        .gap_1()
        .child(hint(name))
        .child(div().font_family(DISPLAY).text_size(px(20.0)).child(value))
}

/// Słuchawki spoza rodziny Nova Pro mówią o sobie różnie dużo.
fn other_status(headset: &HeadsetState) -> Option<gpui::Div> {
    let battery = headset.battery_level().map(|level| {
        let text = match (headset.connected, headset.charging) {
            (false, _) => ngine_core::t!("steel.headset.off").into(),
            (_, true) => ngine_core::t!("steel.headset.level_charging"),
            _ => format!("{level}%"),
        };
        figure(ngine_core::t!("steel.headset.battery"), text)
    });
    let microphone = headset
        .muted
        .map(|muted| figure(ngine_core::t!("steel.headset.mic"), microphone(muted)));
    let dial = headset.dial.map(|(game, chat)| {
        figure(
            ngine_core::t!("steel.headset.dial"),
            ngine_core::t!("steel.headset.mix"),
        )
    });
    let figures: Vec<_> = [battery, microphone, dial].into_iter().flatten().collect();
    (!figures.is_empty()).then(|| panel_box().child(div().flex().gap_4().children(figures)))
}

fn microphone(muted: bool) -> String {
    if muted {
        ngine_core::t!("steel.headset.muted").into()
    } else {
        ngine_core::t!("steel.headset.enabled").into()
    }
}

/// Zapasowa bateria w stacji i wyciszenie, których nie ma wśród ustawień.
fn nova_status(nova: &NovaState) -> gpui::Div {
    let headset = match (nova.connected, nova.battery_level(), nova.charging) {
        (false, ..) => ngine_core::t!("steel.headset.off").to_owned(),
        (_, None, _) => "—".into(),
        (_, Some(level), true) => ngine_core::t!("steel.headset.level_charging"),
        (_, Some(level), false) => format!("{level}%"),
    };
    panel_box().child(
        div()
            .flex()
            .gap_4()
            .child(figure(
                ngine_core::t!("steel.headset.main_battery"),
                headset,
            ))
            .child(figure(
                ngine_core::t!("steel.headset.spare"),
                nova.spare_level()
                    .map_or_else(|| "—".into(), |n| format!("{n}%")),
            ))
            .child(figure(
                ngine_core::t!("steel.headset.mic"),
                microphone(nova.mic_muted),
            )),
    )
}
