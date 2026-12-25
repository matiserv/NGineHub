//! Pasywne wykrywanie. Pytamy Windows o identyfikatory USB, a działający
//! silnik jedynie o ostatnią listę urządzeń. Bez otwierania HID i startu usług.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use lifengine_core::gadget::{Gadget, Kind};
use lifengine_core::{Command, Model, Update, VENDOR, ipc};
use ngine_core::adapters::UsbInstance;
use ngine_ui::{DetectedDevice, DeviceKind};

pub fn connected(scan: &ngine_core::adapters::HardwareSnapshot) -> Vec<DetectedDevice> {
    let usb = scan.usb();
    if !usb.iter().any(|device| device.vid == VENDOR) {
        return Vec::new();
    }
    devices(usb, snapshot())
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

fn devices(usb: &[UsbInstance], gadgets: Vec<Gadget>) -> Vec<DetectedDevice> {
    let mut found = Vec::new();
    let mut reported = Vec::new();
    for gadget in gadgets {
        let Some(pid) = gadget
            .id
            .split(['-', '~'])
            .next()
            .and_then(|hex| u16::from_str_radix(hex, 16).ok())
        else {
            continue;
        };
        if !usb
            .iter()
            .any(|device| device.vid == VENDOR && device.pid == pid && device.id == gadget.usb_id())
        {
            continue;
        }
        let Some(kind) = device_kind(gadget.kind) else {
            continue;
        };
        let name = gadget.name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            continue;
        }
        reported.push(gadget.usb_id().to_owned());
        found.push(DetectedDevice {
            kind,
            name: name.into(),
            shared_rgb: gadget.software_rgb(),
            instance: Some(gadget.instance),
        });
    }
    for device in usb {
        if device.vid == VENDOR
            && !reported.contains(&device.id)
            && let Some((kind, name)) = known(device.pid)
        {
            found.push(DetectedDevice {
                kind,
                name: name.into(),
                instance: Some(device.id.clone()),
                shared_rgb: kind != DeviceKind::Wheel,
            });
        }
    }
    found
}

// Identyfikatory urządzeń, bez odbiorników, które mogą nie mieć
// podłączonego sprzętu. Źródła w URZADZENIA.md.
fn known(pid: u16) -> Option<(DeviceKind, &'static str)> {
    use DeviceKind::*;
    if let Some((model, _)) = Model::of(pid) {
        return Some((Wheel, model.name));
    }
    Some(match pid {
        0xc07d => (Mouse, "Logitech G502"),
        0xc07e => (Mouse, "Logitech G402"),
        0xc080 => (Mouse, "Logitech G303"),
        0xc083 => (Mouse, "Logitech G403 Prodigy"),
        0xc084 => (Mouse, "Logitech G203"),
        0xc088 => (Mouse, "Logitech G Pro Wireless"),
        0xc08b => (Mouse, "Logitech G502 HERO"),
        0xc092 => (Mouse, "Logitech G102/G203 LIGHTSYNC"),
        0xc332 => (Mouse, "Logitech G502 Proteus Spectrum"),
        0xc32b => (Keyboard, "Logitech G910 Orion Spark"),
        0xc335 => (Keyboard, "Logitech G910 Orion Spectrum"),
        0xc336 => (Keyboard, "Logitech G213 Prodigy"),
        0xc33a => (Keyboard, "Logitech G413"),
        0xc33e => (Keyboard, "Logitech G915"),
        0xc33f => (Keyboard, "Logitech G815"),
        0x0aaa => (Headset, "Logitech G PRO X"),
        0x0a89 => (Headset, "Logitech G635"),
        0x0a78 => (Speakers, "Logitech G560"),
        _ => return None,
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
        let found = devices(&usb, Vec::new());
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
        let found = devices(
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
        assert_eq!(found[2].instance.as_deref(), Some("b:2"));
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
        let found = devices(&usb, vec![mouse("a"), mouse("removed")]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].instance.as_deref(), Some("a"));
        assert_eq!(found[1].instance.as_deref(), Some("b"));
        assert!(found[1].shared_rgb);
    }
}
