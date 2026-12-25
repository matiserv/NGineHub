//! Ustawienia zapisywane w sprzęcie Razer. Wygląd i zapis należą do wspólnego
//! panelu, a tu powstaje tylko lista podłączonych urządzeń.

mod connection;
mod protocol;

use std::sync::Arc;

use gpui::{AnyView, App};
use ngine_core::{adapters::UsbInstance, device::Connection, hid};
use ngine_ui::device_panel::{self, Device};

use crate::detect;
use connection::RazerDevice;

pub(crate) fn mount(category: Option<&str>, cx: &mut App) -> Option<AnyView> {
    // Sama lista węzłów PnP nie otwiera uchwytów urządzeń.
    let devices = hid::usb_instances().iter().filter_map(device).collect();
    device_panel::embed(devices, category, cx)
}

/// Model ma opisany protokół ustawień.
pub(crate) fn exist_for(pid: u16) -> bool {
    RazerDevice::new(pid, String::new()).is_some()
}

fn device(usb: &UsbInstance) -> Option<Device> {
    let model = detect::model(usb)?;
    let connection = RazerDevice::new(usb.pid, usb.id.clone())
        .map(|device| Arc::new(device) as Arc<dyn Connection>);
    // Bez ustawień ważne jest tylko to, czy działa wspólne podświetlenie.
    if connection.is_none() && model.shared_rgb {
        return None;
    }
    Some(Device {
        kind: model.kind,
        name: format!("Razer {}", model.name),
        instance: usb.id.clone(),
        connection,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use ngine_ui::DeviceKind;

    fn usb(pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid: catalog::VID,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn every_panel_keeps_the_exact_usb_instance() {
        let first = device(&usb(0x0084, "first")).unwrap();
        let second = device(&usb(0x0084, "second")).unwrap();
        assert_eq!(
            (first.instance, second.instance),
            ("first".into(), "second".into())
        );
        assert!(device(&usb(0x0084, "")).is_none());
        assert!(device(&usb(0xffff, "unknown")).is_none());
        let foreign = UsbInstance {
            vid: 0x1234,
            ..usb(0x0084, "foreign")
        };
        assert!(device(&foreign).is_none());
    }

    #[test]
    fn models_without_a_known_protocol_are_only_recognised() {
        let microphone = device(&usb(0x056f, "seiren")).unwrap();
        assert_eq!(microphone.kind, DeviceKind::Microphone);
        assert!(microphone.connection.is_none());
        for pid in [0x007d, 0x025c, 0x026b, 0x0f1f] {
            assert!(device(&usb(pid, "known")).unwrap().connection.is_some());
        }
    }
}
