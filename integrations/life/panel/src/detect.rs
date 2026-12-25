//! Pasywne wykrywanie. Pytamy Windows o identyfikatory USB, a działający
//! silnik jedynie o ostatnią listę urządzeń. Bez otwierania HID i startu usług.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use lifengine_core::catalog::{Product, Protocol};
use lifengine_core::gadget::{Gadget, Kind};
use lifengine_core::{Command, Model, Update, VENDOR, ipc};
use lifengine_device::centurion::{self, Headset};
use lifengine_device::report_mouse::{self, ReportMouse};
use ngine_core::adapters::{HardwareSnapshot, UsbInstance};
use ngine_core::device::Connection;
use ngine_ui::device_panel::Device;
use ngine_ui::{DetectedDevice, DeviceKind};

use crate::connection::EngineConnection;

pub fn connected(scan: &HardwareSnapshot) -> Vec<DetectedDevice> {
    let usb = scan.usb();
    if !usb.iter().any(|device| device.vid == VENDOR) {
        return Vec::new();
    }
    find(usb, snapshot())
        .into_iter()
        .map(|device| DetectedDevice {
            kind: device.kind,
            name: device.name,
            instance: Some(device.instance),
            shared_rgb: device.shared_rgb,
        })
        .collect()
}

fn snapshot() -> Vec<Gadget> {
    // Nawet zawieszony silnik może zatrzymać najwyżej jeden odczyt.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Vec::new();
    }
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("LifeNgine inventory".into())
        .spawn(move || {
            let _ = tx.send(read_state().unwrap_or_default());
            BUSY.store(false, Ordering::Release);
        });
    if reader.is_err() {
        BUSY.store(false, Ordering::Release);
        return Vec::new();
    }
    rx.recv_timeout(Duration::from_millis(180))
        .unwrap_or_default()
}

fn read_state() -> std::io::Result<Vec<Gadget>> {
    let (mut tx, mut rx) = ipc::connect()?;
    tx.send(&Command::Probe)?;
    // Pełna sesja wysyła najpierw konfigurację. Tryb RGB zwraca sam stan.
    for _ in 0..2 {
        if let Some(Update::State(state)) = rx.recv()? {
            let _ = tx.finish();
            remember(&state.gadgets);
            return Ok(state.gadgets);
        }
    }
    Ok(Vec::new())
}

pub(crate) fn device_kind(kind: Kind) -> Option<DeviceKind> {
    Some(match kind {
        Kind::Mouse => DeviceKind::Mouse,
        Kind::Keyboard => DeviceKind::Keyboard,
        Kind::Headset => DeviceKind::Headset,
        Kind::Wheel => DeviceKind::Wheel,
        Kind::Speaker => DeviceKind::Speakers,
        Kind::Other => return None,
    })
}

/// Urządzenie znalezione przez silnik albo rozpoznane po numerze USB.
struct Found {
    kind: DeviceKind,
    pid: u16,
    name: String,
    instance: String,
    protocol: Protocol,
    shared_rgb: bool,
}

impl Found {
    /// Opis dla wspólnego panelu. Kierownica ma własną stronę.
    fn into_shared(self) -> Option<Device> {
        if self.kind == DeviceKind::Wheel {
            return None;
        }
        Some(Device {
            kind: self.kind,
            connection: connection(self.protocol, self.pid, &self.instance),
            name: self.name,
            instance: self.instance,
        })
    }
}

fn connection(protocol: Protocol, pid: u16, instance: &str) -> Option<Arc<dyn Connection>> {
    let instance = instance.to_owned();
    Some(match protocol {
        Protocol::HidPlusPlus => Arc::new(EngineConnection::new(instance)),
        Protocol::G300 => Arc::new(ReportMouse::new(report_mouse::Model::G300, instance)),
        Protocol::G600 => Arc::new(ReportMouse::new(report_mouse::Model::G600, instance)),
        Protocol::Centurion => Arc::new(Headset::new(centurion::Model::find(pid)?, instance)),
        Protocol::Unknown => return None,
    })
}

/// Sprzęt dla wspólnego panelu. Działa w wątku okna, więc zamiast pytać
/// silnik, bierze jego ostatnią odpowiedź.
pub fn shared_devices() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    let gadgets = last_gadgets().clone();
    find(scan.usb(), gadgets)
        .into_iter()
        .filter_map(Found::into_shared)
        .collect()
}

/// Ostatnia lista silnika. Tylko z niej znamy urządzenia za odbiornikiem.
fn last_gadgets() -> MutexGuard<'static, Vec<Gadget>> {
    static LAST: Mutex<Vec<Gadget>> = Mutex::new(Vec::new());
    LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn remember(gadgets: &[Gadget]) {
    *last_gadgets() = gadgets.to_vec();
}

fn find(usb: &[UsbInstance], gadgets: Vec<Gadget>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let mut reported = Vec::new();
    for gadget in gadgets {
        let port = usb
            .iter()
            .find(|device| device.vid == VENDOR && device.id == gadget.usb_id());
        let (Some(port), Some(kind)) = (port, device_kind(gadget.kind)) else {
            continue;
        };
        let name = gadget.name.trim();
        if reported_pid(&gadget) != Some(port.pid)
            || name.is_empty()
            || name.chars().any(char::is_control)
        {
            continue;
        }
        reported.push(port.id.clone());
        found.push(Found {
            kind,
            pid: port.pid,
            name: name.into(),
            protocol: Protocol::HidPlusPlus,
            shared_rgb: gadget.software_rgb(),
            instance: gadget.instance,
        });
    }
    let silent = usb
        .iter()
        .filter(|device| device.vid == VENDOR && !reported.contains(&device.id));
    found.extend(silent.filter_map(known));
    found
}

/// Silnik zaczyna identyfikator urządzenia od numeru produktu USB.
fn reported_pid(gadget: &Gadget) -> Option<u16> {
    let hex = gadget.id.split(['-', '~']).next()?;
    u16::from_str_radix(hex, 16).ok()
}

fn known(device: &UsbInstance) -> Option<Found> {
    let (kind, name, protocol) = if let Some((model, _)) = Model::of(device.pid) {
        (DeviceKind::Wheel, model.name, Protocol::HidPlusPlus)
    } else {
        let product = Product::find(device.pid)?;
        (device_kind(product.kind)?, product.name, product.protocol)
    };
    Some(Found {
        kind,
        pid: device.pid,
        name: name.into(),
        instance: device.id.clone(),
        protocol,
        // Światłami do wspólnych efektów steruje tylko silnik.
        shared_rgb: protocol == Protocol::HidPlusPlus && kind != DeviceKind::Wheel,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid: VENDOR,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn usb_detection_excludes_unrelated_vendors_and_empty_receivers() {
        let usb = [
            usb(0xc260, "wheel"),
            usb(0xc543, "receiver"),
            UsbInstance {
                vid: 0x1234,
                ..usb(0xc08b, "other")
            },
            usb(0x0a78, "speakers"),
        ];
        let found = find(&usb, Vec::new());
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].kind, DeviceKind::Wheel);
        assert_eq!(found[1].kind, DeviceKind::Speakers);
    }

    #[test]
    fn active_session_names_override_usb_without_losing_wireless_devices() {
        let gadget = |id: &str, instance: &str, kind, name: &str| Gadget {
            id: id.into(),
            instance: instance.into(),
            name: name.into(),
            kind,
            ..Default::default()
        };
        let usb = [usb(0xc08b, "a"), usb(0xc543, "b")];
        let found = find(
            &usb,
            vec![
                gadget("C08B-00000123", "a", Kind::Mouse, "G502"),
                gadget("C543-00000124", "b:1", Kind::Keyboard, "G915"),
                gadget("C543-00000125", "b:2", Kind::Headset, "G733"),
                gadget("0A78", "c", Kind::Speaker, "Stale"),
            ],
        );
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].name, "G502");
        assert_eq!(found[1].kind, DeviceKind::Keyboard);
        assert_eq!(found[2].kind, DeviceKind::Headset);
        assert_eq!(found[2].instance, "b:2");
    }

    #[test]
    fn identical_mice_survive_mixed_discovery_and_stale_reports_are_ignored() {
        let usb = [usb(0xc08b, "a"), usb(0xc08b, "b")];
        let mouse = |instance: &str| Gadget {
            id: "C08B~serialless".into(),
            instance: instance.into(),
            kind: Kind::Mouse,
            name: "G502".into(),
            ..Default::default()
        };
        let found = find(&usb, vec![mouse("a"), mouse("removed")]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].instance, "a");
        assert_eq!(found[1].instance, "b");
        assert!(found[1].shared_rgb);
    }

    #[test]
    fn a_model_without_a_known_protocol_is_only_named() {
        let usb = [
            usb(0xc24e, "g500s"),
            usb(0xc24a, "g600"),
            usb(0xc260, "wheel"),
        ];
        let shared: Vec<_> = find(&usb, Vec::new())
            .into_iter()
            .inspect(|device| assert!(!device.shared_rgb))
            .filter_map(Found::into_shared)
            .collect();
        assert_eq!(shared.len(), 2);
        assert_eq!(shared[0].name, "Logitech G500s");
        assert!(shared[0].connection.is_none());
        assert!(shared[1].connection.is_some());
    }

    #[test]
    fn every_centurion_headset_has_a_described_model() {
        for pid in 0..=u16::MAX {
            let product = Product::find(pid);
            if product.is_some_and(|product| product.protocol == Protocol::Centurion) {
                assert!(centurion::Model::find(pid).is_some(), "{pid:04x}");
            }
        }
    }
}
