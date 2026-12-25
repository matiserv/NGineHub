//! Makra: nagrane sekwencje klawiszy.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px};
use lifengine_core::config::{Repeat, Step};
use lifengine_core::keys::vk_name;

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
        ngine_core::t!("life.macros.new"),
        cx,
        |panel, cx| {
            panel.edit(cx, |c| {
                c.new_macro();
            });
        },
    );
    column()
        .gap_4()
        .child(
            heading(
                ngine_core::t!("life.macros.title"),
                ngine_core::t!("life.macros.help"),
            )
            .child(add),
        )
        .child(
            card(ngine_core::t!("life.macros.how")).child(hint(ngine_core::t!("life.macros.hint"))),
        )
        .children(entries)
        .into_any_element()
}

fn entry(panel: &Panel, n: usize, cx: &mut Cx) -> impl IntoElement + use<> {
    let entry = &panel.config.macros[n];
    let id = entry.id;
    let recording = panel.capture.as_ref().filter(|c| c.goal == Goal::Steps(id));
    let steps = describe(recording.map_or(&entry.steps, |capture| &capture.steps));
    let recording = recording.is_some();
    let record = if recording {
        button(
            "macro-stop",
            ngine_core::t!("life.macros.stop"),
            true,
            cx,
            |panel, cx| {
                panel.finish_recording(cx);
            },
        )
    } else {
        button_with(
            format!("macro-record-{id}"),
            Icon::Record,
            ngine_core::t!("life.macros.record"),
            true,
            cx,
            move |panel, cx| panel.capture(Goal::Steps(id), cx),
        )
    };
    panel_box()
        .child(
            row()
                .justify_between()
                .gap_3()
                .child(div().w(px(280.0)).child(text_field(
                    format!("macro-name-{id}"),
                    &entry.name,
                    ngine_core::t!("life.macros.name"),
                    panel,
                    cx,
                    move |panel, name, cx| {
                        panel.edit(cx, |c| {
                            if let Some(entry) = c.macros.iter_mut().find(|m| m.id == id) {
                                entry.name = name;
                            }
                        });
                    },
                )))
                .child(choices(
                    &format!("macro-repeat-{id}"),
                    entry.repeat,
                    &Repeat::ALL,
                    cx,
                    move |panel, repeat, cx| {
                        panel.edit(cx, |c| {
                            if let Some(entry) = c.macros.iter_mut().find(|m| m.id == id) {
                                entry.repeat = repeat;
                            }
                        });
                    },
                )),
        )
        .child(hint(match (steps.is_empty(), recording) {
            (true, true) => ngine_core::t!("life.macros.recording").into(),
            (true, false) => ngine_core::t!("life.macros.empty").into(),
            _ => steps,
        }))
        .child(div().flex().gap_2().child(record).child(button(
            format!("macro-delete-{id}"),
            ngine_core::t!("life.games.remove"),
            !recording,
            cx,
            move |panel, cx| {
                panel.capture = None;
                panel.edit(cx, |c| c.remove_macro(id));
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
            [Step::Down(a), ..] => parts.push(ngine_core::t!("life.macros.down", vk_name(a))),
            [Step::Up(a), ..] => parts.push(ngine_core::t!("life.macros.up", vk_name(a))),
            [Step::WaitMs(ms), ..] => parts.push(format!("{ms} ms")),
            [] => {}
        }
        n += 1;
    }
    let more = parts.len().saturating_sub(SHOWN);
    parts.truncate(SHOWN);
    let mut text = parts.join(", ");
    if more > 0 {
        text += &ngine_core::t!("life.macros.more");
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
            (
                "Appui sur Ctrl, 30 ms, C, Relâchement de Ctrl",
                "et 6 de plus",
            ),
        ][ngine_core::i18n::language() as usize];
        assert_eq!(describe(&steps), expected);
        assert!(describe(&[Step::WaitMs(1); 30]).ends_with(more));
        assert_eq!(describe(&[]), "");
    }
}
