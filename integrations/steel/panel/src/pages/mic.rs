//! Mikrofon i oczyszczanie głosu.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px, relative, rgb};
use steelngine_core::cable::{self, Use};
use steelngine_core::config::Denoiser;
use steelngine_core::{Command, EffectState, Health, Sample, SampleKind};

use crate::pages::program::{Plug, effect_command};
use crate::panel::Panel;
use crate::widgets::*;

const GATE_LOW: f32 = -80.0;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let mic = &panel.config.mic;
    let inputs = panel.state.inputs.iter().filter(|d| !d.is_virtual).cloned();
    let cables: Vec<_> = cable::find(&panel.state.outputs, &panel.state.inputs)
        .into_iter()
        .filter(|c| Some(&c.entrance.id) != panel.config.channels.output.as_ref())
        .collect();
    let chosen = cables
        .iter()
        .find(|c| Some(&c.entrance.id) == mic.output.as_ref());
    let exit = chosen.and_then(|cable| cable.exit.as_ref());
    let direct = panel.state.voice == EffectState::Working;
    let output_note = match (&mic.output, exit, direct) {
        (Some(_), Some(exit), _) => hint(ngine_core::t!("steel.mic.discord", exit.name)),
        (Some(_), None, _) => warning(ngine_core::t!("steel.mic.cable_missing")),
        (None, _, true) => hint(ngine_core::t!("steel.mic.direct")),
        (None, _, false) => warning(ngine_core::t!("steel.mic.disconnected")),
    };
    let default = exit.is_some().then(|| {
        switch(
            "mic-default",
            ngine_core::t!("steel.mic.default"),
            ngine_core::t!("steel.mic.default_help"),
            mic.take_default,
            cx,
            |panel, cx| panel.edit(cx, |c| c.mic.take_default = !c.mic.take_default),
        )
    });
    let cables: Vec<_> = cables.into_iter().map(|cable| cable.entrance).collect();
    let muted = mic.muted;
    let mute = |panel: &mut Panel, cx: &mut Cx| panel.edit(cx, |c| c.mic.muted = !c.mic.muted);
    let action = if muted {
        primary(
            "mic-mute",
            Icon::MicOff,
            ngine_core::t!("steel.mic.unmute"),
            cx,
            mute,
        )
    } else {
        button_with(
            "mic-mute",
            Icon::Mic,
            ngine_core::t!("steel.mic.mute"),
            true,
            cx,
            mute,
        )
    };
    let talk = panel
        .config
        .has_push_to_talk()
        .then(|| hint(ngine_core::t!("steel.mic.ptt")));
    column()
        .gap_4()
        .child(
            heading(
                ngine_core::t!("steel.panel.mic"),
                ngine_core::t!("steel.mic.intro"),
            )
            .child(action),
        )
        .child(
            card(ngine_core::t!("steel.mic.route"))
                .child(device_select(
                    "mic-input",
                    ngine_core::t!("steel.panel.mic"),
                    ngine_core::t!("steel.macro.unselected"),
                    &mic.input,
                    inputs.collect(),
                    panel,
                    cx,
                    |panel, id, cx| panel.edit(cx, |c| c.mic.input = id),
                ))
                .child(device_select(
                    "mic-output",
                    ngine_core::t!("steel.mic.discord_route"),
                    if direct {
                        ngine_core::t!("steel.mic.on_device")
                    } else {
                        ngine_core::t!("steel.mic.no_cable")
                    },
                    &mic.output,
                    cables,
                    panel,
                    cx,
                    |panel, id, cx| {
                        panel.edit(cx, |c| {
                            if let Some(id) = &id {
                                cable::assign(c, id, Use::Mic);
                            }
                            c.mic.output = id;
                        });
                    },
                ))
                .child(output_note)
                .children(default)
                .child(level(
                    ngine_core::t!("steel.mic.before"),
                    panel.meters.mic_in,
                    mic.gate.then_some(mic.gate_db),
                ))
                .child(level(
                    ngine_core::t!("steel.mic.after"),
                    panel.meters.mic_out,
                    None,
                ))
                .children(match &panel.state.mic {
                    Health::Failed(error) => Some(warning(error.clone())),
                    _ => None,
                })
                .children(talk),
        )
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
                        .child(direct_voice(panel, cx))
                        .child(cleaning(panel, cx)),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap_4()
                        .child(shaping(panel, cx))
                        .child(sample(panel, cx)),
                ),
        )
        .into_any_element()
}

/// Efekt w mikrofonie: Discord słyszy czysty głos bez żadnego kabla.
fn direct_voice(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let input = panel.config.mic.input.as_deref();
    let plug = Plug {
        id: "voice",
        title: ngine_core::t!("steel.mic.clean_mic"),
        about: ngine_core::t!("steel.mic.clean_mic_info"),
        enable: effect_command(
            &panel.state.inputs,
            input,
            "--glos-wlacz",
            ngine_core::t!("steel.mic.choose"),
            ngine_core::t!("steel.mic.driver_effects"),
        ),
        price: ngine_core::t!("steel.mic.warning"),
        disable: "--glos-usun",
        waiting: ngine_core::t!("steel.mic.waiting"),
        working: ngine_core::t!("steel.mic.activated"),
    };
    plug.show(panel.state.voice, cx)
}

fn level(name: &'static str, db: f32, gate: Option<f32>) -> impl IntoElement {
    row()
        .gap_3()
        .child(div().w(px(44.0)).text_color(rgb(TEXT_DIM)).child(name))
        .child(
            div()
                .relative()
                .flex_1()
                .child(meter(db, VOICE))
                // Kreska pokazuje, od jakiego poziomu bramka przepuszcza głos.
                .children(gate.map(|gate| {
                    div()
                        .absolute()
                        .top(px(-4.0))
                        .left(relative(((gate + 60.0) / 60.0).clamp(0.0, 1.0)))
                        .w(px(2.0))
                        .h(px(14.0))
                        .bg(rgb(TEXT))
                })),
        )
        .child(
            div()
                .w(px(64.0))
                .text_color(rgb(TEXT_DIM))
                .child(if db > -100.0 {
                    format!("{db:.0} dB")
                } else {
                    ngine_core::t!("steel.mic.silence").into()
                }),
        )
}

fn cleaning(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let mic = &panel.config.mic;
    let working = panel.state.denoiser.clone();
    let status = if working.is_empty() {
        ngine_core::t!("steel.mic.inactive").to_string()
    } else {
        ngine_core::t!(
            "steel.mic.processing",
            milliseconds(panel.meters.denoise_ms)
        )
    };
    let folder = (mic.denoiser == Denoiser::Nvidia).then(|| {
        let path = mic.nvidia_path.clone();
        column()
            .gap_2()
            .child(hint(
                path.map_or(ngine_core::t!("steel.mic.sdk_help").into(), |path| {
                    ngine_core::t!("steel.mic.sdk_path")
                }),
            ))
            .child(div().flex().child(button(
                "nvidia-path",
                ngine_core::t!("steel.mic.choose_folder"),
                true,
                cx,
                |panel, cx| {
                    panel.choose_path(true, cx, |c, path| {
                        c.mic.nvidia_path = Some(path.display().to_string());
                    });
                },
            )))
    });
    card(ngine_core::t!("steel.mic.live"))
        .child(choices(
            "denoiser",
            mic.denoiser,
            &[
                (Denoiser::Off, ngine_core::t!("steel.panel.off")),
                (Denoiser::DeepFilter, "DeepFilterNet3"),
                (Denoiser::Nvidia, "NVIDIA"),
            ],
            cx,
            |panel, kind, cx| panel.edit(cx, |c| c.mic.denoiser = kind),
        ))
        .child(hint(status))
        .children(panel.state.denoiser_error.clone().map(warning))
        .children(folder)
        .child(slider(
            "strength",
            ngine_core::t!("steel.mic.strength"),
            mic.strength,
            percent(mic.strength),
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit(cx, |c| c.mic.strength = v),
        ))
}

fn sample(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let state = panel.state.sample;
    let ready = matches!(state, Sample::Ready { .. });
    let nvidia = state == Sample::Ready { nvidia: true };
    let busy = matches!(state, Sample::Recording | Sample::Processing);
    let note = match state {
        Sample::None => ngine_core::t!("steel.mic.speak"),
        Sample::Recording => ngine_core::t!("steel.mic.recording"),
        Sample::Processing => ngine_core::t!("steel.mic.preparing"),
        Sample::Ready { nvidia: true } => ngine_core::t!("steel.mic.compare_three"),
        Sample::Ready { nvidia: false } => {
            ngine_core::t!("steel.mic.compare_two")
        }
    };
    card(ngine_core::t!("steel.mic.compare"))
        .child(hint(note))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(button_with(
                    "record",
                    Icon::Record,
                    ngine_core::t!("steel.mic.record"),
                    !busy,
                    cx,
                    |panel, _| {
                        panel.send(Command::RecordSample);
                    },
                ))
                .child(button(
                    "play-raw",
                    ngine_core::t!("steel.mic.raw"),
                    ready,
                    cx,
                    |panel, _| {
                        panel.send(Command::PlaySample(SampleKind::Raw));
                    },
                ))
                .child(button(
                    "play-dfn",
                    "DeepFilterNet3",
                    ready,
                    cx,
                    |panel, _| {
                        panel.send(Command::PlaySample(SampleKind::DeepFilter));
                    },
                ))
                .child(button("play-nvidia", "NVIDIA", nvidia, cx, |panel, _| {
                    panel.send(Command::PlaySample(SampleKind::Nvidia));
                })),
        )
}

fn shaping(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let mic = &panel.config.mic;
    card(ngine_core::t!("steel.mic.sound"))
        .child(switch(
            "high-pass",
            ngine_core::t!("steel.mic.rumble"),
            ngine_core::t!("steel.mic.rumble_info"),
            mic.high_pass,
            cx,
            |panel, cx| panel.edit(cx, |c| c.mic.high_pass = !c.mic.high_pass),
        ))
        .child(switch(
            "gate",
            ngine_core::t!("steel.mic.gate"),
            ngine_core::t!("steel.mic.gate_info"),
            mic.gate,
            cx,
            |panel, cx| panel.edit(cx, |c| c.mic.gate = !c.mic.gate),
        ))
        .child(slider(
            "gate-db",
            ngine_core::t!("steel.mic.threshold"),
            1.0 - mic.gate_db / GATE_LOW,
            format!("{:.0} dB", mic.gate_db),
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit(cx, |c| c.mic.gate_db = (GATE_LOW * (1.0 - v)).round()),
        ))
        .child(switch(
            "stabilizer",
            ngine_core::t!("steel.mic.level"),
            ngine_core::t!("steel.mic.level_info"),
            mic.stabilizer,
            cx,
            |panel, cx| panel.edit(cx, |c| c.mic.stabilizer = !c.mic.stabilizer),
        ))
        .child(slider(
            "stabilizer-amount",
            ngine_core::t!("steel.mic.amount"),
            mic.stabilizer_amount,
            percent(mic.stabilizer_amount),
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit(cx, |c| c.mic.stabilizer_amount = v),
        ))
        .child(slider(
            "monitor",
            ngine_core::t!("steel.mic.monitor"),
            mic.monitor,
            if mic.monitor > 0.0 {
                percent(mic.monitor)
            } else {
                ngine_core::t!("steel.headset.low_off").into()
            },
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit(cx, |c| c.mic.monitor = if v < 0.02 { 0.0 } else { v }),
        ))
}
