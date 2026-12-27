//! Edytory myszy, klawiatur i kierownic z regulowanym zakresem obrotu: to, czego nie ma we wspólnym
//! panelu, bo liczy to program albo leży w osobnych profilach pamięci.

use crate::DeviceKind as Kind;
use crate::driving::{Gadget, GadgetSettings, Rotation};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};

use super::buttons::action_select;
use super::memory;
use crate::driving::Advice;
use crate::driving::capture::Goal;
use crate::driving::{Cx, Panel, Tab};
use crate::widgets::*;

/// Edytor urządzenia, którego strona jest teraz otwarta.
pub fn editor(panel: &Panel, tab: Tab, cx: &mut Cx) -> AnyElement {
    let body = match shown(&panel.gadgets(Tab::Gadgets), panel.shown.as_deref()) {
        None => panel_box().child(hint(ngine_core::t!("life.gadgets.waiting"))),
        Some(gadget) if !tab.supports(gadget) => {
            panel_box().child(hint(ngine_core::t!("life.gadgets.unsupported")))
        }
        Some(gadget) if tab == Tab::Memory => div().children(memory::page(panel, gadget, cx)),
        Some(gadget) => assignments(panel, gadget, cx),
    };
    body.into_any_element()
}

/// Uśpionego urządzenia silnik nie widzi. Nie wolno wtedy pokazać innego, bo
/// zmiany trafiłyby do niego.
fn shown<'a>(gadgets: &[&'a Gadget], chosen: Option<&str>) -> Option<&'a Gadget> {
    match (chosen, gadgets) {
        (Some(id), _) => {
            let mut matching = gadgets.iter().copied().filter(|g| g.instance == id);
            let first = matching.next()?;
            matching.next().is_none().then_some(first)
        }
        (None, [only]) => Some(only),
        (None, _) => None,
    }
}

/// Kierownice, które podają zakres obrotu w stopniach.
pub fn wheels(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let cards: Vec<_> = panel
        .gadgets(Tab::Rotation)
        .into_iter()
        .map(|gadget| {
            let settings = settings(panel, gadget);
            let range = gadget
                .rotation
                .filter(|_| settings.managed)
                .map(|span| rotation(&gadget.id, settings, span, panel, cx));
            card(gadget.name.clone())
                .children(gadget.error.clone().map(warning))
                .child(managed(panel, gadget, settings, cx))
                .children(range)
        })
        .collect();
    let missing = cards
        .is_empty()
        .then(|| panel_box().child(hint(ngine_core::t!("life.gadgets.waiting"))));
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("life.wheel.title"),
            ngine_core::t!("life.gadgets.settings_tab"),
        ))
        .children(missing)
        .children(cards)
        .into_any_element()
}

fn settings<'a>(panel: &'a Panel, gadget: &Gadget) -> &'a GadgetSettings {
    static EMPTY: std::sync::LazyLock<GadgetSettings> =
        std::sync::LazyLock::new(GadgetSettings::default);
    panel.config.gadgets.get(&gadget.id).unwrap_or(&EMPTY)
}

fn managed(panel: &Panel, gadget: &Gadget, settings: &GadgetSettings, cx: &mut Cx) -> AnyElement {
    let id = gadget.id.clone();
    switch(
        format!("{id}-managed"),
        ngine_core::t!("life.gadgets.manage"),
        panel.advice(Advice::Managed),
        settings.managed,
        cx,
        move |panel, cx| panel.edit_gadget(&id, cx, |s| s.managed = !s.managed),
    )
}

/// Akcje, które wykonuje program, więc działają tylko razem z nim.
fn assignments(panel: &Panel, gadget: &Gadget, cx: &mut Cx) -> gpui::Div {
    let settings = settings(panel, gadget);
    let title = if gadget.kind == Kind::Mouse {
        ngine_core::t!("life.gadgets.mouse_buttons")
    } else {
        panel.advice(Advice::AssignableKeys)
    };
    let body = card(title)
        .child(managed(panel, gadget, settings, cx))
        .children(super::buttons::macro_link(cx));
    if settings.managed {
        body.child(keys(gadget, settings, panel, cx))
    } else {
        body.child(hint(ngine_core::t!("life.gadgets.enable_hint")))
    }
}

/// Edycja kąta obrotu w stopniach.
fn rotation(
    gadget: &str,
    settings: &GadgetSettings,
    (span, now): (Rotation, u16),
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    let value = settings.rotation.unwrap_or(now);
    let id = gadget.to_string();
    slider(
        format!("{gadget}-rotation"),
        ngine_core::t!("life.gadgets.range"),
        span.ratio(value),
        format!("{value}°"),
        ACCENT,
        panel,
        cx,
        move |panel, ratio, cx| {
            let degrees = span.from_ratio(ratio);
            panel.edit_gadget(&id, cx, |s| s.rotation = Some(degrees));
        },
    )
}

fn keys(gadget: &Gadget, settings: &GadgetSettings, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let is_mouse = gadget.kind == Kind::Mouse;
    let count = gadget.banks.min(3);
    let bank = if panel.bank < count { panel.bank } else { 0 };
    let shifted = panel.shifted;
    let rows: Vec<_> = gadget
        .buttons
        .iter()
        .map(|button| {
            let mut known = settings.bank(bank).iter();
            let action = known
                .find(|b| (b.button, b.shifted) == (button.number, shifted))
                .map(|b| &b.action);
            let goal = Goal::Key(gadget.id.clone(), bank, button.number, shifted);
            row()
                .gap_3()
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .w(px(if is_mouse { 110.0 } else { 40.0 }))
                        .child(SharedString::from(button.name.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(action_select(goal, action, is_mouse, panel, cx)),
                )
        })
        .collect();
    let banks = (count > 1).then(|| {
        let names = [(0, "M1"), (1, "M2"), (2, "M3")];
        choices(
            &format!("{}-bank", gadget.id),
            bank,
            &names[..usize::from(count)],
            cx,
            |panel, bank, _| {
                panel.bank = bank;
                panel.capture = None;
            },
        )
    });
    column()
        .gap_4()
        .child(
            row()
                .gap_4()
                .children(banks)
                .child(layers(&gadget.id, panel, cx)),
        )
        .child(div().grid().grid_cols(2).gap_x_6().gap_y_2().children(rows))
        .child(hint(if is_mouse {
            ngine_core::t!("life.gadgets.mouse_hint")
        } else {
            panel.advice(Advice::KeyOwnership)
        }))
        .into_any_element()
}

/// Zwykłe znaczenie przycisków albo to z przytrzymanym modyfikatorem.
pub fn layers(id: &str, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let options = [
        (false, ngine_core::t!("life.buttons.default")),
        (true, panel.advice(Advice::ShiftLayer)),
    ];
    choices(
        &format!("{id}-layer"),
        panel.shifted,
        &options,
        cx,
        |panel, on, _| {
            panel.shifted = on;
            panel.capture = None;
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_never_shows_a_different_device_than_the_page() {
        let gadget = |instance: &str| Gadget {
            instance: instance.into(),
            ..Default::default()
        };
        let (a, b) = (gadget("a"), gadget("b"));
        let id = |gadget: Option<&Gadget>| gadget.map(|gadget| gadget.instance.clone());
        assert_eq!(id(shown(&[&a, &b], Some("b"))), Some("b".into()));
        assert_eq!(id(shown(&[&a], None)), Some("a".into()));
        // Wybrana mysz śpi albo nie wiadomo, o którą chodzi.
        assert_eq!(shown(&[&b], Some("a")), None);
        assert_eq!(shown(&[&a, &b], None), None);
        assert_eq!(shown(&[&a, &a], Some("a")), None);
    }
}
