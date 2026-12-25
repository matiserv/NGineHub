//! Skróty działające wszędzie oraz makra klawiatury i myszy.

use gpui::{
    AnyElement, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px, rgb,
};
use steelngine_core::config::{Action, Macro, Shortcut, Step};
use steelngine_core::keys::{EXTRA, extra_vk, vk_name};

use crate::capture::Goal;
use crate::field::text_field;
use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let entries: Vec<_> = (0..panel.config.macros.len())
        .map(|n| entry(panel, n, cx).into_any_element())
        .collect();
    let add = primary(
        "macro-add",
        Icon::Plus,
        ngine_core::t!("steel.macro.new"),
        cx,
        |panel, cx| {
            panel.edit(cx, |c| {
                let taken = |n: &usize| {
                    let name = ngine_core::t!("steel.macro.index");
                    c.macros.iter().any(|m| m.name == name)
                };
                let number = (1..).find(|n| !taken(n)).unwrap_or(1);
                c.macros.push(Macro {
                    name: ngine_core::t!("steel.macro.number"),
                    on: true,
                    trigger: 0,
                    steps: Vec::new(),
                });
            });
        },
    );
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("steel.panel.shortcuts"),
            ngine_core::t!("steel.macro.info"),
        ))
        .child(shortcuts(panel, cx))
        .child(
            card_with(ngine_core::t!("steel.macro.title"), add)
                .child(hint(ngine_core::t!("steel.macro.warning")))
                .child(hint(ngine_core::t!("steel.mouse.macro_hint"))),
        )
        .children(entries)
        .into_any_element()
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
                            row()
                                .id(("shortcut", n))
                                .justify_center()
                                .min_w(px(190.0))
                                .h(px(34.0))
                                .px_3()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(if waiting { ACCENT } else { LINE }))
                                .bg(rgb(BACKGROUND))
                                .font_family(DISPLAY)
                                .text_color(rgb(ink))
                                .cursor_pointer()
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

fn entry(panel: &Panel, n: usize, cx: &mut Cx) -> impl IntoElement + use<> {
    let entry = &panel.config.macros[n];
    let goal = panel.capture.as_ref().map(|c| c.goal);
    let recording = goal == Some(Goal::Steps(n));
    let trigger: SharedString = if goal == Some(Goal::Trigger(n)) {
        ngine_core::t!("steel.macro.press").into()
    } else if entry.trigger == 0 {
        ngine_core::t!("steel.macro.unselected").into()
    } else {
        vk_name(entry.trigger).into()
    };
    let mut names: Vec<SharedString> = vec![ngine_core::t!("steel.macro.key").into()];
    names.extend(EXTRA.map(|n| format!("F{n}").into()));
    let steps = match &panel.capture {
        Some(capture) if recording => describe(&capture.steps),
        _ => describe(&entry.steps),
    };
    let taken = panel.state.macro_errors.contains(&entry.name);
    let record = if recording {
        button(
            "macro-stop",
            ngine_core::t!("steel.macro.stop"),
            true,
            cx,
            |panel, cx| {
                panel.finish_recording(cx);
            },
        )
    } else {
        button(
            format!("macro-record-{n}"),
            ngine_core::t!("steel.macro.record"),
            true,
            cx,
            move |panel, cx| panel.capture(Goal::Steps(n), cx),
        )
    };
    panel_box()
        .child(
            row()
                .justify_between()
                .gap_3()
                .child(div().w(px(280.0)).child(text_field(
                    format!("macro-name-{n}"),
                    &entry.name,
                    ngine_core::t!("steel.macro.name"),
                    panel,
                    cx,
                    move |panel, name, cx| {
                        panel.edit(cx, |c| {
                            if let Some(entry) = c.macros.get_mut(n) {
                                entry.name = name;
                            }
                        });
                    },
                )))
                .child(toggle(
                    format!("macro-on-{n}"),
                    entry.on,
                    cx,
                    move |panel, cx| {
                        panel.edit(cx, |c| c.macros[n].on = !c.macros[n].on);
                    },
                )),
        )
        .child(select(
            format!("macro-trigger-{n}"),
            ngine_core::t!("steel.macro.trigger"),
            trigger,
            names,
            panel,
            cx,
            move |panel, pick, cx| match pick {
                0 => panel.capture(Goal::Trigger(n), cx),
                pick => panel.edit(cx, |c| {
                    c.macros[n].trigger = extra_vk(EXTRA.start() + pick as u16 - 1);
                }),
            },
        ))
        .children(taken.then(|| warning(ngine_core::t!("steel.macro.occupied"))))
        .child(hint(match (steps.is_empty(), recording) {
            (true, true) => ngine_core::t!("steel.macro.recording").into(),
            (true, false) => ngine_core::t!("steel.macro.empty").into(),
            _ => steps,
        }))
        .child(div().flex().gap_2().child(record).child(button(
            format!("macro-delete-{n}"),
            ngine_core::t!("steel.macro.delete"),
            !recording,
            cx,
            move |panel, cx| {
                panel.capture = None;
                panel.edit(cx, |c| drop(c.macros.remove(n)));
            },
        )))
}

/// Naciśnięcie i puszczenie bez niczego pomiędzy pokazujemy jako jeden klawisz.
fn describe(steps: &[Step]) -> String {
    const SHOWN: usize = 24;
    let mut parts = Vec::new();
    let mut n = 0;
    while n < steps.len() {
        match steps[n..] {
            [Step::Down(a), Step::WaitMs(_), Step::Up(b), ..] if a == b => {
                parts.push(vk_name(a));
                n += 3;
                continue;
            }
            [Step::Down(a), ..] => parts.push(ngine_core::t!("steel.macro.down", vk_name(a))),
            [Step::Up(a), ..] => parts.push(ngine_core::t!("steel.macro.up", vk_name(a))),
            [Step::WaitMs(ms), ..] => parts.push(format!("{ms} ms")),
            [] => {}
        }
        n += 1;
    }
    let more = parts.len().saturating_sub(SHOWN);
    parts.truncate(SHOWN);
    let mut text = parts.join(", ");
    if more > 0 {
        text += &ngine_core::t!("steel.macro.more");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_read_like_a_sentence() {
        let steps = [
            Step::Down(0xa2),
            Step::WaitMs(30),
            Step::Down(0x43),
            Step::WaitMs(40),
            Step::Up(0x43),
            Step::Up(0xa2),
        ];
        let (expected, more) = [
            ("Ctrl w dół, 30 ms, C, Ctrl w górę", "i jeszcze 6"),
            ("Ctrl down, 30 ms, C, Ctrl up", "and 6 more"),
            ("Ctrl drücken, 30 ms, C, Ctrl loslassen", "und 6 weitere"),
            ("Appuyer sur Ctrl, 30 ms, C, Relâcher Ctrl", "et 6 autres"),
        ][ngine_core::i18n::language() as usize];
        assert_eq!(describe(&steps), expected);
        assert!(describe(&[Step::WaitMs(1); 30]).ends_with(more));
        assert_eq!(describe(&[]), "");
    }
}
