//! ChatMix, głośność kanałów i programów.

use gpui::{
    AnyElement, Bounds, IntoElement, ParentElement, PathBuilder, Pixels, SharedString, Styled,
    canvas, div, point, prelude::FluentBuilder, px, rgb,
};
use steelngine_core::Health;
use steelngine_core::cable::{self, Use};
use steelngine_core::config::{Channel, ChatMixSource, Config, program_key};

use crate::link;
use crate::panel::Panel;
use crate::widgets::*;

#[derive(Clone, Copy, PartialEq)]
enum Which {
    Game,
    Chat,
}

impl Which {
    fn of(self, config: &mut Config) -> &mut Channel {
        match self {
            Which::Game => &mut config.channels.game,
            Which::Chat => &mut config.channels.chat,
        }
    }
}

pub fn audio_toggle(panel: &Panel, cx: &mut Cx) -> gpui::Div {
    panel_box().child(switch(
        "audio-enabled",
        ngine_core::t!("steel.audio.enabled"),
        ngine_core::t!("steel.audio.hint"),
        panel.config.audio_enabled,
        cx,
        Panel::toggle_audio,
    ))
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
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
                .gap_4()
                .child(control(panel, cx).flex_1().min_w_0())
                .child(output(panel, cx).flex_1().min_w_0()),
        )
        .child(
            div()
                .flex()
                .gap_4()
                .child(channel(panel, Which::Game, cx))
                .child(dial(panel, cx))
                .child(channel(panel, Which::Chat, cx)),
        )
        .child(programs(panel, cx))
        .child(behaviour(panel, cx))
        .child(wires(panel, cx))
        .child(
            card("SteelSeries Sonar")
                .child(hint(ngine_core::t!("steel.program.sonar_info")))
                .child(div().flex().child(button(
                    "import",
                    ngine_core::t!("steel.program.import"),
                    true,
                    cx,
                    |panel, _| panel.send(steelngine_core::Command::ImportSonar),
                ))),
        )
        .into_any_element()
}

fn control(panel: &Panel, cx: &mut Cx) -> gpui::Div {
    let channels = &panel.config.channels;
    let balance = channels.balance.clamp(-100, 100);
    let control = card("ChatMix").child(choices(
        "chatmix-source",
        channels.mix_source,
        &[
            (ChatMixSource::Slider, ngine_core::t!("steel.mix.software")),
            (ChatMixSource::Dial, ngine_core::t!("steel.mix.hardware")),
        ],
        cx,
        |panel, source, cx| panel.edit(cx, |c| c.channels.mix_source = source),
    ));
    if channels.mix_source == ChatMixSource::Dial {
        return control.child(hint(ngine_core::t!("steel.mix.hardware_hint")));
    }
    let control = control.child(ngine_ui::mix_input::picker(panel, cx));
    let label = match balance.cmp(&0) {
        std::cmp::Ordering::Less => ngine_core::t!("steel.eq.game"),
        std::cmp::Ordering::Greater => ngine_core::t!("steel.eq.chat"),
        std::cmp::Ordering::Equal => "",
    };
    control.child(
        row()
            .gap_3()
            .child(div().flex_1().min_w_0().child(slider(
                "chatmix-balance",
                ngine_core::t!("steel.mix.balance"),
                (balance + 100) as f32 / 200.0,
                format!("{label} {}%", balance.abs()),
                ACCENT,
                panel,
                cx,
                |panel, value, cx| {
                    panel.edit(cx, |c| {
                        c.channels.balance = (value * 200.0 - 100.0).round() as i16
                    });
                },
            )))
            .child(button(
                "chatmix-center",
                ngine_core::t!("steel.mix.reset_balance"),
                balance != 0,
                cx,
                |panel, cx| panel.edit(cx, |c| c.channels.balance = 0),
            )),
    )
}

const DIAL_WIDTH: f32 = 330.0;
const DIAL_HEIGHT: f32 = 200.0;

/// Tarcza: łuk Gry z lewej, Czatu z prawej i wskazówka pokrętła.
fn dial(panel: &Panel, _: &mut Cx) -> impl IntoElement + use<> {
    let (game, chat) = panel.config.chatmix(panel.state.chatmix);
    let connected = panel.config.channels.mix_source == ChatMixSource::Slider
        || panel.state.nova.is_some()
        || panel.dialing();
    let balance = (chat as f32 - game as f32) / 100.0;
    let levels = (panel.meters.game, panel.meters.chat);
    let drawing = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| draw_dial(bounds, balance, connected, levels, window),
    )
    .w(px(DIAL_WIDTH))
    .h(px(DIAL_HEIGHT));
    let side = |name: &'static str, value: u8, color: u32| {
        column()
            .items_center()
            .child(
                div()
                    .font_family(DISPLAY)
                    .text_size(px(26.0))
                    .line_height(px(28.0))
                    .text_color(rgb(if connected { TEXT } else { TEXT_FAINT }))
                    .child(value.to_string()),
            )
            .child(div().text_color(rgb(color)).child(name))
    };
    let note = if !connected {
        ngine_core::t!("steel.mix.disconnected")
    } else if panel.meters.ducked {
        ngine_core::t!("steel.mix.ducking")
    } else if game == chat {
        ngine_core::t!("steel.mix.center")
    } else if game < chat {
        ngine_core::t!("steel.mix.towards_chat")
    } else {
        ngine_core::t!("steel.mix.towards_game")
    };
    panel_box()
        .flex_none()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div().relative().child(drawing).child(
                row()
                    .absolute()
                    .bottom_0()
                    .w_full()
                    .justify_between()
                    .px(px(10.0))
                    .child(side(ngine_core::t!("steel.eq.game"), game, ACCENT))
                    .child(side(ngine_core::t!("steel.eq.chat"), chat, CHAT)),
            ),
        )
        .child(hint(note))
}

fn draw_dial(
    bounds: Bounds<Pixels>,
    balance: f32,
    connected: bool,
    levels: (f32, f32),
    window: &mut gpui::Window,
) {
    // Łuk ma 220 stopni, a zero stoi na godzinie dwunastej.
    const HALF: f32 = 110.0;
    let center = point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + px(128.0),
    );
    let at = |degrees: f32, radius: f32| {
        let angle = degrees.to_radians();
        point(
            center.x + px(angle.sin() * radius),
            center.y - px(angle.cos() * radius),
        )
    };
    let mut arc = |from: f32, to: f32, radius: f32, width: f32, color: gpui::Rgba| {
        if (to - from).abs() < 0.5 {
            return;
        }
        let mut path = PathBuilder::stroke(px(width));
        let steps = ((to - from).abs() / 3.0).ceil().max(2.0) as i32;
        path.move_to(at(from, radius));
        for step in 1..=steps {
            path.line_to(at(from + (to - from) * step as f32 / steps as f32, radius));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    arc(-HALF, HALF, 100.0, 12.0, rgb(BACKGROUND));
    // Żywy poziom kanałów: rośnie od środka w obie strony.
    let level = |db: f32| ((db + 60.0) / 60.0).clamp(0.0, 1.0) * (HALF - 4.0);
    arc(-3.0, -3.0 - level(levels.0), 100.0, 5.0, rgb(ACCENT));
    arc(3.0, 3.0 + level(levels.1), 100.0, 5.0, rgb(CHAT));
    for tick in -10..=10 {
        let degrees = tick as f32 * HALF / 10.0;
        let passed = connected
            && tick != 0
            && (tick as f32 / 10.0) * balance > 0.0
            && (tick as f32 / 10.0).abs() <= balance.abs() + 0.01;
        let color = match (passed, tick < 0) {
            (true, true) => ACCENT,
            (true, false) => CHAT,
            _ => TRACK,
        };
        let long = tick % 5 == 0;
        let mut path = PathBuilder::stroke(px(if long { 2.5 } else { 1.5 }));
        path.move_to(at(degrees, 87.0));
        path.line_to(at(degrees, if long { 76.0 } else { 81.0 }));
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(color));
        }
    }
    let ink = if connected { TEXT } else { TEXT_FAINT };
    let needle = balance.clamp(-1.0, 1.0) * HALF;
    let mut path = PathBuilder::stroke(px(4.0));
    path.move_to(at(needle, 14.0));
    path.line_to(at(needle, 68.0));
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(ink));
    }
    let hub = px(9.0);
    let hub = Bounds::new(
        point(center.x - hub, center.y - hub),
        gpui::size(hub * 2.0, hub * 2.0),
    );
    window.paint_quad(gpui::fill(hub, rgb(ink)).corner_radii(px(9.0)));
}

fn channel(panel: &Panel, which: Which, cx: &mut Cx) -> impl IntoElement + use<> {
    let (name, id, color, symbol) = match which {
        Which::Game => (
            ngine_core::t!("steel.eq.game"),
            "game",
            ACCENT,
            Icon::Gamepad,
        ),
        Which::Chat => (ngine_core::t!("steel.eq.chat"), "chat", CHAT, Icon::Chat),
    };
    let channels = &panel.config.channels;
    let (channel, level) = match which {
        Which::Game => (&channels.game, panel.meters.game),
        Which::Chat => (&channels.chat, panel.meters.chat),
    };
    let cables = panel
        .state
        .outputs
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
            |panel, cx| panel.edit(cx, |c| c.channels.chat.clean = !c.channels.chat.clean),
        )
    });
    let note = channel.device.is_some().then(|| {
        hint(ngine_core::t!(
            "steel.mix.buffer",
            milliseconds(panel.meters.buffered_ms),
            panel.meters.dropouts
        ))
    });
    let device_id = if which == Which::Game {
        "game-device"
    } else {
        "chat-device"
    };
    let muted = channel.muted;
    let mute = move |panel: &mut Panel, cx: &mut Cx| {
        panel.edit(cx, |c| {
            let channel = which.of(c);
            channel.muted = !channel.muted;
        });
    };
    panel_box()
        .flex_1()
        .min_w_0()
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
        .child(column().gap_1().child(meter(level, color)).child(track(
            format!("{id}-volume"),
            channel.volume,
            if muted { TRACK } else { color },
            panel,
            cx,
            move |panel, v, cx| {
                panel.edit(cx, |c| {
                    let channel = which.of(c);
                    channel.volume = v;
                    channel.muted = false;
                });
            },
        )))
        .child(device_select(
            device_id,
            ngine_core::t!("steel.mix.path"),
            ngine_core::t!("steel.mix.direct"),
            &channel.device,
            cables,
            panel,
            cx,
            move |panel, id, cx| {
                panel.edit(cx, |c| {
                    // Kabel, który niósł coś innego, przestaje to nieść.
                    if let Some(id) = &id {
                        cable::assign(c, id, Use::Free);
                    }
                    which.of(c).device = id;
                });
            },
        ))
        .children(note)
        .children(clean)
}

/// Głośność i kanał każdego działającego programu.
fn programs(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let channels = &panel.config.channels;
    let rows: Vec<_> = panel
        .state
        .programs
        .iter()
        .map(|exe| {
            let key = program_key(exe);
            let chat = channels.chat_apps.iter().any(|app| program_key(app) == key);
            let game = channels.game_apps.iter().any(|app| program_key(app) == key);
            let assigned = chat || game;
            let color = if chat {
                CHAT
            } else if game {
                ACCENT
            } else {
                TEXT_DIM
            };
            let volume = channels.volumes.get(&key).copied().unwrap_or(1.0);
            let meters = &panel.meters.programs;
            let level = meters
                .iter()
                .find(|(name, _)| name == exe)
                .map_or(-120.0, |m| m.1);
            let name: SharedString = if key == "system" {
                ngine_core::t!("steel.mix.windows_audio").into()
            } else {
                exe.trim_end_matches(".exe").to_string().into()
            };
            let letter = name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            let (moved, set) = (key.clone(), key.clone());
            row()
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
                                    panel.edit(cx, |c| {
                                        // Pełna głośność to brak własnego ustawienia.
                                        if v > 0.995 {
                                            c.channels.volumes.remove(&set);
                                        } else {
                                            c.channels.volumes.insert(set.clone(), v);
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
                        panel.edit(cx, |c| {
                            c.channels.chat_apps.retain(|a| program_key(a) != moved);
                            c.channels.game_apps.retain(|a| program_key(a) != moved);
                            match route {
                                1 => c.channels.game_apps.push(moved.clone()),
                                2 => c.channels.chat_apps.push(moved.clone()),
                                _ => {}
                            }
                        });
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
                panel.edit(cx, |c| c.channels.volumes.clear());
            },
        ),
    )
    .children(empty.then(|| hint(ngine_core::t!("steel.mix.empty"))))
    .children(rows)
}

fn behaviour(panel: &Panel, cx: &mut Cx) -> gpui::Div {
    let channels = &panel.config.channels;
    let duck = channels.duck.then(|| {
        slider(
            "duck-level",
            ngine_core::t!("steel.mix.duck_level"),
            channels.duck_level,
            percent(channels.duck_level),
            ACCENT,
            panel,
            cx,
            |panel, v, cx| panel.edit(cx, |c| c.channels.duck_level = v),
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
                panel.edit(cx, |c| {
                    c.channels.dial_floor = if v < 0.02 { 0.0 } else { v.min(0.9) };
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
            |panel, cx| panel.edit(cx, |c| c.channels.duck = !c.channels.duck),
        ))
        .children(duck)
}

/// Wirtualne kable: co który niesie i co z tym zrobić w innych programach.
fn wires(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let cables: Vec<_> = cable::find(&panel.state.outputs, &panel.state.inputs)
        .into_iter()
        .filter(|c| Some(&c.entrance.id) != panel.config.channels.output.as_ref())
        .collect();
    let empty = cables.is_empty();
    let has_vb = cables
        .iter()
        .any(|c| c.entrance.name.contains("VB-Audio Virtual Cable"));
    let rows: Vec<_> = cables
        .into_iter()
        .map(|wire| {
            let role = cable::use_of(&panel.config, &wire.entrance.id);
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
                .gap_4()
                .justify_between()
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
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
                    move |panel, role, cx| panel.edit(cx, |c| cable::assign(c, &id, role)),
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

fn vb_cable(cx: &mut Cx) -> impl IntoElement + use<> {
    let action = button(
        "vb-page",
        ngine_core::t!("steel.mix.site"),
        true,
        cx,
        |panel, _| panel.with_engine(|_| link::open_page("https://vb-audio.com/Cable/")),
    );
    column()
        .gap_3()
        .child(divider())
        .child(hint(ngine_core::t!("steel.mix.vb_info")))
        .child(div().flex().child(action))
}

fn output(panel: &Panel, cx: &mut Cx) -> gpui::Div {
    let channels = &panel.config.channels;
    let outputs = &panel.state.outputs;
    let available = outputs
        .iter()
        .filter(|device| cable::use_of(&panel.config, &device.id) == Use::Free)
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
                panel.edit(cx, |c| {
                    c.channels.output = id;
                    c.channels.follow_default = false;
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
                panel.edit(cx, |c| {
                    c.channels.follow_default = !c.channels.follow_default;
                    if c.channels.follow_default {
                        c.channels.take_defaults = false;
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
                    |panel, _| {
                        panel.with_engine(|link| link.send(steelngine_core::Command::Refresh))
                    },
                )),
        )
        .children(match &panel.state.channels {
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
                    panel.edit(cx, |c| {
                        {
                            c.channels.take_defaults = !c.channels.take_defaults;
                            if c.channels.take_defaults {
                                c.channels.follow_default = false;
                            }
                        };
                    });
                },
            )
        }))
}
