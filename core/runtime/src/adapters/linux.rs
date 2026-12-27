//! Dane sysfs pochodzą z drzewa jądra. Skan nie otwiera plików urządzeń.
use super::{Adapter, UsbDescription, UsbInstance};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

fn attr(dir: &Path, field: &str) -> Option<String> {
    let value = fs::read_to_string(dir.join(field)).ok()?;
    let value = value.trim();
    (!value.is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

fn hex(dir: &Path, field: &str) -> Option<u32> {
    let value = attr(dir, field)?;
    u32::from_str_radix(value.trim_start_matches("0x"), 16).ok()
}

pub(super) fn base_board() -> Option<(String, String)> {
    let dmi = Path::new("/sys/class/dmi/id");
    Some((attr(dmi, "board_vendor")?, attr(dmi, "board_name")?))
}

fn pci_adapter(dir: &Path) -> Option<Adapter> {
    // Klasa PCI 03 obejmuje też GPU bez aktywnego złącza obrazu.
    if hex(dir, "class")? >> 16 != 3 {
        return None;
    }
    let vendor = hex(dir, "vendor")?;
    let device = hex(dir, "device")?;
    let subsystem = hex(dir, "subsystem_vendor")? | (hex(dir, "subsystem_device")? << 16);
    let name = attr(dir, "label").unwrap_or_else(|| format!("PCI {vendor:04X}:{device:04X}"));
    Some(Adapter {
        vendor,
        device,
        subsystem,
        name,
    })
}

pub fn adapters() -> Vec<Adapter> {
    fs::read_dir("/sys/bus/pci/devices")
        .into_iter()
        .flatten()
        .filter_map(|entry| pci_adapter(&entry.ok()?.path()))
        .collect()
}

fn usb_device(dir: &Path) -> Option<UsbDescription> {
    let vid = u16::try_from(hex(dir, "idVendor")?).ok()?;
    let pid = u16::try_from(hex(dir, "idProduct")?).ok()?;
    let serial = attr(dir, "serial").unwrap_or_default().to_ascii_lowercase();
    // Część odbiorników jednego modelu zgłasza identyczny numer seryjny.
    // Nazwa węzła USB (np. 1-3.2) odróżnia gniazda, a w przeciwieństwie
    // do hidrawN nie zmienia się po ponownym podłączeniu do tego portu.
    let port = dir.file_name()?.to_str()?;
    // G510 enumerates in audio mode on the same physical port.
    let model = if (vid, pid) == (0x046d, 0xc22e) {
        0xc22d
    } else {
        pid
    };
    let digest = Sha256::digest(format!("usb:{vid:04x}:{model:04x}:{port}:{serial}"));
    let id = format!(
        "{:032x}",
        u128::from_be_bytes(digest[..16].try_into().ok()?)
    );
    Some(UsbDescription {
        usb: UsbInstance { vid, pid, id },
        product: attr(dir, "product").unwrap_or_default(),
        serial,
    })
}

pub fn usb_descriptions() -> Vec<UsbDescription> {
    let mut list: Vec<_> = fs::read_dir("/sys/bus/usb/devices")
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            // Identyfikatory z dwukropkiem dotyczą interfejsów, nie urządzeń.
            if path.file_name()?.to_str()?.contains(':') {
                return None;
            }
            usb_device(&path)
        })
        .collect();
    list.sort_unstable_by(|a, b| a.usb.cmp(&b.usb));
    list
}

pub fn usb_instances() -> Vec<UsbInstance> {
    usb_descriptions().into_iter().map(|d| d.usb).collect()
}

/// Katalog urządzenia w sysfs. Jego nazwa to gniazdo, np. `1-3.2`.
pub fn usb_node(instance: &str) -> Option<std::path::PathBuf> {
    fs::read_dir("/sys/bus/usb/devices")
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .find(|path| usb_device(path).is_some_and(|device| device.usb.id == instance))
}

pub fn usb_instance_for_hid(path: &str) -> Option<String> {
    instance_at(Path::new("/sys/class/hidraw"), path)
}

pub(crate) fn usb_model_for_hid(path: &str) -> Option<(u16, u16)> {
    let interface = interface_at(Path::new("/sys/class/hidraw"), path)?;
    let device = usb_device(interface.parent()?)?.usb;
    Some((device.vid, device.pid))
}

fn interface_at(class: &Path, path: &str) -> Option<std::path::PathBuf> {
    let name = path.strip_prefix("/dev/")?;
    let index = name.strip_prefix("hidraw")?;
    if index.is_empty() || !index.bytes().all(|n| n.is_ascii_digit()) {
        return None;
    }
    let hid = class.join(name).join("device").canonicalize().ok()?;
    // Ściśle rodzic interfejsu USB. Szukanie dowolnego przodka mogłoby
    // przypisać odłączony interfejs do huba lub Bluetooth do jego odbiornika.
    let interface = hid.parent()?;
    let (port, _) = interface.file_name()?.to_str()?.split_once(':')?;
    let usb = interface.parent()?;
    if usb.file_name()?.to_str()? != port {
        return None;
    }
    Some(interface.to_owned())
}

fn instance_at(class: &Path, path: &str) -> Option<String> {
    let interface = interface_at(class, path)?;
    Some(usb_device(interface.parent()?)?.usb.id)
}

pub(crate) fn usb_interface_for_hid(path: &str) -> Option<u8> {
    let interface = interface_at(Path::new("/sys/class/hidraw"), path)?;
    u8::try_from(hex(&interface, "bInterfaceNumber")?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn hid_collections_share_one_physical_port_and_never_fall_back_to_a_hub() {
        let root = tempfile::tempdir().unwrap();
        let sys = root.path();
        let device = |name| {
            let dir = sys.join(name);
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("idVendor"), "1038\n").unwrap();
            fs::write(dir.join("idProduct"), "183c\n").unwrap();
            fs::write(dir.join("serial"), "ABC123\n").unwrap();
            dir
        };
        let usb = device("1-2");
        let a = usb_device(&usb).unwrap();
        let b = usb_device(&device("1-3")).unwrap();
        assert_eq!((a.usb.vid, a.usb.pid), (0x1038, 0x183c));
        assert_eq!(a.usb.id.len(), 32);
        assert_eq!(a.serial, "abc123");
        assert_ne!(a.usb, b.usb);
        for n in 0..2 {
            let hid = usb.join(format!("1-2:1.{n}/0003:1038:183C.001{n}"));
            fs::create_dir_all(&hid).unwrap();
            let class = sys.join(format!("hidraw{n}"));
            fs::create_dir(&class).unwrap();
            symlink(&hid, class.join("device")).unwrap();
            assert_eq!(
                instance_at(sys, &format!("/dev/hidraw{n}")).as_ref(),
                Some(&a.usb.id)
            );
        }
        assert!(instance_at(sys, "/dev/hidraw0/../hidraw1").is_none());
        assert!(instance_at(sys, "/dev/hidraw3").is_none());
        fs::remove_file(usb.join("idVendor")).unwrap();
        assert!(instance_at(sys, "/dev/hidraw0").is_none());
    }

    #[test]
    fn only_display_controllers_are_gpus_and_subsystem_vendor_comes_first() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for (attr, value) in [
            ("class", "0x030200"),
            ("vendor", "0x10de"),
            ("device", "0x1234"),
            ("subsystem_vendor", "0x1458"),
            ("subsystem_device", "0x4567"),
        ] {
            fs::write(dir.join(attr), value).unwrap();
        }
        let gpu = pci_adapter(dir).unwrap();
        assert_eq!(gpu.subsystem, 0x45671458);
        assert_eq!(gpu.subsystem_vendor(), 0x1458);
        fs::write(dir.join("class"), "0x040300").unwrap();
        assert!(pci_adapter(dir).is_none());
    }
}
