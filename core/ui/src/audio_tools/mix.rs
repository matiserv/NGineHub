//! ChatMix, głośność kanałów i programów.

use gpui::{
    IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px, rgb,
};

use super::{Routing, device_select};
use crate::measurements::{self, Reading};
use crate::panel::Content;
use crate::widgets::*;
use gpui::Context;
use ngine_core::audio_tools::{Channel, Channels, ChatMixSource, Health, Use, program_key};

pub trait Host: Routing {
    fn audio_enabled(&self) -> bool;
    fn toggle_audio(&mut self, cx: &mut Context<Self>);
    fn channels(&self) -> &Channels;
    fn edit_channels(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Channels));
    fn position(&self) -> Reading<(u8, u8)>;
    fn health(&self) -> &Health;
    fn programs(&self) -> &[String];
    fn volume_review(&self) -> &ngine_core::audio_tools::VolumeReview;
    fn resolve_volume(&self, choice: ngine_core::audio_tools::VolumeChoice);
    fn import_source(&self) -> Option<&'static str>;
    fn import(&self);
    fn refresh(&self);
    fn cable_site(&self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    Game,
    Chat,
}

impl Which {
    fn of(self, config: &mut Channels) -> &mut Channel {
        match self {
            Which::Game => &mut config.game,
            Which::Chat => &mut config.chat,
        }
    }
}

pub fn audio_toggle<P: Host>(panel: &P, cx: &mut Context<P>) -> Content {
    Content::new(panel_box().child(switch(
        "audio-enabled",
        ngine_core::t!("steel.audio.enabled"),
        ngine_core::t!("steel.audio.hint"),
        panel.audio_enabled(),
        cx,
        P::toggle_audio,
    )))
}

pub fn page<P: Host>(panel: &P, cx: &mut Context<P>) -> Content {
    let position = panel.position();
    Content::new(
        column()
            .gap_4()
            .child(heading(
                ngine_core::t!("steel.panel.mixer"),
                ngine_core::t!("steel.mix.intro"),
            ))
            .child(
                div()
                    .flex()
                    .items_start()
                    .flex_wrap()
                    .gap_4()
                    .child(control(panel, position, cx).flex_1().min_w(px(300.)))
                    .child(output(panel, cx).flex_1().min_w(px(300.))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_4()
                    .child(channel(panel, Which::Game, cx))
                    .child(measurements::mix_dial(
                        position,
                        (panel.meters().game, panel.meters().chat),
                        panel.meters().ducked,
                    ))
                    .child(channel(panel, Which::Chat, cx)),
            )
            .when(panel.channels().review_game_assignments, |v| {
                v.child(banner(ngine_core::t!("mixinput.review_games")))
                    .child(button("review-games", "OK", true, cx, |panel, cx| {
                        panel.edit_channels(cx, |c| c.review_game_assignments = false)
                    }))
            })
            .children(volume_review(panel, cx))
            .child(programs(panel, cx))
            .child(behaviour(panel, cx))
            .child(wires(panel, cx))
            .children(panel.import_source().map(|name| {
                card(name)
                    .child(hint(ngine_core::t!("steel.program.sonar_info")))
                    .child(div().flex().child(button(
                        "import",
                        ngine_core::t!("steel.program.import"),
                        true,
                        cx,
                        |panel, _| panel.import(),
                    )))
            })),
    )
}

fn volume_review<P: Host>(panel: &P, cx: &mut Context<P>) -> Option<gpui::Div> {
    use ngine_core::audio_tools::VolumeChoice;
    let review = panel.volume_review();
    if review.legacy.is_empty()
        && !review.broken
        && !review.failed
        && !review.check_mic
        && review.disconnected.is_empty()
    {
        return None;
    }
    let mut box_ = card(ngine_core::t!("mixinput.old_levels"));
    if review.check_mic {
        box_ = box_
            .child(banner(ngine_core::t!("mixinput.check_mic")))
            .child(button("mic-reviewed", "OK", true, cx, |panel, _| {
                panel.resolve_volume(VolumeChoice::AcknowledgeMic)
            }));
    }
    for (id, count) in &review.disconnected {
        let name = panel
            .outputs()
            .iter()
            .find(|d| d.id == *id)
            .map_or_else(|| id.as_str(), |d| d.name.as_str());
        box_ = box_.child(hint(ngine_core::t!("mixinput.pending_levels", name, count)));
    }
    if review.failed {
        box_ = box_.child(banner(ngine_core::t!("mixinput.cannot_restore")));
    }
    if review.broken {
        box_ = box_
            .child(banner(ngine_core::t!("mixinput.broken")))
            .child(button(
                "archive-damaged",
                ngine_core::t!("mixinput.archive"),
                true,
                cx,
                |panel, _| panel.resolve_volume(VolumeChoice::ArchiveBroken),
            ));
    }
    if !review.legacy.is_empty() {
        box_ = box_.child(hint(ngine_core::t!("mixinput.legacy_hint")));
    }
    for (i, (exe, &base)) in review.legacy.iter().enumerate() {
        let output = panel.channels().output.clone();
        let name = exe.clone();
        let skip = exe.clone();
        box_ = box_
            .child(hint(format!("{exe} · {:.0}%", base * 100.)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button(
                        format!("restore-old-{i}"),
                        ngine_core::t!("mixinput.restore"),
                        output.is_some(),
                        cx,
                        move |panel, _| {
                            if let Some(output) = output.clone() {
                                panel.resolve_volume(VolumeChoice::Restore {
                                    name: name.clone(),
                                    base,
                                    output,
                                })
                            }
                        },
                    ))
                    .child(button(
                        format!("forget-old-{i}"),
                        ngine_core::t!("mixinput.forget"),
                        true,
                        cx,
                        move |panel, _| {
                            panel.resolve_volume(VolumeChoice::Skip {
                                name: skip.clone(),
                                base,
                            })
                        },
                    )),
            );
    }
    Some(box_)
}

fn balance_text(balance: i16) -> String {
    match balance.cmp(&0) {
        std::cmp::Ordering::Less => format!(
            "{} {}%",
            ngine_core::t!("steel.eq.game"),
            balance.unsigned_abs()
        ),
        std::cmp::Ordering::Greater => format!("{} {balance}%", ngine_core::t!("steel.eq.chat")),
        std::cmp::Ordering::Equal => ngine_core::t!("steel.mix.equal").to_owned(),
    }
}

fn control<P: Host>(panel: &P, position: Reading<(u8, u8)>, cx: &mut Context<P>) -> gpui::Div {
    let channels = panel.channels();
    let balance = channels.balance.clamp(-100, 100);
    let control = card("ChatMix").child(choices(
        "chatmix-source",
        channels.mix_source,
        &[
            (ChatMixSource::Slider, ngine_core::t!("steel.mix.software")),
            (ChatMixSource::Dial, ngine_core::t!("steel.mix.hardware")),
        ],
        cx,
        |panel, source, cx| {
            if source != panel.channels().mix_source {
                panel.edit_channels(cx, |c| c.mix_source = source);
            }
        },
    ));
    if channels.mix_source == ChatMixSource::Dial {
        return control
            .child(hint(ngine_core::t!("steel.mix.hardware_hint")))
            .child(measurements::mix_levels(position))
            .children(position.err().map(|reason| hint(reason.label())));
    }
    control
        .child(
            column()
                .gap_2()
                .child(slider(
                    "chatmix-balance",
                    ngine_core::t!("steel.mix.balance"),
                    (balance + 100) as f32 / 200.0,
                    balance_text(balance),
                    ACCENT,
                    panel,
                    cx,
                    |panel, value, cx| {
                        let next = (value * 200.0 - 100.0).round() as i16;
                        if panel.channels().balance != next {
                            panel.edit_channels(cx, |c| c.balance = next);
                        }
                    },
                ))
                .child(measurements::mix_levels(position))
                .child(row().justify_end().child(button(
                    "chatmix-center",
                    ngine_core::t!("steel.mix.reset_balance"),
                    balance != 0,
                    cx,
                    |panel, cx| panel.edit_channels(cx, |c| c.balance = 0),
                ))),
        )
        .child(divider())
        .children(input_picker(panel, cx))
}

#[cfg(windows)]
fn input_picker<P: Host>(panel: &P, cx: &mut Context<P>) -> Option<gpui::Div> {
    Some(crate::mix_input::picker(panel, cx))
}

#[cfg(not(windows))]
fn input_picker<P: Host>(_: &P, _: &mut Context<P>) -> Option<gpui::Div> {
    None
}

fn channel<P: Host>(panel: &P, which: Which, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let (name, id, color, symbol) = match which {
        Which::Game => (
            ngine_core::t!("steel.eq.game"),
            "game",
            ACCENT,
            Icon::Gamepad,
        ),
        Which::Chat => (ngine_core::t!("steel.eq.chat"), "chat", CHAT, Icon::Chat),
    };
    let channels = panel.channels();
    let (channel, level) = match which {
        Which::Game => (&channels.game, panel.meters().game),
        Which::Chat => (&channels.chat, panel.meters().chat),
    };
    let cables = panel
        .outputs()
        .iter()
        .filter(|d| Some(&d.id) != channels.output.as_ref())
        .cloned()
        .collect();
    let clean = (which == Which::Chat && channel.device.is_some()).then(|| {
        switch(
            "clean-chat",
            ngine_core::t!("steel.mix.clean"),
            ngine_core::t!("steel.mix.latency"),
            channel.clean,
            cx,
            |panel, cx| panel.edit_channels(cx, |c| c.chat.clean = !c.chat.clean),
        )
    });
    let note = channel.device.is_some().then(|| {
        hint(ngine_core::t!(
            "steel.mix.buffer",
            milliseconds(panel.meters().buffered_ms),
            panel.meters().dropouts
        ))
    });
    let device_id = if which == Which::Game {
        "game-device"
    } else {
        "chat-device"
    };
    let muted = channel.muted;
    let mute = move |panel: &mut P, cx: &mut Context<P>| {
        panel.edit_channels(cx, |c| {
            let channel = which.of(c);
            channel.muted = !channel.muted;
        });
    };
    panel_box()
        .flex_1()
        .min_w(px(206.))
        .child(
            row()
                .justify_between()
                .child(
                    row()
                        .gap_2()
                        .child(icon(symbol, 19.0, color))
                        .child(card_title(name)),
                )
                .child(icon_button(
                    format!("{id}-muted"),
                    if muted { Icon::VolumeOff } else { Icon::Volume },
                    if muted {
                        ngine_core::t!("steel.mix.unmute")
                    } else {
                        ngine_core::t!("steel.mic.mute")
                    },
                    true,
                    cx,
                    mute,
                )),
        )
        .child(
            row().justify_between().child(
                div()
                    .font_family(DISPLAY)
                    .text_size(px(38.0))
                    .line_height(px(40.0))
                    .when(muted, |this| this.text_color(rgb(TEXT_FAINT)))
                    .child(if muted {
                        ngine_core::t!("steel.mix.mute").into()
                    } else {
                        percent(channel.volume)
                    }),
            ),
        )
        .child(
            column()
                .gap_1()
                .child(hint(ngine_core::t!("steel.mix.volume")))
                .child(track(
                    format!("{id}-volume"),
                    channel.volume,
                    if muted { TRACK } else { color },
                    panel,
                    cx,
                    move |panel, v, cx| {
                        panel.edit_channels(cx, |c| {
                            let channel = which.of(c);
                            channel.volume = v;
                            channel.muted = false;
                        });
                    },
                )),
        )
        .child(
            column()
                .gap_1()
                .child(hint(ngine_core::t!("steel.mix.signal")))
                .child(meter(level, color)),
        )
        .child(device_select(
            device_id,
            ngine_core::t!("steel.mix.path"),
            ngine_core::t!("steel.mix.direct"),
            &channel.device,
            cables,
            panel,
            cx,
            move |panel, id, cx| {
                if let Some(id) = id {
                    let role = if which == Which::Game {
                        Use::Game
                    } else {
                        Use::Chat
                    };
                    panel.route(&id, role, cx);
                } else {
                    panel.edit_channels(cx, |c| which.of(c).device = None);
                }
            },
        ))
        .children(note)
        .children(clean)
}

pub(crate) fn program_name(exe: &str) -> SharedString {
    if program_key(exe) == "system" {
        ngine_core::t!("steel.mix.windows_audio").into()
    } else {
        exe.trim_end_matches(".exe").to_string().into()
    }
}

/// Kanał programu. `None`: program gra bez kanału i bez korektora.
pub(crate) fn assigned(channels: &Channels, exe: &str) -> Option<Which> {
    let key = program_key(exe);
    let on = |apps: &[String]| apps.iter().any(|app| program_key(app) == key);
    if on(&channels.chat_apps) {
        Some(Which::Chat)
    } else {
        on(&channels.game_apps).then_some(Which::Game)
    }
}

/// Program należy najwyżej do jednego kanału.
pub(crate) fn assign(channels: &mut Channels, exe: &str, which: Option<Which>) {
    let key = program_key(exe);
    channels.chat_apps.retain(|app| program_key(app) != key);
    channels.game_apps.retain(|app| program_key(app) != key);
    match which {
        Some(Which::Game) => {
            channels.review_game_assignments = false;
            channels.game_apps.push(key);
        }
        Some(Which::Chat) => channels.chat_apps.push(key),
        None => {}
    }
}

/// Głośność i kanał każdego działającego programu.
fn programs<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let channels = panel.channels();
    let rows: Vec<_> = panel
        .programs()
        .iter()
        .map(|exe| {
            let key = program_key(exe);
            let which = assigned(channels, exe);
            let (chat, game) = (which == Some(Which::Chat), which == Some(Which::Game));
            let assigned = which.is_some();
            let color = if chat {
                CHAT
            } else if game {
                ACCENT
            } else {
                TEXT_DIM
            };
            let volume = channels.volumes.get(&key).copied().unwrap_or(1.0);
            let meters = &panel.meters().programs;
            let level = meters
                .iter()
                .find(|(name, _)| name == exe)
                .map_or(-120.0, |m| m.1);
            let name = program_name(exe);
            let letter = name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            let (moved, set) = (key.clone(), key.clone());
            row()
                .flex_wrap()
                .gap_4()
                .child(
                    row()
                        .flex_none()
                        .justify_center()
                        .size(px(34.0))
                        .rounded_md()
                        .bg(faded(color, 0.16))
                        .text_color(rgb(color))
                        .font_family(DISPLAY)
                        .text_size(px(17.0))
                        .child(letter),
                )
                .child(
                    column()
                        .w(px(190.0))
                        .flex_none()
                        .gap_1()
                        .child(div().truncate().child(name))
                        .child(meter(level, color)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(126.))
                        .when(!assigned, |d| {
                            d.child(hint(ngine_core::t!("mixinput.bypass")))
                        })
                        .when(assigned, |d| {
                            d.child(track(
                                format!("volume-{key}"),
                                volume,
                                color,
                                panel,
                                cx,
                                move |panel, v, cx| {
                                    panel.edit_channels(cx, |c| {
                                        // Pełna głośność to brak własnego ustawienia.
                                        if v > 0.995 {
                                            c.volumes.remove(&set);
                                        } else {
                                            c.volumes.insert(set.clone(), v);
                                        }
                                    });
                                },
                            ))
                        }),
                )
                .child(
                    div()
                        .w(px(44.0))
                        .text_right()
                        .font_family(DISPLAY)
                        .text_color(rgb(TEXT_DIM))
                        .when(assigned, |d| d.child(percent(volume))),
                )
                .child(div().w(px(203.0)).flex_none().child(choices(
                    &format!("route-{key}"),
                    if chat { 2u8 } else { u8::from(game) },
                    &[
                        (0, ngine_core::t!("mixinput.none")),
                        (1, ngine_core::t!("steel.eq.game")),
                        (2, ngine_core::t!("steel.eq.chat")),
                    ],
                    cx,
                    move |panel, route, cx| {
                        let which = match route {
                            1 => Some(Which::Game),
                            2 => Some(Which::Chat),
                            _ => None,
                        };
                        panel.edit_channels(cx, |c| assign(c, &moved, which));
                    },
                )))
        })
        .collect();
    let empty = rows.is_empty();
    let any_volume = !channels.volumes.is_empty();
    card_with(
        ngine_core::t!("steel.mix.apps"),
        button(
            "volumes-reset",
            ngine_core::t!("steel.mix.reset"),
            any_volume,
            cx,
            |panel, cx| {
                panel.edit_channels(cx, |c| c.volumes.clear());
            },
        ),
    )
    .children(empty.then(|| hint(ngine_core::t!("steel.mix.empty"))))
    .children(rows)
}

fn behaviour<P: Host>(panel: &P, cx: &mut Context<P>) -> gpui::Div {
    let channels = panel.channels();
    let duck = channels.duck.then(|| {
        slider(
            "duck-level",
            ngine_core::t!("steel.mix.duck_level"),
            channels.duck_level,
            percent(channels.duck_level),
            ACCENT,
            panel,
            cx,
            |panel, v, cx| panel.edit_channels(cx, |c| c.duck_level = v),
        )
    });
    card(ngine_core::t!("steel.mix.behavior"))
        .child(slider(
            "dial-floor",
            ngine_core::t!("steel.mix.minimum"),
            channels.dial_floor,
            if channels.dial_floor < 0.01 {
                ngine_core::t!("steel.mix.silent").into()
            } else {
                percent(channels.dial_floor)
            },
            ACCENT,
            panel,
            cx,
            |panel, v, cx| {
                panel.edit_channels(cx, |c| {
                    c.dial_floor = if v < 0.02 { 0.0 } else { v.min(0.9) };
                });
            },
        ))
        .child(hint(ngine_core::t!("steel.mix.floor_info")))
        .child(divider())
        .child(switch(
            "duck",
            ngine_core::t!("steel.mix.duck"),
            ngine_core::t!("steel.mix.duck_help"),
            channels.duck,
            cx,
            |panel, cx| panel.edit_channels(cx, |c| c.duck = !c.duck),
        ))
        .children(duck)
}

/// Wirtualne kable: co który niesie i co z tym zrobić w innych programach.
fn wires<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let cables = panel.cables();
    let empty = cables.is_empty();
    let has_vb = cables
        .iter()
        .any(|c| c.entrance.name.contains("VB-Audio Virtual Cable"));
    let rows: Vec<_> = cables
        .into_iter()
        .map(|wire| {
            let role = panel.role(&wire.entrance.id);
            let (entrance, exit) = (&wire.entrance.name, wire.exit.as_ref().map(|d| &d.name));
            let note = match (role, exit) {
                (Use::Free, _) => hint(ngine_core::t!("steel.mix.free_status")),
                (Use::Game, _) => hint(ngine_core::t!("steel.mix.game_exit")),
                (Use::Chat, _) => hint(ngine_core::t!("steel.mix.chat_exit")),
                (Use::Mic, Some(exit)) => hint(ngine_core::t!("steel.mix.mic_exit")),
                (Use::Mic, None) => warning(ngine_core::t!("steel.mix.missing_exit")),
            };
            let id = wire.entrance.id.clone();
            row()
                .flex_wrap()
                .gap_4()
                .justify_between()
                .child(
                    column()
                        .flex_1()
                        .min_w(px(196.))
                        .gap_1()
                        .child(div().truncate().child(entrance.clone()))
                        .child(note),
                )
                .child(div().w(px(330.0)).flex_none().child(choices(
                    &format!("wire-{id}"),
                    role,
                    &[
                        (Use::Free, ngine_core::t!("steel.mix.free")),
                        (Use::Game, ngine_core::t!("steel.eq.game")),
                        (Use::Chat, ngine_core::t!("steel.eq.chat")),
                        (Use::Mic, ngine_core::t!("steel.panel.mic")),
                    ],
                    cx,
                    move |panel, role, cx| panel.route(&id, role, cx),
                )))
        })
        .collect();
    card(ngine_core::t!("steel.mix.cables"))
        .child(hint(if empty {
            ngine_core::t!("steel.mix.no_cables")
        } else {
            ngine_core::t!("steel.mix.cable_help")
        }))
        .children(rows)
        .children((!has_vb).then(|| vb_cable(cx)))
}

fn vb_cable<P: Host>(cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let action = button(
        "vb-page",
        ngine_core::t!("steel.mix.site"),
        true,
        cx,
        |panel, _| panel.cable_site(),
    );
    column()
        .gap_3()
        .child(divider())
        .child(hint(ngine_core::t!("steel.mix.vb_info")))
        .child(div().flex().child(action))
}

fn output<P: Host>(panel: &P, cx: &mut Context<P>) -> gpui::Div {
    let channels = panel.channels();
    let outputs = panel.outputs();
    let available = outputs
        .iter()
        .filter(|device| panel.role(&device.id) == Use::Free)
        .cloned()
        .collect();
    let cable = channels.game.device.is_some() || channels.chat.device.is_some();
    card(ngine_core::t!("steel.mix.output"))
        .child(device_select(
            "output",
            ngine_core::t!("steel.mix.headset"),
            ngine_core::t!("steel.macro.unselected"),
            &channels.output,
            available,
            panel,
            cx,
            |panel, id, cx| {
                panel.edit_channels(cx, |c| {
                    c.output = id;
                    c.follow_default = false;
                })
            },
        ))
        .child(switch(
            "follow-default",
            ngine_core::t!("mixinput.follow"),
            ngine_core::t!("mixinput.follow_help"),
            channels.follow_default,
            cx,
            |panel, cx| {
                panel.edit_channels(cx, |c| {
                    c.follow_default = !c.follow_default;
                    if c.follow_default {
                        c.take_defaults = false;
                    }
                })
            },
        ))
        .child(
            row()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(hint(ngine_core::t!("steel.mix.refresh_hint"))),
                )
                .child(button(
                    "refresh-devices",
                    ngine_core::t!("steel.mix.refresh"),
                    true,
                    cx,
                    |panel, _| panel.refresh(),
                )),
        )
        .children(match panel.health() {
            Health::Failed(error) => Some(warning(error.clone())),
            _ => None,
        })
        .children(cable.then(|| {
            switch(
                "defaults",
                ngine_core::t!("steel.mix.defaults"),
                ngine_core::t!("steel.mix.defaults_hint"),
                channels.take_defaults,
                cx,
                |panel, cx| {
                    panel.edit_channels(cx, |c| {
                        c.take_defaults = !c.take_defaults;
                        if c.take_defaults {
                            c.follow_default = false;
                        }
                    });
                },
            )
        }))
}

#[test]
fn balance_displays_the_louder_channel_or_the_center() {
    assert_eq!(balance_text(0), ngine_core::t!("steel.mix.equal"));
    assert_eq!(
        balance_text(-25),
        format!("{} 25%", ngine_core::t!("steel.eq.game"))
    );
    assert_eq!(
        balance_text(100),
        format!("{} 100%", ngine_core::t!("steel.eq.chat"))
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_belongs_to_one_channel_at_most() {
        let mut channels = Channels {
            chat_apps: vec!["Discord.exe".into()],
            ..Default::default()
        };
        assert_eq!(assigned(&channels, "discord"), Some(Which::Chat));
        assert_eq!(assigned(&channels, "Spotify.exe"), None);
        assign(&mut channels, "Spotify.exe", Some(Which::Game));
        assign(&mut channels, "DISCORD.EXE", Some(Which::Game));
        assert_eq!(channels.game_apps, ["spotify", "discord"]);
        assert!(channels.chat_apps.is_empty());
        assign(&mut channels, "spotify", None);
        assert_eq!(assigned(&channels, "Spotify.exe"), None);
    }
}
