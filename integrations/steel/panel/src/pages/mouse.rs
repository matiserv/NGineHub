//! Tożsamość myszy na liście egzemplarzy.
use crate::panel::Panel;
use ngine_ui::{DeviceKind, game_editor::Mouse};
use steelngine_core::{ConnectedMouse, mice};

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

pub(super) fn selection(panel: &Panel) -> Mouse {
    let waiting = panel.mouse_target.as_ref().is_some_and(|id| {
        panel.config.mouse_instance.as_ref() != Some(id) || panel.state.mouse.is_none()
    });
    let mice = &panel.state.mice;
    // W widoku konkretnej myszy wyboru dokonuje wyłącznie pasek huba.
    let hide = panel.device() == Some(DeviceKind::Mouse)
        || (mice.len() == 1 && panel.state.mouse.is_some() && !waiting);
    Mouse {
        waiting,
        selected: panel.config.mouse_instance.clone(),
        options: if hide {
            Vec::new()
        } else {
            named(mice)
                .into_iter()
                .map(|(m, label)| (m.instance.clone(), label))
                .collect()
        },
    }
}
