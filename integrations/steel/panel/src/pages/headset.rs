//! Słuchawki: stacja Nova Pro albo inny model Arctis.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use steelngine_core::headsets::{self, Control, HeadsetState, Kind};
use steelngine_core::lamps;
use steelngine_core::nova::{self, MINUTES, NovaSetting, NovaState};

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
    if nova.is_some() || headset.is_some() {
        return column()
            .gap_4()
            .children(nova.map(|n| nova_page(panel, n, cx)))
            .children(headset.map(|h| other_page(panel, h, cx)))
            .children(lights(panel, cx))
            .into_any_element();
    }
    let lights = lights(panel, cx);
    let note = match &lights {
        Some(_) => ngine_core::t!("steel.headset.lighting_only"),
        None => ngine_core::t!("steel.headset.connect"),
    };
    column()
        .gap_4()
        .child(heading(ngine_core::t!("steel.panel.headphones"), note))
        .children(lights)
        .into_any_element()
}

fn nova_page(panel: &Panel, nova: &NovaState, cx: &mut Cx) -> AnyElement {
    let name = nova::name(nova.model).unwrap_or("Arctis Nova Pro");
    let wired = nova::is_wired(nova.model);
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("steel.panel.headphones"),
            ngine_core::t!("steel.headset.settings"),
        ))
        .children(untested((nova.model != 0).then_some(nova.model)))
        .children((!wired).then(|| status(nova)))
        .child(
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap_4()
                        .child(sound(panel, nova, cx))
                        .children((!wired).then(|| bluetooth(nova, cx))),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(station(panel, nova, wired, cx)),
                ),
        )
        .into_any_element()
}

fn figure(name: &'static str, value: String) -> impl IntoElement {
    column()
        .flex_1()
        .gap_1()
        .child(hint(name))
        .child(div().font_family(DISPLAY).text_size(px(20.0)).child(value))
}

/// Słuchawki spoza rodziny Nova Pro: ustawienia z tabeli modelu.
fn other_page(panel: &Panel, headset: &HeadsetState, cx: &mut Cx) -> AnyElement {
    let Some(model) = headsets::find(headset.model) else {
        return heading(
            ngine_core::t!("steel.panel.headphones"),
            ngine_core::t!("steel.headset.unknown"),
        )
        .into_any_element();
    };
    let ours = &panel.config.headset;
    let mut figures = Vec::new();
    if let Some(level) = headset.battery {
        let text = match (headset.connected, headset.charging) {
            (false, _) => ngine_core::t!("steel.headset.off").into(),
            (_, true) => ngine_core::t!("steel.headset.level_charging"),
            _ => format!("{level}%"),
        };
        figures.push(figure(ngine_core::t!("steel.headset.battery"), text));
    }
    if let Some(muted) = headset.muted {
        let text = if muted {
            ngine_core::t!("steel.headset.muted")
        } else {
            ngine_core::t!("steel.headset.enabled")
        };
        figures.push(figure(ngine_core::t!("steel.headset.mic"), text.into()));
    }
    if let Some((game, chat)) = headset.dial {
        figures.push(figure(
            ngine_core::t!("steel.headset.dial"),
            ngine_core::t!("steel.headset.mix"),
        ));
    }
    let status =
        (!figures.is_empty()).then(|| panel_box().child(div().flex().gap_4().children(figures)));
    let dial = if model.family.has_dial {
        ngine_core::t!("steel.headset.dial_hint")
    } else {
        ""
    };
    let settings = ours.managed.then(|| {
        let half = model.family.controls.len().div_ceil(2);
        let mut sides = Vec::new();
        for (n, controls) in model.family.controls.chunks(half.max(1)).enumerate() {
            let title = if n == 0 {
                ngine_core::t!("steel.headset.options")
            } else {
                ngine_core::t!("steel.headset.more")
            };
            let rows: Vec<_> = controls
                .iter()
                .map(|c| setting(panel, headset, c, cx))
                .collect();
            sides.push(card(title).flex_1().min_w_0().children(rows));
        }
        div().flex().items_start().gap_4().children(sides)
    });
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("steel.panel.headphones"),
            ngine_core::t!("steel.headset.connected", model.name),
        ))
        .children(untested(Some(model.pid)))
        .children(status)
        .child(panel_box().child(switch(
            "headset-managed",
            ngine_core::t!("steel.headset.control"),
            ngine_core::t!("steel.headset.read_only"),
            ours.managed,
            cx,
            |panel, cx| panel.edit(cx, |c| c.headset.managed = !c.headset.managed),
        )))
        .children(settings)
        .into_any_element()
}

fn setting(
    panel: &Panel,
    headset: &HeadsetState,
    control: &'static Control,
    cx: &mut Cx,
) -> AnyElement {
    let id = control.id;
    let chosen = panel.config.headset.values.get(id).copied();
    let known = chosen.or_else(|| headset.values.get(id).copied());
    let set = move |panel: &mut Panel, value: u8, cx: &mut Cx| {
        panel.edit(cx, |c| {
            c.headset.values.insert(id.into(), value);
        });
    };
    let main = match control.kind {
        Kind::Switch => {
            let on = known == Some(1);
            return switch(
                id,
                ngine_core::i18n::label(control.name),
                ngine_core::i18n::label(control.hint),
                on,
                cx,
                move |panel, cx| {
                    set(panel, !on as u8, cx);
                },
            );
        }
        Kind::Choice(options) => column()
            .gap_1()
            .child(ngine_core::i18n::label(control.name))
            // Nieznaną wartość pokazujemy jako brak wyboru.
            .child(choices(id, known.unwrap_or(u8::MAX), options, cx, set))
            .into_any_element(),
        Kind::Range(low, high) => {
            let span = (high - low) as f32;
            let at = known.map(|v| v.clamp(low, high) - low);
            let text = match at {
                None => ngine_core::t!("steel.headset.device").into(),
                Some(n) if span > 20.0 => percent(n as f32 / span),
                Some(n) => (n + low).to_string(),
            };
            let at = at.unwrap_or(0) as f32 / span;
            slider(
                id,
                ngine_core::i18n::label(control.name),
                at,
                text,
                ACCENT,
                panel,
                cx,
                move |panel, v, cx| {
                    set(panel, low + (v * span).round() as u8, cx);
                },
            )
        }
        Kind::Minutes(list) => {
            let current = known.map_or(ngine_core::t!("steel.headset.device").into(), minutes);
            let names = list.iter().map(|m| minutes(*m)).collect();
            select(
                id,
                ngine_core::i18n::label(control.name),
                current,
                names,
                panel,
                cx,
                move |panel, n, cx| {
                    set(panel, list[n], cx);
                },
            )
        }
    };
    if ngine_core::i18n::label(control.hint).is_empty() {
        return main;
    }
    column()
        .gap_1()
        .child(main)
        .child(hint(ngine_core::i18n::label(control.hint)))
        .into_any_element()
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

fn status(nova: &NovaState) -> impl IntoElement {
    let battery = |level: u8| format!("{}%", level as u32 * 100 / 8);
    let anc = match nova.anc {
        1 => ngine_core::t!("steel.headset.transparency"),
        2 => ngine_core::t!("steel.headset.anc"),
        _ => ngine_core::t!("steel.headset.disabled"),
    };
    let line = figure;
    let headset = if !nova.connected {
        ngine_core::t!("steel.headset.off").to_string()
    } else if nova.charging {
        ngine_core::t!("steel.headset.charging", battery(nova.battery))
    } else {
        battery(nova.battery)
    };
    panel_box().child(
        div()
            .flex()
            .gap_4()
            .child(line(ngine_core::t!("steel.headset.main_battery"), headset))
            .child(line(
                ngine_core::t!("steel.headset.spare"),
                battery(nova.spare),
            ))
            .child(line(
                ngine_core::t!("steel.headset.noise_cancel"),
                anc.into(),
            ))
            .child(line(
                ngine_core::t!("steel.headset.mic"),
                if nova.mic_muted {
                    ngine_core::t!("steel.headset.muted")
                } else {
                    ngine_core::t!("steel.headset.enabled")
                }
                .into(),
            )),
    )
}

/// Suwak po kolejnych liczbach całkowitych.
#[allow(clippy::too_many_arguments)]
fn steps(
    id: &'static str,
    label: &'static str,
    value: u8,
    (low, high): (u8, u8),
    text: String,
    panel: &Panel,
    cx: &mut Cx,
    setting: fn(u8) -> NovaSetting,
) -> AnyElement {
    let span = (high - low) as f32;
    let at = value.clamp(low, high) - low;
    slider(
        id,
        label,
        at as f32 / span,
        text,
        ACCENT,
        panel,
        cx,
        move |panel, v, _| panel.nova(setting(low + (v * span).round() as u8)),
    )
}

fn sound(panel: &Panel, nova: &NovaState, cx: &mut Cx) -> impl IntoElement + use<> {
    let sidetone = [
        ngine_core::t!("steel.headset.low_off"),
        ngine_core::t!("steel.headset.quiet"),
        ngine_core::t!("steel.headset.medium"),
        ngine_core::t!("steel.headset.loud"),
    ][nova.sidetone.min(3) as usize];
    card(ngine_core::t!("steel.panel.sound"))
        .child(switch(
            "high-gain",
            ngine_core::t!("steel.headset.gain"),
            ngine_core::t!("steel.headset.gain_info"),
            nova.high_gain,
            cx,
            |panel, _| {
                let on = panel.state.nova.as_ref().is_some_and(|n| n.high_gain);
                panel.nova(NovaSetting::HighGain(!on));
            },
        ))
        .child(steps(
            "headset-mic",
            ngine_core::t!("steel.headset.mic_gain"),
            nova.mic_volume,
            (1, 10),
            nova.mic_volume.to_string(),
            panel,
            cx,
            NovaSetting::MicVolume,
        ))
        .child(steps(
            "sidetone",
            ngine_core::t!("steel.headset.sidetone"),
            nova.sidetone,
            (0, 3),
            sidetone.into(),
            panel,
            cx,
            NovaSetting::Sidetone,
        ))
}

fn minutes(value: u8) -> SharedString {
    match value {
        0 => ngine_core::t!("steel.headset.never").into(),
        1 => ngine_core::t!("steel.headset.minute").into(),
        n => ngine_core::t!("steel.headset.minutes").into(),
    }
}

fn station(panel: &Panel, nova: &NovaState, wired: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    let times: Vec<SharedString> = MINUTES.map(minutes).to_vec();
    let stream = (nova.line_out == 2).then(|| {
        let (main, aux, mic) = nova.stream_mix;
        let parts = [
            (ngine_core::t!("steel.headset.computer"), main),
            (ngine_core::t!("steel.headset.aux"), aux),
            (ngine_core::t!("steel.panel.mic"), mic),
        ];
        let sliders: Vec<_> = parts
            .into_iter()
            .enumerate()
            .map(|(n, (name, value))| {
                slider(
                    format!("stream-{n}"),
                    name,
                    value as f32 / 100.0,
                    percent(value as f32 / 100.0),
                    ACCENT,
                    panel,
                    cx,
                    move |panel, v, _| {
                        let mut mix = [main, aux, mic];
                        mix[n] = (v * 100.0).round() as u8;
                        panel.nova(NovaSetting::StreamMix(mix[0], mix[1], mix[2]));
                    },
                )
            })
            .collect();
        column().gap_3().children(sliders)
    });
    card(ngine_core::t!("steel.headset.station"))
        .children((!wired).then(|| {
            select(
                "off-minutes",
                ngine_core::t!("steel.headset.auto_off"),
                minutes(nova.off_minutes),
                times.clone(),
                panel,
                cx,
                |panel, n, _| panel.nova(NovaSetting::OffMinutes(MINUTES[n])),
            )
        }))
        .child(select(
            "dim-minutes",
            ngine_core::t!("steel.headset.dim"),
            minutes(nova.dim_minutes),
            times.clone(),
            panel,
            cx,
            |panel, n, _| panel.nova(NovaSetting::DimMinutes(MINUTES[n])),
        ))
        .child(steps(
            "oled-brightness",
            ngine_core::t!("steel.headset.brightness"),
            nova.oled_brightness,
            (1, 10),
            nova.oled_brightness.to_string(),
            panel,
            cx,
            NovaSetting::OledBrightness,
        ))
        .children((!wired).then(|| {
            steps(
                "mute-led",
                ngine_core::t!("steel.headset.mute_led"),
                nova.mute_led,
                (1, 10),
                nova.mute_led.to_string(),
                panel,
                cx,
                NovaSetting::MuteLed,
            )
        }))
        .children((!wired).then(|| {
            switch(
                "range-mode",
                ngine_core::t!("steel.headset.range"),
                ngine_core::t!("steel.headset.range_info"),
                nova.range_mode,
                cx,
                |panel, _| {
                    let on = panel.state.nova.as_ref().is_some_and(|n| n.range_mode);
                    panel.nova(NovaSetting::RangeMode(!on));
                },
            )
        }))
        .child(
            column()
                .gap_1()
                .child(ngine_core::t!("steel.headset.line_out"))
                .child(choices(
                    "line-out",
                    nova.line_out,
                    &[(1, ngine_core::t!("steel.headset.speakers")), (2, "Stream")],
                    cx,
                    |panel, v, _| panel.nova(NovaSetting::LineOut(v)),
                )),
        )
        .children(stream)
}

fn bluetooth(nova: &NovaState, cx: &mut Cx) -> impl IntoElement + use<> {
    card("Bluetooth")
        .child(switch(
            "bt-start",
            ngine_core::t!("steel.headset.bluetooth"),
            "",
            nova.bt_on_start,
            cx,
            |panel, _| {
                let on = panel.state.nova.as_ref().is_some_and(|n| n.bt_on_start);
                panel.nova(NovaSetting::BtOnStart(!on));
            },
        ))
        .child(
            column()
                .gap_1()
                .child(ngine_core::t!("steel.headset.call"))
                .child(choices(
                    "bt-call",
                    nova.bt_call,
                    &[
                        (0, ngine_core::t!("steel.headset.unchanged")),
                        (1, ngine_core::t!("steel.headset.reduce")),
                        (2, ngine_core::t!("steel.headset.mute")),
                    ],
                    cx,
                    |panel, v, _| panel.nova(NovaSetting::BtCall(v)),
                )),
        )
}
