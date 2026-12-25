//! Gry i ich profile.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use lifengine_core::Command;
use lifengine_core::config::{Game, Profile};

use crate::field::text_field;
use crate::panel::{Panel, Tab};
use crate::widgets::*;

/// Gry, które znamy z nazwy pliku.
const KNOWN: [(&str, &str); 3] = [
    ("Assetto Corsa", "acs.exe"),
    ("Assetto Corsa EVO", "assettocorsaevo.exe"),
    ("Euro Truck Simulator 2", "eurotrucks2.exe"),
];

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let entries: Vec<_> = (0..panel.config.games.len())
        .map(|n| entry(panel, n, cx).into_any_element())
        .collect();
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("life.games.title"),
            ngine_core::t!("life.games.help"),
        ))
        .child(add(panel, cx))
        .children(
            panel
                .has_tab(Tab::Leds)
                .then(|| trucks(panel, cx))
                .flatten(),
        )
        .children(entries)
        .into_any_element()
}

fn add(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let games = &panel.config.games;
    let new = |exe: &str| !games.iter().any(|g| g.exe.eq_ignore_ascii_case(exe));
    let known: Vec<_> = KNOWN
        .into_iter()
        .filter(|(_, exe)| new(exe))
        .map(|(name, exe)| {
            button_with(
                format!("game-add-{exe}"),
                Icon::Plus,
                name,
                true,
                cx,
                move |panel, cx| {
                    add_game(panel, name.into(), exe.into(), cx);
                },
            )
        })
        .collect();
    let recent: Vec<String> = panel
        .state
        .recent
        .iter()
        .filter(|exe| new(exe))
        .cloned()
        .collect();
    let names: Vec<SharedString> = recent.iter().map(|exe| exe.clone().into()).collect();
    card(ngine_core::t!("life.games.add"))
        .children((!known.is_empty()).then(|| div().flex().flex_wrap().gap_2().children(known)))
        .child(hint(ngine_core::t!("life.games.recent_hint")))
        .child(
            row()
                .gap_2()
                .child(div().flex_1().min_w_0().child(select(
                    "game-recent",
                    "",
                    if names.is_empty() {
                        ngine_core::t!("life.games.none_recent")
                    } else {
                        ngine_core::t!("life.games.recent")
                    },
                    names,
                    panel,
                    cx,
                    move |panel, n, cx| {
                        let exe = recent[n].clone();
                        add_game(panel, title(&exe), exe, cx);
                    },
                )))
                .child(button_with(
                    "game-file",
                    Icon::Folder,
                    ngine_core::t!("life.games.browse"),
                    true,
                    cx,
                    |panel, cx| {
                        panel.choose_file(cx, |panel, path, cx| {
                            let Some(name) = path.file_name() else { return };
                            let exe = name.to_string_lossy().to_lowercase();
                            add_game(panel, title(&exe), exe, cx);
                        });
                    },
                )),
        )
}

/// Dodatek dla symulatorów ciężarówek, gdy któryś jest zainstalowany.
fn trucks(panel: &Panel, cx: &mut Cx) -> Option<gpui::Div> {
    let trucks = &panel.state.trucks;
    let first = trucks.first()?;
    let names: Vec<&str> = trucks.iter().map(|truck| truck.name.as_str()).collect();
    let on = trucks.iter().all(|truck| truck.plugin);
    let note = ngine_core::t!(
        "life.games.plugin_hint",
        if names.len() > 1 {
            names.join(ngine_core::t!("life.games.and"))
        } else {
            first.name.clone()
        },
    );
    Some(card(ngine_core::t!("life.games.truck_leds")).child(switch(
        "truck-plugin",
        ngine_core::t!("life.games.plugin"),
        note,
        on,
        cx,
        move |panel, _| panel.send(Command::TruckPlugin(!on)),
    )))
}

/// Nazwa pliku bez rozszerzenia, na początek jako nazwa gry.
fn title(exe: &str) -> String {
    exe.strip_suffix(".exe").unwrap_or(exe).to_string()
}

fn add_game(panel: &mut Panel, name: String, exe: String, cx: &mut Cx) {
    let mut games = panel.config.games.iter();
    if games.any(|game| game.exe.eq_ignore_ascii_case(&exe)) {
        return;
    }
    panel.edit(cx, |c| {
        c.games.push(Game {
            name,
            exe,
            on: true,
            profile: Profile::for_game(),
        });
    });
}

fn entry(panel: &Panel, n: usize, cx: &mut Cx) -> impl IntoElement + use<> {
    let game = &panel.config.games[n];
    let id = |part: &str| SharedString::from(format!("game-{n}-{part}"));
    let active = panel.state.game == Some(n);
    let profile = &game.profile;
    let bindings = profile.bindings.len();
    let go = |part, label, tab, cx: &mut Cx| {
        button(id(part), label, true, cx, move |panel, _| {
            panel.game = Some(n);
            panel.go(tab);
        })
    };
    let summary = ngine_core::t!(
        "life.games.summary",
        game.exe,
        if active {
            ngine_core::t!("life.games.active")
        } else {
            "."
        },
        profile.range,
    );
    panel_box()
        .child(
            row()
                .justify_between()
                .gap_3()
                .child(div().w(px(320.0)).child(text_field(
                    id("name"),
                    &game.name,
                    ngine_core::t!("life.games.name"),
                    panel,
                    cx,
                    move |panel, name, cx| {
                        panel.edit(cx, |c| {
                            if let Some(game) = c.games.get_mut(n) {
                                game.name = name;
                            }
                        });
                    },
                )))
                .child(toggle(id("on"), game.on, cx, move |panel, cx| {
                    panel.edit(cx, |c| c.games[n].on = !c.games[n].on);
                })),
        )
        .child(hint(summary))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(go(
                    "wheel",
                    ngine_core::t!("life.wheel.title"),
                    Tab::Wheel,
                    cx,
                ))
                .children(
                    panel
                        .has_tab(Tab::Leds)
                        .then(|| go("leds", ngine_core::t!("life.leds.title"), Tab::Leds, cx)),
                )
                .children(panel.has_tab(Tab::Buttons).then(|| {
                    go(
                        "buttons",
                        ngine_core::t!("life.buttons.title"),
                        Tab::Buttons,
                        cx,
                    )
                }))
                .child(button(
                    id("delete"),
                    ngine_core::t!("life.games.remove"),
                    true,
                    cx,
                    move |panel, cx| {
                        panel.game = None;
                        panel.edit(cx, |c| drop(c.games.remove(n)));
                    },
                )),
        )
}
