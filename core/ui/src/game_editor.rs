//! Profile gier sterujące dźwiękiem, podświetleniem i urządzeniami wejściowymi.
use crate::{
    lighting::{self, Samples},
    panel::Content,
    widgets::*,
};
use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div};
use ngine_core::{
    config::{Effect, GameProfile, Lighting},
    equalizer::Equalizer,
    layout::Element,
};

pub struct Mouse {
    pub waiting: bool,
    pub selected: Option<String>,
    /// Kluczem każdego wyboru jest identyfikator egzemplarza.
    pub options: Vec<(String, String)>,
}

pub trait Host: WidgetHost {
    fn profiles(&self) -> &[GameProfile];
    fn edit_profiles(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<GameProfile>));
    fn audio(&self) -> bool;
    fn game_eq(&self) -> &Equalizer;
    fn samples(&self) -> &Samples;
    fn has_mouse(&self) -> bool;
    fn mouse_dpi(&self) -> u16;
    fn known_dpi(&self) -> bool;
    fn mouse(&self) -> Mouse;
    fn select_mouse(&mut self, id: &str, cx: &mut Context<Self>);
    fn events(&self) -> bool;
    fn toggle_events(&mut self, cx: &mut Context<Self>);
    fn events_error(&self) -> Option<&str>;
    fn event_sources(&self) -> &[String];
    fn recent(&self) -> &[String];
    fn active(&self) -> Option<&str>;
}

fn picker<P: Host>(panel: &P, mouse: Mouse, cx: &mut Context<P>) -> Option<AnyElement> {
    if mouse.options.is_empty() {
        return None;
    }
    let mut ids = Vec::new();
    let mut options = Vec::new();
    let mut current = SharedString::from("—");
    for (instance, label) in mouse.options {
        let label = SharedString::from(label);
        if !mouse.waiting && mouse.selected.as_ref() == Some(&instance) {
            current = label.clone();
        }
        ids.push(instance);
        options.push(label);
    }
    Some(select(
        "mouse-instance",
        ngine_core::t!("steel.panel.mouse"),
        current,
        options,
        panel,
        cx,
        move |panel, index, cx| {
            if let Some(id) = ids.get(index) {
                panel.select_mouse(id, cx);
            }
        },
    ))
}

pub fn page<P: Host>(panel: &P, cx: &mut Context<P>) -> Content {
    let mouse = panel.mouse();
    let waiting = mouse.waiting;
    let picker = picker(panel, mouse, cx);
    if waiting {
        return Content::new(
            column()
                .gap_4()
                .child(heading(
                    ngine_core::t!("steel.panel.mouse"),
                    ngine_core::t!("steel.mouse.connect"),
                ))
                .children(picker),
        );
    }
    let profiles: Vec<_> = (0..panel.profiles().len())
        .map(|n| profile(panel, n, cx).into_any_element())
        .collect();
    Content::new(
        column()
            .gap_4()
            .child(heading(
                ngine_core::t!("steel.panel.games"),
                if panel.audio() {
                    ngine_core::t!("steel.game.sound_introduction")
                } else {
                    ngine_core::t!("steel.game.introduction")
                },
            ))
            .children((!panel.audio()).then(|| gamesense(panel, cx)))
            .children(picker)
            .child(add(panel, cx))
            .children(profiles),
    )
}

fn gamesense<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let games = panel.event_sources();
    let status = if !panel.events() {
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
            panel.events(),
            cx,
            |panel, cx| panel.toggle_events(cx),
        ))
        .children(panel.events_error().map(|msg| warning(msg.to_owned())))
        .children((!status.is_empty()).then(|| hint(status)))
}

fn add<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let known = |exe: &String| {
        let mut profiles = panel.profiles().iter();
        profiles.any(|p| p.exe.eq_ignore_ascii_case(exe))
    };
    let options: Vec<String> = panel
        .recent()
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
                let Some(exe) = options.get(n).cloned() else {
                    return;
                };
                panel.edit_profiles(cx, |profiles| {
                    if profiles.iter().any(|p| p.exe.eq_ignore_ascii_case(&exe)) {
                        return;
                    }
                    profiles.push(GameProfile {
                        exe,
                        on: true,
                        ..Default::default()
                    });
                });
            },
        ))
}

// W czasie gdy menu jest otwarte, silnik może przysłać świeżą listę.
// Nie przypisujemy zdarzenia do kolejnej gry na tym samym miejscu.
fn changed<P: Host>(
    panel: &mut P,
    cx: &mut Context<P>,
    n: usize,
    exe: &str,
    edit: impl FnOnce(&mut GameProfile),
) {
    panel.edit_profiles(cx, |profiles| {
        if let Some(p) = profiles.get_mut(n).filter(|p| p.exe == exe) {
            edit(p);
        }
    })
}

fn profile<P: Host>(panel: &P, n: usize, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let profile = &panel.profiles()[n];
    let id = |part: &str| SharedString::from(format!("profile-{n}-{part}"));
    let active = panel
        .active()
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
    let enabled = profile.exe.clone();
    let delete = profile.exe.clone();
    let card = card(title).child(switch(
        id("on"),
        ngine_core::t!("steel.game.enabled"),
        "",
        profile.on,
        cx,
        move |panel, cx| {
            changed(panel, cx, n, &enabled, |p| p.on = !p.on);
        },
    ));
    // Korektor gry jest na stronie Audio, reszta przy klawiaturze i myszy.
    let card = if panel.audio() {
        let owner = profile.exe.clone();
        card.child(switch(
            id("eq"),
            ngine_core::t!("steel.game.custom_eq"),
            eq_note,
            profile.game_eq.is_some(),
            cx,
            move |panel, cx| {
                let eq = panel.game_eq().clone();
                changed(panel, cx, n, &owner, |p| {
                    let slot = &mut p.game_eq;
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
        move |panel, cx| {
            panel.edit_profiles(cx, |profiles| {
                if profiles.get(n).is_some_and(|p| p.exe == delete) {
                    profiles.remove(n);
                }
            })
        },
    )))
}

/// Czułość, światła i makra w czasie gry.
fn input<P: Host>(card: gpui::Div, panel: &P, n: usize, cx: &mut Context<P>) -> gpui::Div {
    let profile = &panel.profiles()[n];
    let id = |part: &str| SharedString::from(format!("profile-{n}-{part}"));
    let has_mouse = panel.has_mouse();
    let dpi = profile.dpi.as_ref().and_then(|d| d.first()).map(|dpi| {
        let owner = profile.exe.clone();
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
                changed(panel, cx, n, &owner, |p| p.dpi = Some(vec![dpi]));
            },
        )
    });
    let light = profile.lighting.as_ref().map(|lighting| {
        let owner = profile.exe.clone();
        lighting::editor(
            &id("effect"),
            lighting::Target::new(Element::Keyboard),
            lighting,
            panel.samples(),
            panel,
            cx,
            move |panel, cx, change| {
                changed(panel, cx, n, &owner, |p| {
                    if let Some(lighting) = p.lighting.as_mut() {
                        change(lighting);
                    }
                });
            },
        )
    });
    let card = if has_mouse {
        let owner = profile.exe.clone();
        card.child(switch(
            id("dpi"),
            ngine_core::t!("steel.game.custom_dpi"),
            if panel.known_dpi() {
                ""
            } else {
                ngine_core::t!("steel.game.enable_mouse")
            },
            profile.dpi.is_some(),
            cx,
            move |panel, cx| {
                let now = panel.mouse_dpi();
                changed(panel, cx, n, &owner, |p| {
                    let slot = &mut p.dpi;
                    *slot = slot.is_none().then(|| vec![now]);
                });
            },
        ))
        .children(dpi)
    } else {
        card
    };
    let lights = profile.exe.clone();
    let macros = profile.exe.clone();
    card.child(switch(
        id("light"),
        ngine_core::t!("steel.game.custom_lights"),
        "",
        profile.lighting.is_some(),
        cx,
        move |panel, cx| {
            changed(panel, cx, n, &lights, |p| {
                let slot = &mut p.lighting;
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
            changed(panel, cx, n, &macros, |p| p.macros_off = !p.macros_off);
        },
    ))
}
