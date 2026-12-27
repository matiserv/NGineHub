//! Kontrolki audio. Stan i polecenia silnika dostarcza integracja.
pub mod headset;
pub mod macros;
pub mod mic;
pub mod mix;

use crate::widgets::{WidgetHost, select};
use gpui::{AnyElement, Context, SharedString};
use ngine_core::audio_tools::{Cable, Device, Meters, Use};

/// Przypisanie kabla to jedna operacja. Silnik usuwa poprzednią
/// rolę i ustawia nową, obejmując także trasę mikrofonu.
pub trait Routing: WidgetHost {
    fn outputs(&self) -> &[Device];
    fn inputs(&self) -> &[Device];
    fn meters(&self) -> &Meters;
    fn cables(&self) -> Vec<Cable>;
    fn role(&self, id: &str) -> Use;
    fn route(&mut self, id: &str, role: Use, cx: &mut Context<Self>);
}

/// Wybór urządzenia dźwiękowego. Pierwsza pozycja to `none`.
#[allow(clippy::too_many_arguments)]
fn device_select<P: WidgetHost>(
    id: &'static str,
    label: impl Into<SharedString>,
    none: &'static str,
    chosen: &Option<String>,
    devices: Vec<Device>,
    panel: &P,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, Option<String>, &mut Context<P>) + 'static,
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
        let id = if n == 0 {
            None
        } else if let Some(device) = devices.get(n - 1) {
            Some(device.id.clone())
        } else {
            return;
        };
        pick(panel, id, cx);
    })
}
