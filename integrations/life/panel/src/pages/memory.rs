//! Profile w pamięci myszy. Zmiany zbierają się w szkicu, a mysz zapisuje je
//! dopiero po naciśnięciu przycisku.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use lifengine_core::config::Shortcut;
use lifengine_core::gadget::{Effect, Gadget, Light};
use lifengine_core::keys::{hid, hid_name};
use lifengine_core::onboard::{Onboard, Press, Stored};
use lifengine_core::{Command, OnboardOrder};

use super::buttons::named;
use super::gadgets::{layers, levels, light_details};
use crate::capture::Goal;
use crate::field::text_field;
use crate::panel::Panel;
use crate::widgets::*;

/// Profil w trakcie zmian.
pub struct Draft {
    gadget: String,
    connection: u64,
    number: u8,
    pub stored: Stored,
}

impl Draft {
    pub fn belongs_to(&self, gadget: &Gadget) -> bool {
        self.gadget == gadget.id && self.connection == gadget.connection
    }

    fn press(&mut self, button: u8, shifted: bool, press: Press) {
        let list = if shifted {
            &mut self.stored.shifted
        } else {
            &mut self.stored.buttons
        };
        if let Some(place) = list.get_mut(usize::from(button)) {
            *place = press;
        }
    }

    /// Mysz pamięta kody HID, a nie kody Windows.
    pub fn press_key(&mut self, button: u8, shifted: bool, key: Shortcut) {
        if let Some(usage) = hid(key.key) {
            let bits = [(key.ctrl, 1), (key.shift, 2), (key.alt, 4)];
            let modifiers = bits.iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
            self.press(button, shifted, Press::Key { modifiers, usage });
        }
    }
}

const RATES: [(u16, &str); 4] = [
    (125, "125 Hz"),
    (250, "250 Hz"),
    (500, "500 Hz"),
    (1000, "1000 Hz"),
];

const CLICKS: [(Press, &str); 5] = [
    (Press::Mouse(1), "Mysz: lewy"),
    (Press::Mouse(2), "Mysz: prawy"),
    (Press::Mouse(3), "Mysz: środkowy"),
    (Press::Mouse(4), "Mysz: wstecz"),
    (Press::Mouse(5), "Mysz: dalej"),
];

const MEDIA: [(Press, &str); 6] = [
    (Press::Media(0xcd), "Odtwarzaj lub wstrzymaj"),
    (Press::Media(0xb5), "Następny utwór"),
    (Press::Media(0xb6), "Poprzedni utwór"),
    (Press::Media(0xe9), "Głośniej"),
    (Press::Media(0xea), "Ciszej"),
    (Press::Media(0xe2), "Wycisz dźwięk"),
];

pub fn section(panel: &Panel, gadget: &Gadget, cx: &mut Cx) -> Option<AnyElement> {
    let onboard = gadget
        .onboard
        .as_ref()
        .filter(|onboard| !onboard.profiles.is_empty())?;
    let connection = gadget.connection;
    let draft = panel
        .draft
        .as_ref()
        .filter(|draft| draft.belongs_to(gadget));
    let names: Vec<_> = onboard
        .profiles
        .iter()
        .enumerate()
        .map(|(n, stored)| {
            let id = gadget.id.clone();
            let name = match (&*stored.name, stored.on) {
                ("", true) => ngine_core::t!("life.memory.profile", n + 1),
                ("", false) => ngine_core::t!("life.memory.profile_off", n + 1),
                (name, true) => name.into(),
                (name, false) => ngine_core::t!("life.memory.name_off"),
            };
            let (number, stored) = (n as u8, stored.clone());
            let open = draft.is_some_and(|draft| draft.number == number);
            tile(
                format!("{id}-stored-{n}"),
                name,
                open,
                cx,
                move |panel, _| {
                    panel.capture = None;
                    panel.field = None;
                    panel.draft = (!open).then(|| Draft {
                        gadget: id.clone(),
                        connection,
                        number,
                        stored: stored.clone(),
                    });
                },
            )
        })
        .collect();
    let body = column()
        .gap_4()
        .child(divider())
        .child(card_title(ngine_core::t!("life.memory.title")))
        .child(hint(ngine_core::t!("life.memory.help")))
        .child(div().flex().flex_wrap().gap_2().children(names));
    let body = match draft {
        Some(draft) => body.children(editor(panel, gadget, onboard, draft, cx)),
        None => body,
    };
    let id = gadget.id.clone();
    let restore = onboard.backup.then(|| {
        row()
            .justify_between()
            .gap_4()
            .child(hint(ngine_core::t!("life.memory.backup")))
            .child(button(
                format!("{id}-restore"),
                ngine_core::t!("life.memory.restore"),
                true,
                cx,
                {
                    move |panel, _| {
                        panel.draft = None;
                        panel.send(Command::Onboard(
                            id.clone(),
                            connection,
                            OnboardOrder::Restore,
                        ));
                    }
                },
            ))
    });
    Some(body.children(restore).into_any_element())
}

/// Zmienia otwarty szkic.
fn change(panel: &mut Panel, cx: &mut Cx, change: impl FnOnce(&mut Stored)) {
    if let Some(draft) = &mut panel.draft {
        change(&mut draft.stored);
        cx.notify();
    }
}

fn editor(
    panel: &Panel,
    gadget: &Gadget,
    onboard: &Onboard,
    draft: &Draft,
    cx: &mut Cx,
) -> Vec<AnyElement> {
    let (id, number, stored) = (&gadget.id, draft.number, &draft.stored);
    let prefix = format!("{id}-stored-{number}");
    let mut list = vec![
        labeled(
            ngine_core::t!("life.memory.name"),
            text_field(
                format!("{prefix}-name"),
                &stored.name,
                ngine_core::t!("life.memory.untitled"),
                panel,
                cx,
                {
                    |panel, name, cx| {
                        change(panel, cx, |s| s.name = name.chars().take(23).collect())
                    }
                },
            ),
        )
        .into_any_element(),
        switch(
            format!("{prefix}-on"),
            ngine_core::t!("life.memory.enabled"),
            ngine_core::t!("life.memory.enabled_hint"),
            stored.on,
            cx,
            |panel, cx| change(panel, cx, |s| s.on = !s.on),
        ),
    ];
    // Szybsze myszy zapisują częstotliwość inaczej, a tego zapisu nie znamy.
    if gadget
        .rate
        .as_ref()
        .is_some_and(|dial| dial.options.iter().all(|rate| *rate <= 1000))
    {
        let options = RATES.iter().filter(|(rate, _)| {
            gadget
                .rate
                .as_ref()
                .is_some_and(|dial| dial.options.contains(rate))
        });
        let options: Vec<_> = options.copied().collect();
        let rates = choices(&format!("{prefix}-rate"), stored.rate, &options, cx, {
            |panel, rate, cx| change(panel, cx, |s| s.rate = rate)
        });
        list.push(labeled(ngine_core::t!("life.gadgets.rate"), rates).into_any_element());
    }
    if let Some(dial) = &gadget.dpi {
        let sliders = levels(&prefix, stored.dpi, dial, panel, cx, |panel, levels, cx| {
            change(panel, cx, |s| s.dpi = levels);
        });
        list.push(labeled(ngine_core::t!("life.gadgets.dpi"), sliders).into_any_element());
        let known = (0..stored.dpi.len()).filter(|n| stored.dpi[*n] != 0);
        let names = ["1", "2", "3", "4", "5"];
        let known: Vec<(u8, &str)> = known.map(|n| (n as u8, names[n])).collect();
        let usual = choices(&format!("{prefix}-usual"), stored.usual, &known, cx, {
            |panel, level, cx| change(panel, cx, |s| s.usual = level)
        });
        let shift = choices(&format!("{prefix}-shift"), stored.shift, &known, cx, {
            |panel, level, cx| change(panel, cx, |s| s.shift = level)
        });
        list.push(
            div()
                .grid()
                .grid_cols(2)
                .gap_x_6()
                .child(labeled(ngine_core::t!("life.memory.start"), usual))
                .child(labeled(ngine_core::t!("life.memory.shift"), shift))
                .into_any_element(),
        );
    }
    if let Some(light) = stored.light.filter(|_| !gadget.effects.is_empty()) {
        let set = |panel: &mut Panel, light: Light, cx: &mut Cx| {
            change(panel, cx, |s| s.light = Some(light));
        };
        let known: Vec<_> = Effect::ALL
            .into_iter()
            .filter(|effect| gadget.effects.contains(effect))
            .map(|effect| (effect, effect.label()))
            .collect();
        let effects = tiles(&format!("{prefix}-effect"), light.effect, &known, cx, {
            move |panel, effect, cx| set(panel, Light { effect, ..light }, cx)
        });
        list.push(labeled(ngine_core::t!("life.gadgets.lighting"), effects).into_any_element());
        list.extend(light_details(&prefix, light, true, panel, cx, set));
    }
    if onboard.shift {
        list.push(layers(&prefix, panel, cx));
    }
    let shifted = onboard.shift && panel.shifted;
    let presses = if shifted {
        &stored.shifted
    } else {
        &stored.buttons
    };
    let rows: Vec<_> = presses
        .iter()
        .enumerate()
        .map(|(n, press)| {
            row()
                .gap_3()
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .w(px(90.0))
                        .child(SharedString::from(ngine_core::t!(
                            "life.memory.button",
                            n + 1
                        ))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(press_select(n as u8, shifted, *press, panel, cx)),
                )
        })
        .collect();
    list.push(
        div()
            .grid()
            .grid_cols(2)
            .gap_x_6()
            .gap_y_2()
            .children(rows)
            .into_any_element(),
    );
    list.push(finish(gadget, onboard, draft, cx));
    list
}

fn finish(gadget: &Gadget, onboard: &Onboard, draft: &Draft, cx: &mut Cx) -> AnyElement {
    let connection = gadget.connection;
    let number = draft.number;
    let saved = onboard.profiles.get(usize::from(number));
    let changed = saved != Some(&draft.stored);
    let trouble = draft.stored.trouble();
    let (save, undo, wear) = (gadget.id.clone(), saved.cloned(), gadget.id.clone());
    let id = format!("{}-stored-{number}", gadget.id);
    column()
        .gap_3()
        .children(trouble.map(warning))
        .child(
            row()
                .gap_3()
                .child(button_with(
                    format!("{id}-save"),
                    Icon::Check,
                    ngine_core::t!("life.memory.save"),
                    changed && trouble.is_none(),
                    cx,
                    move |panel, _| {
                        if let Some(draft) = &panel.draft
                            && draft.gadget == save
                            && draft.connection == connection
                            && draft.number == number
                        {
                            let order = OnboardOrder::Save(number, Box::new(draft.stored.clone()));
                            panel.send(Command::Onboard(save.clone(), connection, order));
                        }
                    },
                ))
                .child(button(
                    format!("{id}-undo"),
                    ngine_core::t!("life.memory.undo"),
                    changed,
                    cx,
                    {
                        move |panel, cx| {
                            if let Some(saved) = undo.clone() {
                                change(panel, cx, |s| *s = saved);
                            }
                        }
                    },
                ))
                .child(button(
                    format!("{id}-use"),
                    ngine_core::t!("life.memory.use"),
                    !changed,
                    cx,
                    {
                        move |panel, _| {
                            panel.send(Command::Onboard(
                                wear.clone(),
                                connection,
                                OnboardOrder::Use(number),
                            ));
                        }
                    },
                )),
        )
        .child(hint(ngine_core::t!("life.memory.warning")))
        .into_any_element()
}

enum Choice {
    Press(Press),
    /// Następny naciśnięty klawisz.
    Key,
}

fn options() -> Vec<(SharedString, Choice)> {
    let mut options: Vec<(SharedString, Choice)> = vec![
        (
            ngine_core::t!("life.memory.none").into(),
            Choice::Press(Press::Nothing),
        ),
        (ngine_core::t!("life.buttons.shortcut").into(), Choice::Key),
    ];
    let special = Press::SPECIAL.map(|(code, name)| (Press::Special(code), name));
    let all = CLICKS.into_iter().chain(special).chain(MEDIA);
    options.extend(
        all.map(|(press, name)| (ngine_core::i18n::label(name).into(), Choice::Press(press))),
    );
    options
}

fn press_name(press: Press) -> String {
    match press {
        Press::Key { modifiers, usage } => {
            let names = [
                "Ctrl",
                "Shift",
                "Alt",
                "Win",
                ngine_core::t!("life.keys.right_ctrl"),
                ngine_core::t!("life.keys.right_shift"),
                ngine_core::t!("life.keys.right_alt"),
                ngine_core::t!("life.keys.right_win"),
            ];
            let held = names
                .iter()
                .enumerate()
                .filter(|(n, _)| modifiers >> n & 1 == 1);
            let mut parts: Vec<String> = held.map(|(_, name)| name.to_string()).collect();
            parts.extend((usage != 0).then(|| hid_name(usage)));
            parts.join(" + ")
        }
        Press::Nothing => ngine_core::t!("life.memory.none").into(),
        Press::Other(_) => ngine_core::t!("life.memory.unknown").into(),
        Press::Special(code) => named(&Press::SPECIAL, &code).into(),
        Press::Mouse(_) | Press::Media(_) => {
            let known = CLICKS
                .iter()
                .chain(&MEDIA)
                .find(|(known, _)| *known == press);
            match (known, press) {
                (Some((_, name)), _) => ngine_core::i18n::label(name).to_string(),
                (None, Press::Mouse(n)) => ngine_core::t!("life.mouse.button"),
                _ => ngine_core::t!("life.media.other").into(),
            }
        }
    }
}

fn press_select(button: u8, shifted: bool, press: Press, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let goal = Goal::Press(button, shifted);
    let waiting = panel.capture.as_ref().is_some_and(|c| c.goal == goal);
    let current = if waiting {
        ngine_core::t!("life.buttons.capture").into()
    } else {
        press_name(press)
    };
    let options = options();
    let names = options.iter().map(|(name, _)| name.clone()).collect();
    select(
        format!("press-{button}"),
        "",
        current,
        names,
        panel,
        cx,
        move |panel, n, cx| match options[n].1 {
            Choice::Key => panel.capture(goal.clone(), cx),
            Choice::Press(press) => {
                if let Some(draft) = &mut panel.draft {
                    draft.press(button, shifted, press);
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_reads_the_same_on_the_list_and_after_picking() {
        for (name, choice) in options() {
            if let Choice::Press(press) = choice {
                assert_eq!(press_name(press), name.to_string());
            }
        }
    }

    #[test]
    fn a_captured_shortcut_uses_the_codes_the_mouse_knows() {
        let stored = Stored {
            buttons: vec![Press::Mouse(1), Press::Nothing],
            ..Default::default()
        };
        let mut draft = Draft {
            gadget: String::new(),
            connection: 1,
            number: 0,
            stored,
        };
        draft.press_key(
            1,
            false,
            Shortcut {
                key: 0x43,
                ctrl: true,
                alt: true,
                shift: false,
            },
        );
        assert_eq!(
            draft.stored.buttons[1],
            Press::Key {
                modifiers: 5,
                usage: 6
            }
        );
        assert_eq!(press_name(draft.stored.buttons[1]), "Ctrl + Alt + C");
        // Klawisz bez kodu HID niczego nie zmienia, tak samo jak zły numer.
        draft.press_key(
            0,
            false,
            Shortcut {
                key: 0xff,
                ..Default::default()
            },
        );
        draft.press_key(
            9,
            true,
            Shortcut {
                key: 0x43,
                ..Default::default()
            },
        );
        assert_eq!(draft.stored.buttons[0], Press::Mouse(1));
    }
}
