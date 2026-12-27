//! Mikrofon, odsłuch oraz oczyszczanie głosu.
use super::{Routing, device_select};
use crate::{
    equalizer::{EffectHost, Plug},
    panel::Content,
    widgets::*,
};
use gpui::{
    Context, IntoElement, ParentElement, PathPromptOptions, Styled, div, px, relative, rgb,
};
use ngine_core::{
    audio_tools::{Denoiser, Health, Mic, Sample, SampleKind, Use},
    equalizer::EffectState,
};

pub trait Host: Routing + EffectHost {
    fn mic(&self) -> &Mic;
    fn edit_mic(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Mic));
    fn health(&self) -> &Health;
    fn has_push_to_talk(&self) -> bool;
    fn voice_state(&self) -> EffectState;
    fn voice_effect(&self) -> Plug<Self::Action>;
    fn denoiser(&self) -> &str;
    fn denoiser_error(&self) -> Option<&str>;
    fn sample(&self) -> Sample;
    fn record(&self);
    fn play(&self, kind: SampleKind);
}

const GATE_LOW: f32 = -80.0;

pub fn page<P: Host>(panel: &P, cx: &mut Context<P>) -> Content {
    let mic = panel.mic();
    let inputs = panel.inputs().iter().filter(|d| !d.is_virtual).cloned();
    let cables = panel.cables();
    let chosen = cables
        .iter()
        .find(|c| Some(&c.entrance.id) == mic.output.as_ref());
    let exit = chosen.and_then(|cable| cable.exit.as_ref());
    let direct = panel.voice_state() == EffectState::Working;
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
            |panel, cx| panel.edit_mic(cx, |c| c.take_default = !c.take_default),
        )
    });
    let cables: Vec<_> = cables.into_iter().map(|cable| cable.entrance).collect();
    let muted = mic.muted;
    let mute = |panel: &mut P, cx: &mut Context<P>| panel.edit_mic(cx, |c| c.muted = !c.muted);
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
        .has_push_to_talk()
        .then(|| hint(ngine_core::t!("steel.mic.ptt")));
    Content::new(
        column()
            .gap_4()
            .child(
                heading(
                    ngine_core::t!("steel.panel.mic"),
                    ngine_core::t!("steel.mic.intro"),
                )
                .flex_wrap()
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
                        |panel, id, cx| panel.edit_mic(cx, |c| c.input = id),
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
                            if let Some(id) = id {
                                panel.route(&id, Use::Mic, cx);
                            } else {
                                panel.edit_mic(cx, |m| m.output = None);
                            }
                        },
                    ))
                    .child(output_note)
                    .children(default)
                    .child(level(
                        ngine_core::t!("steel.mic.before"),
                        panel.meters().mic_in,
                        mic.gate.then_some(mic.gate_db),
                    ))
                    .child(level(
                        ngine_core::t!("steel.mic.after"),
                        panel.meters().mic_out,
                        None,
                    ))
                    .children(match panel.health() {
                        Health::Failed(error) => Some(warning(error.clone())),
                        _ => None,
                    })
                    .children(talk),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(280.))
                            .gap_4()
                            .child(panel.voice_effect().show(panel.voice_state(), cx))
                            .child(cleaning(panel, cx)),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(280.))
                            .gap_4()
                            .child(shaping(panel, cx))
                            .child(sample(panel, cx)),
                    ),
            ),
    )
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

fn choose_sdk<P: Host>(panel: &mut P, cx: &mut Context<P>) {
    let before = panel.mic().nvidia_path.clone();
    let answer = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |panel, cx| {
        if let Ok(Ok(Some(paths))) = answer.await
            && let Some(path) = paths.into_iter().next()
        {
            let _ = panel.update(cx, |panel, cx| {
                let mic = panel.mic();
                if mic.denoiser == Denoiser::Nvidia && mic.nvidia_path == before {
                    panel.edit_mic(cx, |mic| mic.nvidia_path = Some(path.display().to_string()));
                }
            });
        }
    })
    .detach();
}

fn cleaning<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let mic = panel.mic();
    let working = panel.denoiser();
    let status = if working.is_empty() {
        ngine_core::t!("steel.mic.inactive").to_string()
    } else {
        ngine_core::t!(
            "steel.mic.processing",
            milliseconds(panel.meters().denoise_ms)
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
                choose_sdk,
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
            |panel, kind, cx| panel.edit_mic(cx, |c| c.denoiser = kind),
        ))
        .child(hint(status))
        .children(
            panel
                .denoiser_error()
                .map(|message| warning(message.to_owned())),
        )
        .children(folder)
        .child(slider(
            "strength",
            ngine_core::t!("steel.mic.strength"),
            mic.strength,
            percent(mic.strength),
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit_mic(cx, |c| c.strength = v),
        ))
}

fn sample<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let state = panel.sample();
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
                        panel.record();
                    },
                ))
                .child(button(
                    "play-raw",
                    ngine_core::t!("steel.mic.raw"),
                    ready,
                    cx,
                    |panel, _| {
                        panel.play(SampleKind::Raw);
                    },
                ))
                .child(button(
                    "play-dfn",
                    "DeepFilterNet3",
                    ready,
                    cx,
                    |panel, _| {
                        panel.play(SampleKind::DeepFilter);
                    },
                ))
                .child(button("play-nvidia", "NVIDIA", nvidia, cx, |panel, _| {
                    panel.play(SampleKind::Nvidia);
                })),
        )
}

fn shaping<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let mic = panel.mic();
    card(ngine_core::t!("steel.mic.sound"))
        .child(switch(
            "high-pass",
            ngine_core::t!("steel.mic.rumble"),
            ngine_core::t!("steel.mic.rumble_info"),
            mic.high_pass,
            cx,
            |panel, cx| panel.edit_mic(cx, |c| c.high_pass = !c.high_pass),
        ))
        .child(switch(
            "gate",
            ngine_core::t!("steel.mic.gate"),
            ngine_core::t!("steel.mic.gate_info"),
            mic.gate,
            cx,
            |panel, cx| panel.edit_mic(cx, |c| c.gate = !c.gate),
        ))
        .child(slider(
            "gate-db",
            ngine_core::t!("steel.mic.threshold"),
            1.0 - mic.gate_db / GATE_LOW,
            format!("{:.0} dB", mic.gate_db),
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit_mic(cx, |c| c.gate_db = (GATE_LOW * (1.0 - v)).round()),
        ))
        .child(switch(
            "stabilizer",
            ngine_core::t!("steel.mic.level"),
            ngine_core::t!("steel.mic.level_info"),
            mic.stabilizer,
            cx,
            |panel, cx| panel.edit_mic(cx, |c| c.stabilizer = !c.stabilizer),
        ))
        .child(slider(
            "stabilizer-amount",
            ngine_core::t!("steel.mic.amount"),
            mic.stabilizer_amount,
            percent(mic.stabilizer_amount),
            VOICE,
            panel,
            cx,
            |panel, v, cx| panel.edit_mic(cx, |c| c.stabilizer_amount = v),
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
            |panel, v, cx| panel.edit_mic(cx, |c| c.monitor = if v < 0.02 { 0.0 } else { v }),
        ))
}
