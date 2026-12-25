//! Światła myszy i podkładki. Ustawienia są na wspólnych kartach.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled};
use steelngine_core::ConnectedMouse;
use steelngine_core::lamps;
use steelngine_core::mice;

use super::{lighting, untested};
use crate::panel::Panel;
use crate::widgets::*;

/// Numeracja jak w Inventory huba. Numer jest wyłącznie etykietą, a do
/// silnika przekazujemy identyfikator fizycznego egzemplarza.
pub(super) fn named(mice: &[ConnectedMouse]) -> Vec<(&ConnectedMouse, String)> {
    let mut devices: Vec<_> = mice.iter().collect();
    devices.sort_by(|a, b| a.instance.cmp(&b.instance));
    let mut counts = std::collections::BTreeMap::new();
    let name = |m: &ConnectedMouse| mice::name(m.pid).unwrap_or_default();
    for mouse in &devices {
        counts.entry(name(mouse)).or_insert((0, 0)).0 += 1;
    }
    devices
        .into_iter()
        .map(|mouse| {
            let label = name(mouse);
            let (total, number) = counts.get_mut(label).unwrap();
            *number += 1;
            if *total > 1 {
                (mouse, format!("{label} #{number}"))
            } else {
                (mouse, label.to_owned())
            }
        })
        .collect()
}

pub(super) fn picker(panel: &Panel, cx: &mut Cx) -> Option<AnyElement> {
    // Hub ma własny pasek egzemplarzy. W jego widoku konkretnej myszy
    // zmiana wyboru musi przejść przez ten pasek.
    if panel.device() == Some(ngine_ui::DeviceKind::Mouse) {
        return None;
    }
    let mice = &panel.state.mice;
    if mice.is_empty() || (mice.len() == 1 && panel.state.mouse.is_some() && !waiting(panel)) {
        return None;
    }
    let mut ids = Vec::new();
    let mut options = Vec::new();
    let mut current = SharedString::from("—");
    for (mouse, label) in named(mice) {
        let label = SharedString::from(label);
        if !waiting(panel) && panel.config.mouse_instance.as_ref() == Some(&mouse.instance) {
            current = label.clone();
        }
        ids.push(mouse.instance.clone());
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
                panel.pick_mouse(id, cx);
            }
        },
    ))
}

pub(super) fn waiting(panel: &Panel) -> bool {
    panel.mouse_target.as_ref().is_some_and(|id| {
        panel.config.mouse_instance.as_ref() != Some(id) || panel.state.mouse.is_none()
    })
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    if waiting(panel) {
        return column()
            .gap_4()
            .child(heading(
                ngine_core::t!("steel.panel.mouse"),
                ngine_core::t!("steel.mouse.connect"),
            ))
            .children(picker(panel, cx))
            .into_any_element();
    }
    let mouse = &panel.config.mouse;
    let model = panel.state.mouse.unwrap_or(mouse.model);
    let Some(profile) = mice::find(model) else {
        return heading(
            ngine_core::t!("steel.panel.mouse"),
            ngine_core::t!("steel.mouse.connect"),
        )
        .into_any_element();
    };
    let name = mice::name(model).unwrap_or_default();
    let note = match panel.state.mouse {
        Some(_) => ngine_core::t!("steel.mouse.connected"),
        None => ngine_core::t!("steel.mouse.configure"),
    };
    let lights = (!profile.zones.is_empty()).then(|| {
        card(ngine_core::t!("steel.mouse.lighting"))
            .child(lighting::editor(
                "mouse-light",
                lighting::Target::Mouse,
                &mouse.lighting,
                panel,
                cx,
                |c| Some(&mut c.mouse.lighting),
            ))
            .child(hint(ngine_core::t!("steel.mouse.reset")))
    });
    column()
        .gap_4()
        .child(heading(
            panel.page_title(ngine_core::t!("steel.panel.mouse")),
            note,
        ))
        .children(picker(panel, cx))
        .children(untested(panel.state.mouse))
        .children(panel.cards())
        .children(lights)
        .children(panel.device().is_none().then(|| pad(panel, cx)).flatten())
        .into_any_element()
}

/// Podkładka QcK Prism, jeśli leży pod myszą.
pub fn pad(panel: &Panel, cx: &mut Cx) -> Option<AnyElement> {
    let model = panel
        .state
        .lamp
        .and_then(lamps::find)
        .filter(|m| !m.is_headset())?;
    let separate = panel.device() == Some(ngine_ui::DeviceKind::Mousepad);
    let title = if separate {
        ngine_core::t!("steel.mouse.lighting").to_owned()
    } else {
        ngine_core::t!("steel.mouse.pad", model.name)
    };
    Some(
        column()
            .gap_4()
            .children(untested(Some(model.pid)))
            .child(
                card(title)
                    .child(lighting::editor(
                        "pad-light",
                        lighting::Target::Mousepad,
                        &panel.config.lamp.lighting,
                        panel,
                        cx,
                        |c| Some(&mut c.lamp.lighting),
                    ))
                    .child(hint(ngine_core::t!("steel.mouse.pad_info"))),
            )
            .into_any_element(),
    )
}
