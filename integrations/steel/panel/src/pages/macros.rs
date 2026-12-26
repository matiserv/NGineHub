use crate::capture::Goal;
use crate::panel::Panel;
use crate::widgets::*;
use gpui::{AnyElement, AnyView, IntoElement, ParentElement, Styled};
use gpui::{InteractiveElement, SharedString, StatefulInteractiveElement, div, px, rgb};
use ngine_core::bindings::{self, Macro as Item, Playback, Step as Event};
use steelngine_core::config::{Action, Config, Macro, Shortcut, Step};
use steelngine_core::keys::vk_name;

fn read(m: &Macro) -> Item {
    Item {
        id: m.id,
        name: m.name.clone(),
        playback: Playback::Once,
        steps: bindings::compact_steps(m.steps.iter().map(|s| match *s {
            Step::Down(k) => Event::Down(k),
            Step::Up(k) => Event::Up(k),
            Step::WaitMs(ms) => Event::Delay(ms),
        })),
    }
}

fn save(config: &mut Config, items: Vec<Item>) {
    let old = std::mem::take(&mut config.macros);
    config.macros = items
        .into_iter()
        .map(|item| {
            let steps = bindings::expand_steps(&item.steps, Step::Down, Step::Up, Step::WaitMs);
            let base = old
                .iter()
                .find(|m| m.id == item.id)
                .cloned()
                .unwrap_or_else(|| Macro {
                    on: true,
                    ..Default::default()
                });
            Macro {
                id: item.id,
                name: item.name,
                steps,
                ..base
            }
        })
        .collect();
}

fn library(panel: &Panel, cx: &mut Cx) -> AnyView {
    panel
        .library
        .get_or_init(|| {
            let weak = cx.weak_entity();
            let items = panel.config.macros.iter().map(read).collect();
            ngine_ui::bindings::macro_library(
                ngine_ui::bindings::Library::Once,
                items,
                move |items, cx| {
                    let _ = weak.update(cx, |p, cx| p.edit(cx, |config| save(config, items)));
                },
                cx,
            )
        })
        .clone()
}

pub(crate) fn normalize(config: &mut Config) {
    let mut ids = std::collections::BTreeSet::new();
    let mut next = 1;
    for m in &mut config.macros {
        if m.id == 0 || !ids.insert(m.id) {
            while !ids.insert(next) {
                next += 1;
            }
            m.id = next;
        }
    }
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    if panel.is_audio() {
        return shortcuts(panel, cx).into_any_element();
    }
    let mut page = column().gap_3().child(library(panel, cx));
    if !panel.config.macros.is_empty() {
        let mut triggers = card(ngine_core::t!("steel.macro.trigger"));
        for (n, item) in panel.config.macros.iter().enumerate() {
            let mut line = row()
                .gap_2()
                .flex_wrap()
                .child(div().min_w_0().flex_1().child(item.name.clone()));
            for (i, key) in ["Ctrl", "Alt", "Shift"].into_iter().enumerate() {
                line = line.child(tile(
                    format!("modifier-{n}-{i}"),
                    key,
                    item.modifiers[i],
                    cx,
                    move |p, cx| {
                        p.edit(cx, |c| {
                            if let Some(m) = c.macros.get_mut(n) {
                                m.modifiers[i] = !m.modifiers[i];
                            }
                        })
                    },
                ));
            }
            line = line.child(toggle(
                format!("macro-on-{n}"),
                item.on,
                cx,
                move |p, cx| {
                    p.edit(cx, |c| {
                        if let Some(m) = c.macros.get_mut(n) {
                            m.on = !m.on;
                        }
                    })
                },
            ));
            triggers = triggers
                .child(line)
                .child(ngine_ui::bindings::trigger_picker(
                    &format!("trigger-{n}"),
                    item.trigger,
                    panel,
                    cx,
                    move |p, vk, cx| {
                        p.edit(cx, |c| {
                            if let Some(m) = c.macros.get_mut(n) {
                                m.trigger = vk;
                            }
                        });
                    },
                ));
            if panel.state.macro_errors.contains(&item.name) {
                triggers = triggers.child(warning(ngine_core::t!("steel.macro.occupied")));
            }
        }
        page = page.child(triggers);
    }
    page.child(shortcuts(panel, cx)).into_any_element()
}

fn shortcut_name(shortcut: &Shortcut) -> String {
    let mut name = String::new();
    for (on, key) in [
        (shortcut.ctrl, ngine_core::t!("steel.macro.ctrl")),
        (shortcut.alt, "Alt + "),
        (shortcut.shift, ngine_core::t!("steel.macro.shift")),
    ] {
        if on {
            name += key;
        }
    }
    name + &match shortcut.key {
        0x05 => ngine_core::t!("steel.macro.back").into(),
        0x06 => ngine_core::t!("steel.macro.forward").into(),
        key => vk_name(key),
    }
}

fn shortcuts(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let rows: Vec<_> = Action::ALL
        .iter()
        .filter(|(action, _)| (*action == Action::NextPage) != panel.is_audio())
        .enumerate()
        .map(|(n, (action, name))| {
            let action = *action;
            let known = panel.config.shortcuts.iter().find(|s| s.action == action);
            let goal = Goal::Shortcut(action);
            let waiting = panel.capture.as_ref().is_some_and(|c| c.goal == goal);
            let taken = panel.state.macro_errors.iter().any(|error| error == name);
            let text: SharedString = match known {
                _ if waiting => ngine_core::t!("steel.macro.press").into(),
                Some(shortcut) => shortcut_name(shortcut).into(),
                None => ngine_core::t!("steel.macro.unset").into(),
            };
            let ink = match known {
                _ if waiting => ACCENT,
                Some(_) => TEXT,
                None => TEXT_FAINT,
            };
            let note = match action {
                Action::PushToTalk => {
                    ngine_core::t!("steel.macro.talk")
                }
                _ => "",
            };
            row()
                .justify_between()
                .gap_4()
                .child(
                    column()
                        .min_w_0()
                        .child(ngine_core::i18n::label(name))
                        .children((!note.is_empty()).then(|| hint(note)))
                        .children(taken.then(|| warning(ngine_core::t!("steel.macro.taken")))),
                )
                .child(
                    row()
                        .flex_none()
                        .gap_1()
                        .child(
                            choice_style(row().id(("shortcut", n)), waiting)
                                .justify_center()
                                .min_w(px(190.0))
                                .h(px(32.0))
                                .px_3()
                                .font_family(DISPLAY)
                                .text_color(rgb(ink))
                                .on_click(cx.listener(move |panel, _, _, cx| {
                                    panel.capture(goal, cx);
                                }))
                                .child(text),
                        )
                        .child(icon_button(
                            format!("shortcut-clear-{n}"),
                            Icon::Close,
                            ngine_core::t!("steel.macro.clear"),
                            known.is_some(),
                            cx,
                            move |panel, cx| {
                                panel.capture = None;
                                panel.edit(cx, |c| c.shortcuts.retain(|s| s.action != action));
                            },
                        )),
                )
        })
        .collect();
    card(ngine_core::t!("steel.macro.shortcuts"))
        .child(hint(ngine_core::t!("steel.macro.choose")))
        .children(rows)
}

#[test]
fn legacy_triggers_survive_a_deletion_and_a_rename() {
    let mut config = Config::default();
    config.macros = [0x71, 0x72]
        .map(|trigger| Macro {
            trigger,
            on: true,
            ..Default::default()
        })
        .to_vec();
    normalize(&mut config);
    let mut second = read(&config.macros[1]);
    second.name = "renamed".into();
    save(&mut config, vec![second]);
    assert_eq!(config.macros[0].trigger, 0x72);
    assert!(config.macros[0].on);
}
