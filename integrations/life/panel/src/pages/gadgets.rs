//! Edytory myszy, klawiatur i kierownic z HID++: to, czego nie ma we wspólnym
//! panelu, bo liczy to program albo leży w osobnych profilach pamięci.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use lifengine_core::gadget::{Gadget, GadgetSettings, Kind, Span};

use super::buttons::action_select;
use super::memory;
use crate::capture::Goal;
use crate::panel::{Panel, Tab};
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
        (Some(id), _) => gadgets.iter().copied().find(|g| g.instance == id),
        (None, [only]) => Some(only),
        (None, _) => None,
    }
}

/// Kierownice, które podają zakres obrotu przez HID++.
pub fn wheels(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let cards: Vec<_> = panel
        .gadgets(Tab::Rotation)
        .into_iter()
        .map(|gadget| {
            let settings = settings(panel, gadget);
            let range = gadget
                .rotation
                .filter(|_| settings.managed)
                .map(|span| rotation(&gadget.id, &settings, span, panel, cx));
            card(gadget.name.clone())
                .children(gadget.error.clone().map(warning))
                .child(managed(gadget, &settings, cx))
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

fn settings(panel: &Panel, gadget: &Gadget) -> GadgetSettings {
    let known = panel.config.gadgets.get(&gadget.id);
    known.cloned().unwrap_or_default()
}

fn managed(gadget: &Gadget, settings: &GadgetSettings, cx: &mut Cx) -> AnyElement {
    let id = gadget.id.clone();
    switch(
        format!("{id}-managed"),
        ngine_core::t!("life.gadgets.manage"),
        ngine_core::t!("life.gadgets.manage_hint"),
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
        ngine_core::t!("life.gadgets.gkeys")
    };
    let body = card(title)
        .child(managed(gadget, &settings, cx))
        .children(super::buttons::macro_link(cx));
    if settings.managed {
        body.child(keys(gadget, &settings, panel, cx))
    } else {
        body.child(hint(ngine_core::t!("life.gadgets.enable_hint")))
    }
}

/// Zakres obrotu kierownicy, która rozmawia przez HID++.
fn rotation(
    gadget: &str,
    settings: &GadgetSettings,
    span: Span,
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    let (low, width) = (f32::from(span.low), f32::from(span.high - span.low));
    let value = settings.rotation.unwrap_or(span.value);
    let id = gadget.to_string();
    slider(
        format!("{gadget}-rotation"),
        ngine_core::t!("life.gadgets.range"),
        (f32::from(value) - low) / width,
        format!("{value}°"),
        ACCENT,
        panel,
        cx,
        move |panel, ratio, cx| {
            let degrees = (low + ratio * width).round() as u16 / 10 * 10;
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
            ngine_core::t!("life.gadgets.gkeys_hint")
        }))
        .into_any_element()
}

/// Zwykłe znaczenie przycisków albo to z przytrzymanym G-Shift.
pub fn layers(id: &str, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let options = [
        (false, ngine_core::t!("life.buttons.default")),
        (true, ngine_core::t!("life.buttons.shift")),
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
    use lifengine_core::gadget::Battery;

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
    }

    #[test]
    fn battery_reads_naturally() {
        let text = |percent, millivolts, charging| {
            Battery {
                percent,
                millivolts,
                charging,
                ..Battery::default()
            }
            .label()
        };
        let (percent, volts, charging, low) = [
            (
                "Bateria 64%",
                "Ładowanie, 3,95 V",
                "Ładowanie",
                "Niski poziom baterii",
            ),
            ("Battery 64%", "Charging, 3.95 V", "Charging", "Low battery"),
            (
                "Akku 64%",
                "Wird geladen, 3,95 V",
                "Wird geladen",
                "Akku schwach",
            ),
            (
                "Batterie 64%",
                "En charge, 3,95 V",
                "En charge",
                "Batterie faible",
            ),
        ][ngine_core::i18n::language() as usize];
        assert_eq!(text(Some(64), None, false), percent);
        assert_eq!(text(None, Some(3950), true), volts);
        assert_eq!(text(None, None, true), charging);
        let level = Some(lifengine_core::gadget::BatteryLevel::Low);
        assert_eq!(
            Battery {
                level,
                ..Battery::default()
            }
            .label(),
            low
        );
    }
}
