//! Gaszenie wszystkich świateł, gdy nikogo nie ma przy komputerze.

use gpui::{AnyElement, IntoElement, ParentElement};
use ngine_core::t;

use crate::panel::Panel;
use crate::widgets::*;

/// Najdłuższy czas na suwaku, w minutach.
const LONGEST: f32 = 60.0;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let sleep = panel.config.lights_sleep;
    let text = match sleep {
        0 => t!("steel.headset.never").into(),
        1 => t!("steel.headset.minute").into(),
        n => t!("steel.keyboard.minutes"),
    };
    card(t!("steel.keyboard.power"))
        .child(slider(
            "lights-sleep",
            t!("steel.keyboard.idle"),
            f32::from(sleep) / LONGEST,
            text,
            ACCENT,
            panel,
            cx,
            |panel, value, cx| {
                panel.edit(cx, |c| c.lights_sleep = (value * LONGEST).round() as u16);
            },
        ))
        .child(hint(t!("steel.keyboard.applies_to")))
        .into_any_element()
}
