//! Ustawienia zapisywane w sprzęcie Razer. Wygląd i zapis należą do wspólnego
//! panelu, a tu powstaje tylko lista podłączonych urządzeń.

pub(crate) mod audio;
mod connection;
mod protocol;
pub(crate) use protocol::{axes, live};

use std::sync::Arc;

use ngine_core::{adapters::UsbInstance, device::Connection, hid};
use ngine_ui::device_panel::Device;

use crate::detect;
use connection::RazerDevice;

pub(crate) fn register_shifts(devices: &[UsbInstance]) {
    let sources = devices.iter().filter_map(|usb| {
        detect::model(usb)?;
        let device = RazerDevice::new(usb.pid, usb.id.clone())?;
        Some((usb.id.clone(), device.dpi_shift()?))
    });
    ngine_core::dpi_shift::register(crate::INTEGRATION.id, sources);
}

pub(crate) fn connected() -> Vec<Device> {
    // Sama lista węzłów PnP nie otwiera uchwytów urządzeń.
    hid::usb_instances().iter().filter_map(device).collect()
}

/// Build the same Linux hidraw permission list on every build host.
/// Kraken CDC uses a Windows serial port. USB control-only mice never
/// open hidraw, and their presence must not grant access to usbfs.
pub(crate) fn hidraw_for(pid: u16) -> bool {
    if protocol::historic::description(pid).is_some() {
        return pid == 0x0017;
    }
    pid != 0x052c && exist_for(pid)
}

/// Model ma opisany protokół ustawień.
pub(crate) fn exist_for(pid: u16) -> bool {
    pid == protocol::turret::PID
        || protocol::historic::description(pid).is_some()
        || audio::supports(pid)
        || RazerDevice::new(pid, String::new()).is_some()
        || protocol::probes::supports(pid)
}

fn device(usb: &UsbInstance) -> Option<Device> {
    let model = detect::model(usb)?;
    let connection = RazerDevice::new(usb.pid, usb.id.clone())
        .map(|device| Arc::new(device) as Arc<dyn Connection>)
        .or_else(|| {
            audio::Audio::new(usb.pid, usb.id.clone())
                .map(|device| Arc::new(device) as Arc<dyn Connection>)
        })
        .or_else(|| protocol::probes::connection(usb))
        .or_else(|| protocol::historic::connection(usb))
        .or_else(|| {
            (usb.pid == protocol::turret::PID).then(|| {
                Arc::new(protocol::turret::Receiver(usb.id.clone())) as Arc<dyn Connection>
            })
        });
    // Bez ustawień ważne jest tylko to, czy działa wspólne podświetlenie.
    if connection.is_none() && model.shared_rgb {
        return None;
    }
    let owner = if cfg!(test) || connection.is_none() {
        None
    } else if ngine_ui::synapse_active() {
        Some(if cfg!(windows) {
            "Razer Synapse"
        } else {
            "OpenRazer"
        })
    } else if ngine_core::openrgb::external_active() {
        Some("OpenRGB / SDK")
    } else {
        None
    };
    Some(Device {
        lights: live::shape(usb).map(Into::into),
        note: if let Some(owner) = owner {
            ngine_core::t!("razer.owner", owner)
        } else if protocol::matrix::Layout::for_pid(usb.pid).is_some() {
            ngine_core::t!("razer.grid").into()
        } else if live::supports(usb.pid) {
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
        assert!(
            device(&usb(0x051f, "wired-nari"))
                .unwrap()
                .connection
                .is_none()
        );
        for pid in [0x0542, 0x0543, 0x051e] {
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
