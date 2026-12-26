//! Efekty z gier (GameSense) i profile gier.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};
use ngine_core::layout::Element;
use ngine_ui::lighting;
use steelngine_core::config::{Effect, GameProfile, Lighting};

use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    if super::mouse::waiting(panel) {
        return super::mouse::missing(panel, cx);
    }
    let profiles: Vec<_> = (0..panel.config.profiles.len())
        .map(|n| profile(panel, n, cx).into_any_element())
        .collect();
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("steel.panel.games"),
            if panel.is_audio() {
                ngine_core::t!("steel.game.sound_introduction")
            } else {
                ngine_core::t!("steel.game.introduction")
            },
        ))
        .children((!panel.is_audio()).then(|| gamesense(panel, cx)))
        .children(super::mouse::picker(panel, cx))
        .child(add(panel, cx))
        .children(profiles)
        .into_any_element()
}

fn gamesense(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let games = &panel.state.gamesense_games;
    let status = if !panel.config.gamesense {
        String::new()
    } else if games.is_empty() {
        ngine_core::t!("steel.game.waiting").into()
    } else {
        ngine_core::t!("steel.game.active", games.join(", "))
    };
    card(ngine_core::t!("steel.game.effects"))
        .child(switch(
            "gamesense",
            ngine_core::t!("steel.game.receive"),
            ngine_core::t!("steel.game.events"),
            panel.config.gamesense,
            cx,
            |panel, cx| panel.edit(cx, |c| c.gamesense = !c.gamesense),
        ))
        .children(panel.state.gamesense_error.clone().map(warning))
        .children((!status.is_empty()).then(|| hint(status)))
}

fn add(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let known = |exe: &String| {
        let mut profiles = panel.config.profiles.iter();
        profiles.any(|p| p.exe.eq_ignore_ascii_case(exe))
    };
    let options: Vec<String> = panel
        .state
        .recent
        .iter()
        .filter(|e| !known(e))
        .cloned()
        .collect();
    let names = options.iter().map(|exe| exe.clone().into()).collect();
    card(ngine_core::t!("steel.game.profiles"))
        .child(hint(ngine_core::t!("steel.game.profile_help")))
        .child(select(
            "profile-add",
            "",
            if options.is_empty() {
                ngine_core::t!("steel.game.no_apps")
            } else {
                ngine_core::t!("steel.game.add")
            },
            names,
            panel,
            cx,
            move |panel, n, cx| {
                let exe = options[n].clone();
                panel.edit(cx, |c| {
                    c.profiles.push(GameProfile {
                        exe,
                        on: true,
                        ..Default::default()
                    });
                });
            },
        ))
}

fn profile(panel: &Panel, n: usize, cx: &mut Cx) -> impl IntoElement + use<> {
    let profile = &panel.config.profiles[n];
    let id = |part: &str| SharedString::from(format!("profile-{n}-{part}"));
    let active = panel
        .state
        .game
        .as_ref()
        .is_some_and(|game| game.eq_ignore_ascii_case(&profile.exe));
    let eq_note = match &profile.game_eq {
        Some(eq) => ngine_core::t!("steel.game.saved", eq.name),
        None => ngine_core::t!("steel.game.save_eq").into(),
    };
    let title = if active {
        ngine_core::t!("steel.game.active_profile", profile.exe)
    } else {
        profile.exe.clone()
    };
    let card = card(title).child(switch(
        id("on"),
        ngine_core::t!("steel.game.enabled"),
        "",
        profile.on,
        cx,
        move |panel, cx| {
            panel.edit(cx, |c| c.profiles[n].on = !c.profiles[n].on);
        },
    ));
    // Korektor gry jest na stronie Audio, reszta przy klawiaturze i myszy.
    let card = if panel.is_audio() {
        card.child(switch(
            id("eq"),
            ngine_core::t!("steel.game.custom_eq"),
            eq_note,
            profile.game_eq.is_some(),
            cx,
            move |panel, cx| {
                panel.edit(cx, |c| {
                    let eq = c.channels.game.eq.clone();
                    let slot = &mut c.profiles[n].game_eq;
                    *slot = slot.is_none().then_some(eq);
                });
            },
        ))
    } else {
        input(card, panel, n, cx)
    };
    card.child(div().flex().child(button(
        id("delete"),
        ngine_core::t!("steel.game.delete"),
        true,
        cx,
        move |panel, cx| panel.edit(cx, |c| drop(c.profiles.remove(n))),
    )))
}

/// Czułość, światła i makra w czasie gry.
fn input(card: gpui::Div, panel: &Panel, n: usize, cx: &mut Cx) -> gpui::Div {
    let profile = &panel.config.profiles[n];
    let id = |part: &str| SharedString::from(format!("profile-{n}-{part}"));
    let has_mouse = panel.device() != Some(ngine_ui::DeviceKind::Keyboard);
    let dpi = profile.dpi.as_ref().and_then(|d| d.first()).map(|dpi| {
        slider(
            id("dpi-value"),
            ngine_core::t!("steel.game.sensitivity"),
            (*dpi as f32 / 18_000.0).sqrt(),
            format!("{dpi} DPI"),
            ACCENT,
            panel,
            cx,
            move |panel, v, cx| {
                let dpi = ((v * v * 180.0).round() * 100.0).max(100.0) as u16;
                panel.edit(cx, |c| c.profiles[n].dpi = Some(vec![dpi]));
            },
        )
    });
    let light = profile.lighting.as_ref().map(|lighting| {
        lighting::editor(
            &id("effect"),
            lighting::Target::new(Element::Keyboard),
            lighting,
            &panel.samples,
            panel,
            cx,
            move |panel, cx, change| {
                panel.edit(cx, |c| {
                    let profile = c.profiles.get_mut(n);
                    if let Some(lighting) = profile.and_then(|p| p.lighting.as_mut()) {
                        change(lighting);
                    }
                });
            },
        )
    });
    let card = if has_mouse {
        card.child(switch(
            id("dpi"),
            ngine_core::t!("steel.game.custom_dpi"),
            if panel.config.mouse.has_known_dpi() {
                ""
            } else {
                ngine_core::t!("steel.game.enable_mouse")
            },
            profile.dpi.is_some(),
            cx,
            move |panel, cx| {
                panel.edit(cx, |c| {
                    let now = c.mouse.dpi.first().copied().unwrap_or(800);
                    let slot = &mut c.profiles[n].dpi;
                    *slot = slot.is_none().then(|| vec![now]);
                });
            },
        ))
        .children(dpi)
    } else {
        card
    };
    card.child(switch(
        id("light"),
        ngine_core::t!("steel.game.custom_lights"),
        "",
        profile.lighting.is_some(),
        cx,
        move |panel, cx| {
            panel.edit(cx, |c| {
                let slot = &mut c.profiles[n].lighting;
                *slot = slot.is_none().then(|| Lighting {
                    effect: Effect::Solid,
                    ..Default::default()
                });
            });
        },
    ))
    .children(light)
    .child(switch(
        id("macros"),
        ngine_core::t!("steel.game.macros_off"),
        "",
        profile.macros_off,
        cx,
        move |panel, cx| {
            panel.edit(cx, |c| c.profiles[n].macros_off = !c.profiles[n].macros_off);
        },
    ))
}
