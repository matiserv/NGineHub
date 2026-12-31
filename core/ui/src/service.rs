//! Host-owned lifetime for device discovery and in-process hardware workers.
//! A driver supplies devices and protocol operations, never an event loop.
use crate::{
    Integration, Inventory,
    device_panel::{self, Device},
};
use gpui::{App, AppContext};
use std::{cell::RefCell, collections::BTreeSet};

#[cfg(windows)]
mod embedded;
#[cfg(windows)]
pub use embedded::{DeviceService, TrayState, Update, batteries, devices, mount, start};

/// Optional initial capability query. Work is only scheduled once for a
/// given physical device while this panel is open.
pub struct Probe {
    pub device: Device,
    pub initialize: Option<Box<dyn FnOnce() + Send>>,
}

type Queries = Vec<Box<dyn FnOnce() + Send>>;

fn collect(discovered: Vec<Probe>, tried: &mut BTreeSet<String>) -> (Vec<Device>, Queries) {
    let mut work = Queries::new();
    let devices = discovered
        .into_iter()
        .map(|Probe { device, initialize }| {
            if let Some(initialize) = initialize
                && !device.instance.is_empty()
                && tried.insert(device.instance.clone())
            {
                work.push(initialize);
            }
            device
        })
        .collect();
    (devices, work)
}

pub fn probe_panel(
    integration: &'static Integration,
    discover: fn() -> Vec<Probe>,
    tab: Option<&str>,
    cx: &mut App,
) -> crate::panel::PanelView {
    let tried = RefCell::new(BTreeSet::new());
    let devices = move |cx: &App| {
        let (devices, work) = collect(discover(), &mut tried.borrow_mut());
        if !work.is_empty() {
            cx.spawn(async move |cx| {
                cx.background_spawn(async move {
                    for initialize in work {
                        initialize();
                    }
                })
                .await;
                cx.update(|cx| {
                    Inventory::refresh(cx);
                    device_panel::reload(cx);
                });
            })
            .detach();
        }
        devices
    };
    device_panel::mount_from(integration, devices, tab, Vec::new(), cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_query_per_identified_device_per_panel() {
        let found = |id: &str| Probe {
            device: Device {
                kind: crate::DeviceKind::Keyboard,
                name: "One model".into(),
                instance: id.into(),
                note: String::new(),
                connection: None,
                lights: None,
            },
            initialize: Some(Box::new(|| {})),
        };
        let mut tried = BTreeSet::new();
        let (devices, work) = collect(vec![found("a"), found("b"), found("")], &mut tried);
        assert_eq!(devices.len(), 3);
        assert_eq!(work.len(), 2);
        let (_, work) = collect(vec![found("b"), found("a"), found("c")], &mut tried);
        assert_eq!(work.len(), 1);
    }
}
