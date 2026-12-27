//! Odczyty słuchawek, mikrofonu i stacji.
use crate::{panel::Content, widgets::*};
use gpui::{IntoElement, ParentElement, Styled, div, px};

pub trait Host {
    fn status(&self) -> Status;
}

pub struct Status {
    pub wired: bool,
    pub station: Option<Station>,
    pub headset: Option<Headset>,
}

pub struct Headset {
    pub connected: bool,
    pub level: Option<u8>,
    pub charging: bool,
    pub muted: Option<bool>,
    pub dial: Option<(u8, u8)>,
}

pub struct Station {
    pub connected: bool,
    pub charging: bool,
    pub level: Option<u8>,
    pub spare: Option<u8>,
    pub mic_muted: bool,
}

pub fn page(panel: &impl Host) -> Content {
    let Status {
        wired,
        station,
        headset,
    } = panel.status();
    let note = if wired || station.is_some() || headset.is_some() {
        ngine_core::t!("steel.headset.state_info")
    } else {
        ngine_core::t!("steel.headset.connect")
    };
    Content::new(
        column()
            .gap_4()
            .child(heading(ngine_core::t!("steel.panel.headphones"), note))
            .children(station.map(station_status))
            .children(headset.and_then(other_status)),
    )
}

fn figure(name: &'static str, value: String) -> impl IntoElement {
    column()
        .flex_1()
        .min_w(px(144.0))
        .gap_1()
        .child(hint(name))
        .child(div().font_family(DISPLAY).text_size(px(20.0)).child(value))
}

/// Zestaw widocznych wskaźników zależy od danych przesłanych przez urządzenie.
fn other_status(headset: Headset) -> Option<gpui::Div> {
    let battery = headset.level.map(|level| {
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
    (!figures.is_empty())
        .then(|| panel_box().child(div().flex().flex_wrap().gap_4().children(figures)))
}

fn microphone(muted: bool) -> String {
    if muted {
        ngine_core::t!("steel.headset.muted").into()
    } else {
        ngine_core::t!("steel.headset.enabled").into()
    }
}

/// Zapasowa bateria w stacji i wyciszenie, których nie ma wśród ustawień.
fn station_status(station: Station) -> gpui::Div {
    let headset = match (station.connected, station.level, station.charging) {
        (false, ..) => ngine_core::t!("steel.headset.off").to_owned(),
        (_, None, _) => "—".into(),
        (_, Some(level), true) => ngine_core::t!("steel.headset.level_charging"),
        (_, Some(level), false) => format!("{level}%"),
    };
    panel_box().child(
        div()
            .flex()
            .flex_wrap()
            .gap_4()
            .child(figure(
                ngine_core::t!("steel.headset.main_battery"),
                headset,
            ))
            .child(figure(
                ngine_core::t!("steel.headset.spare"),
                station
                    .spare
                    .map_or_else(|| "—".into(), |n| format!("{n}%")),
            ))
            .child(figure(
                ngine_core::t!("steel.headset.mic"),
                microphone(station.mic_muted),
            )),
    )
}
