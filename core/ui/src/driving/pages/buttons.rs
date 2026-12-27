//! Co robią przyciski kierownicy.

use crate::driving::Config;
use gpui::{
    AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px,
    rgb,
};
use ngine_core::driving::{Action, Dpi, Media, MouseButton, Shortcut};
use ngine_core::keys::vk_name;

use super::profile_select;
use crate::driving::Advice;
use crate::driving::capture::Goal;
use crate::driving::{Cx, Panel};
use crate::widgets::*;

pub(super) fn macro_link(cx: &mut Cx) -> Option<AnyElement> {
    crate::in_hub(cx).then(|| {
        button(
            "driving-macros",
            ngine_core::t!("binding_editor.macros"),
            true,
            cx,
            |panel, cx| {
                crate::macro_page::open_brand(panel.source.integration.id, cx);
            },
        )
    })
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let held = super::wheel::sample(panel).map(|report| report.buttons);
    let status = match held {
        Ok(mask) => format!(
            "{} · {} {}",
            ngine_core::t!("measurement.live"),
            ngine_core::t!("measurement.pressed"),
            mask.count_ones()
        ),
        Err(missing) => missing.label().to_owned(),
    };
    let rows: Vec<_> = (0..panel.source.button_count.min(32))
        .map(|button| {
            entry(
                panel,
                button,
                held.ok().map(|mask| mask >> button & 1 == 1),
                cx,
            )
        })
        .collect();
    let layers = [
        (false, ngine_core::t!("life.buttons.default")),
        (true, panel.advice(Advice::ShiftLayer)),
    ];
    column()
        .gap_4()
        .children(macro_link(cx))
        .child(heading(
            ngine_core::t!("life.buttons.title"),
            ngine_core::t!("life.buttons.help"),
        ))
        .child(
            card(ngine_core::t!("life.buttons.layer"))
                .child(profile_select("buttons-profile", panel, cx))
                .child(choices(
                    "buttons-layer",
                    panel.shifted,
                    &layers,
                    cx,
                    |panel, on, _| {
                        panel.shifted = on;
                        panel.capture = None;
                    },
                ))
                .child(hint(panel.advice(Advice::ShiftHint)))
                .child(divider())
                .child(switch(
                    "buttons-hide",
                    ngine_core::t!("life.buttons.hide"),
                    ngine_core::t!("life.buttons.hide_hint"),
                    panel.profile().hide,
                    cx,
                    |panel, cx| panel.edit_profile(cx, |p| p.hide = !p.hide),
                )),
        )
        .child(
            card(ngine_core::t!("life.buttons.bindings"))
                .child(hint(status))
                .child(div().grid().grid_cols(2).gap_x_6().gap_y_2().children(rows)),
        )
        .into_any_element()
}

fn entry(panel: &Panel, button: u8, held: Option<bool>, cx: &mut Cx) -> impl IntoElement + use<> {
    let shifted = panel.shifted;
    let mut bindings = panel.profile().bindings.iter();
    let action = bindings
        .find(|b| (b.button, b.shifted) == (button, shifted))
        .map(|b| &b.action);
    row()
        .gap_3()
        .min_w_0()
        .child(
            row()
                .flex_none()
                .gap_2()
                .w(px(136.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(14.))
                        .text_color(rgb(if held == Some(true) { GOOD } else { TEXT_DIM }))
                        .child(match held {
                            Some(true) => "●",
                            Some(false) => "○",
                            None => "—",
                        }),
                )
                .child(
                    div()
                        .when(held != Some(true), |this| this.text_color(rgb(TEXT_DIM)))
                        .child((panel.source.button_name)(button)),
                ),
        )
        .child(div().flex_1().min_w_0().child(action_select(
            Goal::Button(button, shifted),
            action,
            false,
            panel,
            cx,
        )))
}

/// Wybór akcji dla przycisku. Czułość zmieniają tylko przyciski myszy.
pub fn action_select(
    goal: Goal,
    action: Option<&Action>,
    is_mouse: bool,
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    let waiting = panel.capture.as_ref().is_some_and(|c| c.goal == goal);
    let current: SharedString = match action {
        _ if waiting => ngine_core::t!("life.buttons.capture").into(),
        Some(action) => action_name(&panel.config, action, panel.source.modifier).into(),
        None => ngine_core::t!("life.buttons.unchanged").into(),
    };
    let options = options(&panel.config, is_mouse, panel.source.modifier);
    let names = options.iter().map(|(name, _)| name.clone()).collect();
    let id = format!("action-{goal:?}");
    select(
        id,
        "",
        current,
        names,
        panel,
        cx,
        move |panel, n, cx| match &options[n].1 {
            Choice::Key => panel.capture(goal.clone(), cx),
            Choice::File => {
                let goal = goal.clone();
                panel.choose_file(cx, move |panel, path, cx| {
                    panel.assign(&goal, Some(Action::Open(path)), cx);
                });
            }
            Choice::Action(action) => panel.assign(&goal, action.clone(), cx),
        },
    )
}

enum Choice {
    Action(Option<Action>),
    /// Następny naciśnięty klawisz.
    Key,
    /// Plik wybrany w oknie Windows.
    File,
}

fn options(config: &Config, is_mouse: bool, modifier: &'static str) -> Vec<(SharedString, Choice)> {
    let mut options: Vec<(SharedString, Choice)> = vec![
        (
            ngine_core::t!("life.buttons.unchanged").into(),
            Choice::Action(None),
        ),
        (ngine_core::t!("life.buttons.shortcut").into(), Choice::Key),
        (modifier.into(), Choice::Action(Some(Action::Shift))),
    ];
    let action = |name: String, action| (name.into(), Choice::Action(Some(action)));
    if is_mouse {
        options.extend(
            Dpi::ALL
                .map(|(dpi, name)| action(ngine_core::i18n::label(name).into(), Action::Dpi(dpi))),
        );
    }
    options.extend(
        config
            .macros
            .iter()
            .map(|m| action(macro_name(&m.name), Action::Macro(m.id))),
    );
    options.extend(
        MouseButton::ALL
            .map(|(b, name)| action(ngine_core::i18n::label(name).into(), Action::Mouse(b))),
    );
    options.extend(
        Media::ALL.map(|(m, name)| action(ngine_core::i18n::label(name).into(), Action::Media(m))),
    );
    options.push((ngine_core::t!("life.buttons.file").into(), Choice::File));
    options
}

fn macro_name(name: &str) -> String {
    ngine_core::t!("life.buttons.macro")
}

fn action_name(config: &Config, action: &Action, modifier: &'static str) -> String {
    match action {
        Action::Key(shortcut) => shortcut_name(*shortcut),
        Action::Shift => modifier.into(),
        Action::Macro(id) => {
            let known = config.macros.iter().find(|m| m.id == *id);
            known.map_or(ngine_core::t!("life.buttons.deleted").into(), |m| {
                macro_name(&m.name)
            })
        }
        Action::Mouse(button) => named(&MouseButton::ALL, button).into(),
        Action::Media(media) => named(&Media::ALL, media).into(),
        Action::Dpi(dpi) => named(&Dpi::ALL, dpi).into(),
        Action::Open(path) => {
            let name = path.file_name().unwrap_or(path.as_os_str());
            ngine_core::t!("life.buttons.open", name.to_string_lossy())
        }
    }
}

pub fn named<T: PartialEq>(all: &[(T, &'static str)], value: &T) -> &'static str {
    all.iter()
        .find(|(known, _)| known == value)
        .map_or("", |(_, name)| ngine_core::i18n::label(name))
}

fn shortcut_name(shortcut: Shortcut) -> String {
    let parts = [
        (shortcut.ctrl, "Ctrl + "),
        (shortcut.alt, "Alt + "),
        (shortcut.shift, "Shift + "),
    ];
    let held: String = parts
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name)
        .collect();
    held + &vk_name(shortcut.key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_reads_the_same_on_the_list_and_after_picking() {
        let mut config = Config::default();
        config.new_macro();
        for (name, choice) in options(&config, true, "Fn") {
            if let Choice::Action(Some(action)) = choice {
                assert_eq!(action_name(&config, &action, "Fn"), name.to_string());
            }
        }
        let shortcut = Shortcut {
            key: 0x41,
            ctrl: true,
            alt: false,
            shift: true,
        };
        assert_eq!(shortcut_name(shortcut), "Ctrl + Shift + A");
        assert_eq!(
            action_name(&config, &Action::Open("a.exe".into()), "Fn"),
            ngine_core::t!("life.buttons.open", "a.exe")
        );
    }
}
