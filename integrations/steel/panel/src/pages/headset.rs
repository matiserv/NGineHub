//! Słuchawki: stan i światła. Ustawienia są na wspólnych kartach.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px};
use steelngine_core::family::HeadsetState;
use steelngine_core::lamps;
use steelngine_core::nova::{self, NovaState};

use super::{lighting, untested};
use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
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
    let lights = lights(panel, cx);
    let note = match (nova.is_some() || headset.is_some(), &lights) {
        (true, _) => ngine_core::t!("steel.headset.state_info"),
        (_, Some(_)) => ngine_core::t!("steel.headset.lighting_only"),
        _ => ngine_core::t!("steel.headset.connect"),
    };
    let models = [nova.map(|n| n.model), headset.map(|h| h.model)];
    column()
        .gap_4()
        .child(heading(ngine_core::t!("steel.panel.headphones"), note))
        .children(
            models
                .map(|model| untested(model.filter(|pid| *pid != 0)))
                .into_iter()
                .flatten(),
        )
        .children(panel.cards())
        .children(nova.filter(|n| !nova::is_wired(n.model)).map(nova_status))
        .children(headset.and_then(other_status))
        .children(lights)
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
    let battery = headset.battery.map(|level| {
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

/// Światła na słuchawkach, jeśli ten model je ma.
fn lights(panel: &Panel, cx: &mut Cx) -> Option<AnyElement> {
    let model = panel
        .state
        .headset_lamp
        .and_then(lamps::find)
        .filter(|m| m.is_headset() && panel.shows_headset(m.pid))?;
    Some(
        card(ngine_core::t!("steel.headset.lights", model.name))
            .children(untested(Some(model.pid).filter(|pid| {
                !panel
                    .state
                    .headset
                    .as_ref()
                    .is_some_and(|h| h.model == *pid)
            })))
            .child(lighting::editor(
                "headset-light",
                lighting::Target::Still,
                &panel.config.headset_lamp.lighting,
                panel,
                cx,
                |c| Some(&mut c.headset_lamp.lighting),
            ))
            .child(hint(ngine_core::t!("steel.headset.static_only")))
            .into_any_element(),
    )
}

/// Zapasowa bateria w stacji i wyciszenie, których nie ma wśród ustawień.
fn nova_status(nova: &NovaState) -> gpui::Div {
    let level = nova.battery_percent();
    let headset = if !nova.connected {
        ngine_core::t!("steel.headset.off").to_owned()
    } else if nova.charging {
        ngine_core::t!("steel.headset.level_charging")
    } else {
        format!("{level}%")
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
                format!("{}%", nova.spare_percent()),
            ))
            .child(figure(
                ngine_core::t!("steel.headset.mic"),
                microphone(nova.mic_muted),
            )),
    )
}
