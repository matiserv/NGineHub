//! Ustawienia zapisywane w sprzęcie Razer. Wygląd i zapis należą do wspólnego
//! panelu, a tu powstaje tylko lista podłączonych urządzeń.

pub(crate) mod audio;
mod connection;
mod protocol;
pub(crate) use protocol::live;

use std::sync::Arc;

use ngine_core::{adapters::UsbInstance, device::Connection, hid};
use ngine_ui::device_panel::Device;

use crate::detect;
use connection::RazerDevice;

pub(crate) fn connected() -> Vec<Device> {
    // Sama lista węzłów PnP nie otwiera uchwytów urządzeń.
    hid::usb_instances().iter().filter_map(device).collect()
}

/// Model ma opisany protokół ustawień.
pub(crate) fn exist_for(pid: u16) -> bool {
    audio::supports(pid) || RazerDevice::new(pid, String::new()).is_some()
}

fn device(usb: &UsbInstance) -> Option<Device> {
    let model = detect::model(usb)?;
    let connection = RazerDevice::new(usb.pid, usb.id.clone())
        .map(|device| Arc::new(device) as Arc<dyn Connection>)
        .or_else(|| {
            audio::Audio::new(usb.pid, usb.id.clone())
                .map(|device| Arc::new(device) as Arc<dyn Connection>)
        });
    // Bez ustawień ważne jest tylko to, czy działa wspólne podświetlenie.
    if connection.is_none() && model.shared_rgb {
        return None;
    }
    Some(Device {
        lights: live::shape(usb).map(Into::into),
        note: if live::supports(usb.pid) {
            ngine_core::t!("razer.direct").into()
        } else if matches!(usb.pid, 0x0550 | 0x0552) {
            ngine_core::t!("razer.estimate").into()
        } else {
            String::new()
        },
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
        let microphone = device(&usb(0x0531, "seiren-mini")).unwrap();
        for pid in [0x0542, 0x0543, 0x051f] {
            assert!(device(&usb(pid, "audio")).unwrap().connection.is_some());
        }
        assert_eq!(microphone.kind, DeviceKind::Microphone);
        assert!(microphone.connection.is_none());
        for pid in [
            0x007d, 0x025c, 0x026b, 0x0f1f, 0x056f, 0x056a, 0x0550, 0x0552, 0x051a, 0x0520, 0x0574,
        ] {
            assert!(device(&usb(pid, "known")).unwrap().connection.is_some());
        }
    }
}
