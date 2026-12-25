//! Zakładki okna.

pub mod buttons;
pub mod colors;
pub mod force;
pub mod gadgets;
pub mod games;
pub mod leds;
pub mod macros;
pub mod memory;
pub mod program;
pub mod wheel;

use gpui::{AnyElement, SharedString};

use crate::panel::Panel;
use crate::widgets::*;

/// Który profil zmieniają kontrolki pod spodem.
pub fn profile_select(id: &'static str, panel: &Panel, cx: &mut Cx) -> AnyElement {
    let mut names: Vec<SharedString> = vec![ngine_core::t!("life.profile.default").into()];
    names.extend(
        panel
            .config
            .games
            .iter()
            .map(|game| game.name.clone().into()),
    );
    let current = names
        .get(panel.game.map_or(0, |n| n + 1))
        .unwrap_or(&names[0])
        .clone();
    select(
        id,
        ngine_core::t!("life.profile.title"),
        current,
        names,
        panel,
        cx,
        |panel, n, _| {
            panel.game = n.checked_sub(1);
            panel.capture = None;
        },
    )
}
