//! Profile w pamięci myszy: nazwa, włączanie, skróty klawiszy i warstwa
//! modyfikator. Czułość, częstotliwość i światła zmienia wspólny panel. Zmiany
//! zbierają się w szkicu, a mysz zapisuje je dopiero po naciśnięciu przycisku.

use crate::driving::Gadget;
use crate::driving::OnboardOrder;
use crate::driving::{Lock, Onboard, Press, Stored};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use ngine_core::device::{MouseButton, Setting};
use ngine_core::driving::ProfileTarget;
use ngine_core::driving::Shortcut;
use ngine_core::keys::{hid, hid_name};

use super::buttons::named;
use super::gadgets::layers;
use crate::driving::Advice;
use crate::driving::capture::Goal;
use crate::driving::{Cx, Panel};
use crate::field::text_field;
use crate::widgets::*;

/// Profil w trakcie zmian.
pub struct Draft {
    gadget: String,
    connection: u64,
    number: u8,
    target: Option<ProfileTarget>,
    /// Profil, od którego zaczęły się zmiany.
    base: Stored,
    stored: Stored,
}

impl Draft {
    /// Ten sam profil zmienia też wspólny panel. Czego tu nie ruszono, to
    /// bierzemy z myszy, żeby zapis nie cofnął tamtych zmian.
    pub fn follow(&mut self, gadgets: &[Gadget]) {
        let gadget = gadgets.iter().find(|gadget| self.belongs_to(gadget));
        let onboard = gadget.and_then(|gadget| gadget.onboard.as_ref());
        let Some(now) = onboard.and_then(|o| o.profiles.get(usize::from(self.number))) else {
            return;
        };
        let (mine, base) = (&self.stored, &self.base);
        self.stored = Stored {
            on: merged(&mine.on, &base.on, &now.on),
            name: merged(&mine.name, &base.name, &now.name),
            shift: merged(&mine.shift, &base.shift, &now.shift),
            buttons: merged_presses(&mine.buttons, &base.buttons, &now.buttons),
            shifted: merged_presses(&mine.shifted, &base.shifted, &now.shifted),
            ..now.clone()
        };
        self.base = now.clone();
    }

    pub fn belongs_to(&self, gadget: &Gadget) -> bool {
        self.gadget == gadget.id
            && self.connection == gadget.connection
            && self.target
                == gadget
                    .onboard
                    .as_ref()
                    .and_then(|memory| memory.target(self.number))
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

fn merged<T: Clone + PartialEq>(mine: &T, base: &T, now: &T) -> T {
    if mine == base { now } else { mine }.clone()
}

fn merged_presses(mine: &[Press], base: &[Press], now: &[Press]) -> Vec<Press> {
    let ours = mine.iter().zip(base);
    ours.zip(now)
        .map(|((mine, base), now)| merged(mine, base, now))
        .collect()
}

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

pub fn page(panel: &Panel, gadget: &Gadget, cx: &mut Cx) -> Option<gpui::Div> {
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
            let name = if stored.unreadable {
                format!(
                    "{} · {}",
                    name,
                    ngine_core::t!("life.error.profile_corrupt")
                )
            } else {
                name
            };
            let (number, stored) = (n as u8, stored.clone());
            let target = onboard.target(number);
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
                        target,
                        base: stored.clone(),
                        stored: stored.clone(),
                    });
                },
            )
        })
        .collect();
    let help = match onboard.lock {
        Some(Lock::Format) => panel.advice(Advice::LockedFormat),
        Some(Lock::Empty) => panel.advice(Advice::NoProfiles),
        None => panel.advice(Advice::Onboard),
    };
    let body = card(ngine_core::t!("life.memory.title"))
        .child(hint(help))
        .child(div().flex().flex_wrap().gap_2().children(names));
    let locked = onboard.lock.is_some();
    let body = match draft {
        Some(draft) if draft.base.unreadable => {
            body.child(hint(ngine_core::t!("life.error.profile_corrupt")))
        }
        Some(draft) if locked => {
            body.children(contents(onboard, &draft.base, panel.source.special))
        }
        Some(draft) => body.children(editor(panel, gadget, onboard, draft, cx)),
        None => body,
    };
    let id = gadget.id.clone();
    let restore = (onboard.backup && !locked).then(|| {
        row()
            .justify_between()
            .gap_4()
            .child(hint(panel.advice(Advice::Backup)))
            .child(button(
                format!("{id}-restore"),
                ngine_core::t!("life.memory.restore"),
                true,
                cx,
                {
                    move |panel, _| {
                        panel.draft = None;
                        panel.order_memory(id.clone(), connection, OnboardOrder::Restore);
                    }
                },
            ))
    });
    Some(body.children(restore))
}

/// Profil z osobną częstotliwością dla odbiornika i kabla.
fn rates(stored: &Stored) -> Option<String> {
    let known = |rate: u16| match rate {
        0 => "?".into(),
        rate => rate.to_string(),
    };
    let (receiver, cable) = (known(stored.rate), known(stored.wired?));
    Some(ngine_core::t!("life.memory.rates"))
}

/// Zawartość profilu, którego nie zmieniamy.
fn contents(onboard: &Onboard, stored: &Stored, special: &[(u8, &'static str)]) -> Vec<AnyElement> {
    let used = stored.dpi.iter().filter(|dpi| **dpi != 0);
    let levels = used.map(u16::to_string).collect::<Vec<_>>().join(", ");
    let mut list = vec![hint(ngine_core::t!("life.memory.levels")).into_any_element()];
    list.extend(rates(stored).map(|rates| hint(rates).into_any_element()));
    let rows = stored.buttons.iter().zip(onboard.names.iter().copied());
    let rows = rows.map(|(press, name)| {
        let action = div().flex_1().min_w_0();
        press_row(name, action.child(press_name(*press, special)))
    });
    list.push(presses(rows).into_any_element());
    list
}

fn presses(rows: impl Iterator<Item = gpui::Div>) -> gpui::Div {
    div().grid().grid_cols(2).gap_x_6().gap_y_2().children(rows)
}

fn press_row(name: MouseButton, action: gpui::Div) -> gpui::Div {
    let label = SharedString::from(Setting::Button(name).label());
    row()
        .gap_3()
        .min_w_0()
        .child(div().flex_none().w(px(120.0)).child(label))
        .child(action)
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
    let max_len = panel.source.max_profile_name;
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
                    move |panel, name, cx| {
                        change(panel, cx, |s| s.name = name.chars().take(max_len).collect())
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
    if gadget.dpi {
        let names = ["1", "2", "3", "4", "5"];
        let used = names.into_iter().zip(stored.dpi).zip(0u8..);
        let known: Vec<(u8, &str)> = used
            .filter(|((_, dpi), _)| *dpi != 0)
            .map(|((name, _), level)| (level, name))
            .collect();
        let shift = choices(&format!("{prefix}-shift"), stored.shift, &known, cx, {
            |panel, level, cx| change(panel, cx, |s| s.shift = level)
        });
        list.push(labeled(ngine_core::t!("life.memory.shift"), shift).into_any_element());
    }
    list.extend(rates(stored).map(|rates| hint(rates).into_any_element()));
    if onboard.shift {
        list.push(layers(&prefix, panel, cx));
    }
    let shifted = onboard.shift && panel.shifted;
    let layer = if shifted {
        &stored.shifted
    } else {
        &stored.buttons
    };
    let rows = layer.iter().zip(onboard.names.iter().copied()).enumerate();
    let rows = rows.map(|(n, (press, name))| {
        let action = div().flex_1().min_w_0();
        let choice = press_select(n as u8, shifted, *press, panel, cx);
        press_row(name, action.child(choice))
    });
    list.push(presses(rows).into_any_element());
    list.push(finish(panel, gadget, onboard, draft, cx));
    list
}

fn finish(
    panel: &Panel,
    gadget: &Gadget,
    onboard: &Onboard,
    draft: &Draft,
    cx: &mut Cx,
) -> AnyElement {
    let connection = gadget.connection;
    let number = draft.number;
    let target = draft.target;
    let saved = onboard.profiles.get(usize::from(number));
    let changed = saved != Some(&draft.stored);
    let trouble = draft.stored.trouble();
    let (save, undo) = (gadget.id.clone(), saved.cloned());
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
                    changed && trouble.is_none() && target.is_some() && !panel.saving_memory,
                    cx,
                    move |panel, _| {
                        if let Some(draft) = &panel.draft
                            && draft.gadget == save
                            && draft.connection == connection
                            && draft.number == number
                            && let Some(target) = target
                            && draft.target == Some(target)
                        {
                            let order = OnboardOrder::Save(target, Box::new(draft.stored.clone()));
                            panel.order_memory(save.clone(), connection, order);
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

fn options(special: &[(u8, &'static str)]) -> Vec<(SharedString, Choice)> {
    let mut options: Vec<(SharedString, Choice)> = vec![
        (
            ngine_core::t!("life.memory.none").into(),
            Choice::Press(Press::Nothing),
        ),
        (ngine_core::t!("life.buttons.shortcut").into(), Choice::Key),
    ];
    let special = special
        .iter()
        .copied()
        .map(|(code, name)| (Press::Special(code), name));
    let all = CLICKS.into_iter().chain(special).chain(MEDIA);
    options.extend(
        all.map(|(press, name)| (ngine_core::i18n::label(name).into(), Choice::Press(press))),
    );
    options
}

fn press_name(press: Press, special: &[(u8, &'static str)]) -> String {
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
        Press::Other => ngine_core::t!("life.memory.unknown").into(),
        Press::Special(code) => named(special, &code).into(),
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
        press_name(press, panel.source.special)
    };
    let options = options(panel.source.special);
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
        let special = &[(4, "DPI w dół")];
        for (name, choice) in options(special) {
            if let Choice::Press(press) = choice {
                assert_eq!(press_name(press, special), name.to_string());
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
            target: None,
            base: stored.clone(),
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
        assert_eq!(press_name(draft.stored.buttons[1], &[]), "Ctrl + Alt + C");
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

    #[test]
    fn a_draft_keeps_its_own_changes_and_takes_the_rest_from_the_mouse() {
        let base = Stored {
            name: "Praca".into(),
            dpi: [400, 800, 0, 0, 0],
            buttons: vec![Press::Mouse(1), Press::Mouse(2), Press::Mouse(3)],
            ..Default::default()
        };
        let mut draft = Draft {
            gadget: "mouse".into(),
            connection: 1,
            number: 0,
            target: Some(ProfileTarget {
                number: 0,
                sector: 1,
                active: 1,
            }),
            base: base.clone(),
            stored: base.clone(),
        };
        draft.press(1, false, Press::Nothing);
        draft.stored.on = true;
        let now = Stored {
            dpi: [1600, 0, 0, 0, 0],
            buttons: vec![Press::Mouse(1), Press::Mouse(2), Press::Mouse(4)],
            ..base
        };
        let gadget = Gadget {
            id: "mouse".into(),
            connection: 1,
            onboard: Some(Onboard {
                profiles: vec![now.clone()],
                sectors: vec![1],
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut replaced = gadget.clone();
        replaced.onboard.as_mut().unwrap().sectors[0] = 2;
        assert!(!draft.belongs_to(&replaced));
        draft.follow(&[replaced]);
        assert_eq!(draft.stored.dpi[0], 400);
        draft.follow(&[gadget]);
        let expected = Stored {
            on: true,
            buttons: vec![Press::Mouse(1), Press::Nothing, Press::Mouse(4)],
            ..now
        };
        assert_eq!(draft.stored, expected);
    }
}
