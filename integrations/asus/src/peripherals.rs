//! Myszy, klawiatury i słuchawki. Lista powstaje z numerów USB, bez otwierania
//! urządzeń.

use std::sync::{Arc, Mutex};

use ngine_core::{adapters::UsbInstance, device::Connection};
use ngine_ui::{DeviceKind, catalogue::Listed, device_panel::Device};

use crate::{
    catalog::{self, Found, Link, Model, OMNI, OMNI_8K},
    parts::VID,
    protocols::{Direct, Paired, headset::delta_s},
};

const RECEIVER: &str = "ROG Omni Receiver";
const RECEIVER_8K: &str = "ROG SpeedNova 8K Receiver";

/// Jedno urządzenie z listy USB, zanim ktokolwiek z nim porozmawia.
pub struct Peripheral {
    pub usb: UsbInstance,
    pub kind: DeviceKind,
    pub name: &'static str,
    pub openrgb: bool,
    /// `None` oznacza wspólny odbiornik. Model pozna dopiero panel.
    found: Option<Found>,
}

impl Peripheral {
    fn new(usb: &UsbInstance, found: Found) -> Self {
        Self {
            usb: usb.clone(),
            kind: found.model.kind,
            name: found.model.name,
            openrgb: found.openrgb,
            found: Some(found),
        }
    }

    fn behind_receiver(usb: &UsbInstance, kind: DeviceKind, name: &'static str) -> Self {
        Self {
            usb: usb.clone(),
            kind,
            name,
            openrgb: false,
            found: None,
        }
    }

    fn connect(&self) -> Option<Arc<dyn Connection>> {
        let usb = self.usb.clone();
        let Some(found) = self.found else {
            return Some(Arc::new(Paired {
                usb,
                kind: self.kind,
                family: Mutex::new(None),
            }));
        };
        Some(Arc::new(Direct {
            usb,
            model: found.model,
            family: found.family()?,
            wireless: found.link != Link::Cable,
        }))
    }

    pub fn panel(&self) -> Option<Device> {
        let connection = self.connect();
        // Bez ustawień ważne jest tylko to, czy działa wspólne podświetlenie.
        if connection.is_none() && self.openrgb {
            return None;
        }
        Some(Device {
            lights: (self.usb.pid == delta_s::PID).then(|| delta_s::shape().into()),
            note: match self.usb.pid {
                delta_s::PID => ngine_core::t!("asus.delta_s").into(),
                0x1965 => ngine_core::t!("asus.cetra_rgb").into(),
                0x18d6 | 0x194f => ngine_core::t!("asus.strix_estimate").into(),
                _ => String::new(),
            },
            kind: self.kind,
            name: self.name.into(),
            instance: self.usb.id.clone(),
            connection,
        })
    }

    /// Model, jeśli urządzenie jest podłączone w podany sposób.
    fn model_on(&self, link: Link) -> Option<&'static Model> {
        let found = self.found.filter(|found| found.link == link)?;
        Some(found.model)
    }
}

/// Urządzenie na kablu i jego odbiornik to jeden egzemplarz. Zostaje kabel.
pub fn connected(usb: &[UsbInstance]) -> Vec<Peripheral> {
    let mut list: Vec<_> = usb.iter().flat_map(recognise).collect();
    let cables: Vec<_> = list
        .iter()
        .filter_map(|device| device.model_on(Link::Cable))
        .collect();
    for cable in cables {
        let receiver = list.iter().position(|device| {
            device
                .model_on(Link::Radio)
                .is_some_and(|model| std::ptr::eq(model, cable))
        });
        if let Some(index) = receiver {
            list.remove(index);
        }
    }
    list
}

fn recognise(usb: &UsbInstance) -> Vec<Peripheral> {
    if usb.vid != VID || usb.id.is_empty() {
        return Vec::new();
    }
    let receiver = |kind, name| Peripheral::behind_receiver(usb, kind, name);
    match usb.pid {
        OMNI => vec![
            receiver(DeviceKind::Mouse, RECEIVER),
            receiver(DeviceKind::Keyboard, RECEIVER),
        ],
        OMNI_8K => vec![receiver(DeviceKind::Mouse, RECEIVER_8K)],
        pid => catalog::find(usb.vid, pid)
            .map(|found| Peripheral::new(usb, found))
            .into_iter()
            .collect(),
    }
}

/// Modele do wspólnej listy urządzeń.
pub fn catalogue() -> Vec<Listed> {
    catalog::all()
        .map(|model| {
            let usable = model.family.is_some()
                || !model.openrgb.is_empty()
                || model.cable.contains(&delta_s::PID);
            Listed::unchecked(model.kind, model.name, usable)
        })
        .collect()
}

impl Peripheral {
    pub(crate) fn chatmix_reader(&self) -> Option<ngine_core::device::balance::Reader> {
        let found = self.found?;
        Direct {
            usb: self.usb.clone(),
            model: found.model,
            family: found.family()?,
            wireless: found.link != Link::Cable,
        }
        .balance_reader()
    }
    pub(crate) fn chatmix(&self) -> Option<i16> {
        let found = self.found?;
        Direct {
            usb: self.usb.clone(),
            model: found.model,
            family: found.family()?,
            wireless: found.link != Link::Cable,
        }
        .balance()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid: VID,
            pid,
            id: id.into(),
        }
    }

    fn names(devices: &[UsbInstance]) -> Vec<(&'static str, String)> {
        connected(devices)
            .into_iter()
            .map(|device| (device.name, device.usb.id))
            .collect()
    }

    #[test]
    fn catalogue_status_requires_an_actual_panel_or_light_route() {
        use ngine_ui::catalogue::Support;
        // ASUS lists one row per model. Resolve each transport on its own,
        // so a wired-only connection cannot imply Bluetooth settings.
        for row in catalogue() {
            let model = catalog::all()
                .find(|model| model.name == row.name && model.kind == row.kind)
                .expect("catalogue row must resolve to a peripheral");
            let mut routed = false;
            for &pid in model.cable.iter().chain(model.radio).chain(model.bluetooth) {
                let devices = connected(&[usb(pid, "simulation")]);
                let [device] = devices.as_slice() else {
                    panic!("ambiguous or missing {} {pid:04x}", row.name);
                };
                assert_eq!(device.name, row.name);
                let panel = device.panel();
                if model.bluetooth.contains(&pid) {
                    assert!(panel.as_ref().is_none_or(|p| p.connection.is_none()));
                }
                routed |= panel.is_some_and(|p| p.connection.is_some() || p.lights.is_some())
                    || (device.openrgb
                        && matches!(
                            crate::INTEGRATION.rgb,
                            Some(ngine_ui::RgbSupport::Controller(_))
                        ));
            }
            assert_eq!(row.support != Support::Recognised, routed, "{}", row.name);
        }
    }

    #[test]
    fn a_receiver_offers_a_mouse_and_a_keyboard_of_one_instance() {
        let devices = connected(&[usb(OMNI, "omni")]);
        let kinds: Vec<_> = devices.iter().map(|device| device.kind).collect();
        assert_eq!(kinds, [DeviceKind::Mouse, DeviceKind::Keyboard]);
        for device in &devices {
            let panel = device.panel().unwrap();
            assert_eq!(panel.instance, "omni");
            assert!(panel.connection.is_some());
        }
    }

    #[test]
    fn a_cable_hides_only_the_receiver_of_the_same_model() {
        let both = [usb(0x1a94, "radio"), usb(0x1a92, "cable")];
        assert_eq!(
            names(&both),
            [("ROG Harpe Ace Aim Lab Edition", "cable".into())]
        );
        let different = [usb(0x1a92, "cable"), usb(0x1b65, "radio")];
        assert_eq!(names(&different).len(), 2);
        let twins = [usb(0x1a92, "one"), usb(0x1a92, "two")];
        assert_eq!(names(&twins).len(), 2);
        // Jeden kabel chowa jeden odbiornik, bo drugi należy do innej myszy.
        let three = [
            usb(0x1a94, "first"),
            usb(0x1a94, "second"),
            usb(0x1a92, "cable"),
        ];
        assert_eq!(names(&three).len(), 2);
    }

    #[test]
    fn a_model_lit_by_openrgb_without_settings_has_no_empty_panel() {
        let panel = |pid| connected(&[usb(pid, "one")])[0].panel();
        assert!(panel(0x18f8).is_none());
        assert!(panel(0x1816).unwrap().connection.is_some());
        assert!(panel(0x1a83).unwrap().connection.is_some());
    }

    #[test]
    fn unknown_numbers_and_bootloaders_are_ignored() {
        assert!(connected(&[usb(0x1acf, "boot"), usb(0xffff, "other")]).is_empty());
        assert!(connected(&[usb(0x1a83, "")]).is_empty());
    }
}
