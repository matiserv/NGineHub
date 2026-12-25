//! Kontrolki używane przez strony tej integracji.
use crate::panel::Panel;
pub use ngine_ui::widgets::*;
pub type Cx<'a> = gpui::Context<'a, Panel>;
use gpui::{AnyElement, SharedString};
use steelngine_core::Device;
/// Wybór urządzenia dźwiękowego. Pierwsza pozycja to `none`.
#[allow(clippy::too_many_arguments)]
pub fn device_select(
    id: &'static str,
    label: impl Into<SharedString>,
    none: &'static str,
    chosen: &Option<String>,
    devices: Vec<Device>,
    panel: &Panel,
    cx: &mut Cx,
    pick: impl Fn(&mut Panel, Option<String>, &mut Cx) + 'static,
) -> AnyElement {
    let current: SharedString = match chosen {
        None => none.into(),
        Some(id) => devices
            .iter()
            .find(|d| d.id == *id)
            .map_or(ngine_core::t!("steel.audio.disconnected").into(), |d| {
                d.name.clone().into()
            }),
    };
    let names = std::iter::once(none.into())
        .chain(devices.iter().map(|d| d.name.clone().into()))
        .collect();
    select(id, label, current, names, panel, cx, move |panel, n, cx| {
        let id = n.checked_sub(1).map(|n| devices[n].id.clone());
        pick(panel, id, cx);
    })
}
