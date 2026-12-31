//! Urządzenia HID połączone przez Bluetooth. Węzeł USB mówi wtedy tylko
//! o radiu w komputerze, więc egzemplarz poznajemy po sparowanym urządzeniu.

use super::{UsbDescription, UsbInstance};

/// Połączone teraz urządzenia, każde raz, choć może mieć wiele kolekcji.
pub fn bluetooth_descriptions() -> Vec<UsbDescription> {
    let mut found: Vec<_> = crate::hid::paths()
        .unwrap_or_default()
        .iter()
        .filter_map(|path| device(path))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
        .into_iter()
        .map(|usb| UsbDescription {
            usb,
            product: String::new(),
            // Adres radiowy to dane prywatne. Zostaje tylko w skrócie klucza.
            serial: String::new(),
        })
        .collect()
}

/// Egzemplarz, do którego należy kolekcja: węzeł USB albo urządzenie Bluetooth.
pub fn instance_for_hid(path: &str) -> Option<String> {
    match is_bluetooth(path) {
        true => Some(device(path)?.id),
        false => super::usb_instance_for_hid(path),
    }
}

/// Procent baterii, który system sam odczytał z urządzenia. Windows zna go
/// tylko dla Bluetooth LE. Do urządzenia nic przy tym nie trafia.
pub fn bluetooth_battery(instance: &UsbInstance) -> Option<u8> {
    #[cfg(windows)]
    {
        let paths = crate::hid::paths()?;
        let mut paths = paths.iter();
        let path = paths.find(|path| device(path).as_ref() == Some(instance))?;
        windows::battery(path)
    }
    #[cfg(not(windows))]
    {
        let _ = instance;
        None
    }
}

#[cfg(windows)]
use windows::device;
#[cfg(windows)]
pub use windows::is_bluetooth;

#[cfg(windows)]
mod windows {
    use super::UsbInstance;
    use crate::adapters::{hid_node, interface_key, parent_node};

    /// Usługi HID w Bluetooth: klasycznym i LE.
    const SERVICES: [&str; 2] = [
        "{00001124-0000-1000-8000-00805f9b34fb}",
        "{00001812-0000-1000-8000-00805f9b34fb}",
    ];

    pub fn is_bluetooth(path: &str) -> bool {
        let hardware = path.split('#').nth(1).unwrap_or_default();
        SERVICES.iter().any(|service| {
            let start = hardware.get(..service.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(service))
        })
    }

    pub(super) fn device(path: &str) -> Option<UsbInstance> {
        let (vid, pid) = is_bluetooth(path).then(|| model(path))??;
        let (node, _) = hid_node(path)?;
        let (_, parent) = parent_node(node)?;
        let parent = parent.to_ascii_lowercase();
        // Inny rodzic nie zawiera adresu urządzenia, tylko położenie na liście.
        (parent.starts_with("bthenum\\") || parent.starts_with("bthledevice\\")).then(|| {
            UsbInstance {
                vid,
                pid,
                id: interface_key(&parent),
            }
        })
    }

    /// Poziom stoi na węźle samego urządzenia, dwa piętra nad kolekcją HID.
    pub(super) fn battery(path: &str) -> Option<u8> {
        use windows::Win32::{
            Devices::{
                DeviceAndDriverInstallation::{CM_Get_DevNode_PropertyW, CR_SUCCESS},
                Properties::{DEVPROP_TYPE_BYTE, DEVPROPTYPE},
            },
            Foundation::DEVPROPKEY,
        };
        const LEVEL: DEVPROPKEY = DEVPROPKEY {
            fmtid: windows::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
            pid: 2,
        };
        let (mut node, _) = hid_node(path)?;
        for _ in 0..4 {
            let (mut level, mut size) = (0u8, 1u32);
            let mut kind = DEVPROPTYPE::default();
            // SAFETY: bufor ma jeden bajt i taki rozmiar podajemy.
            let result = unsafe {
                CM_Get_DevNode_PropertyW(node, &LEVEL, &mut kind, Some(&mut level), &mut size, 0)
            };
            if result == CR_SUCCESS && kind == DEVPROP_TYPE_BYTE && size == 1 {
                return (level <= 100).then_some(level);
            }
            (node, _) = parent_node(node)?;
        }
        None
    }

    /// `VID&0002054c` w klasycznym Bluetooth i `VID&02045e` w LE: przed numerem
    /// producenta stoi numer organizacji, która go nadała.
    pub(super) fn model(path: &str) -> Option<(u16, u16)> {
        let hardware = path.split('#').nth(1)?.to_ascii_lowercase();
        let number = |name: &str| {
            let (_, rest) = hardware.split_once(name)?;
            let digits = rest.split(|c: char| !c.is_ascii_hexdigit()).next()?;
            u16::from_str_radix(digits.get(digits.len().checked_sub(4)?..)?, 16).ok()
        };
        Some((number("vid&")?, number("pid&")?))
    }
}

#[cfg(target_os = "linux")]
use linux::device;
#[cfg(target_os = "linux")]
pub use linux::is_bluetooth;

#[cfg(target_os = "linux")]
mod linux {
    use super::UsbInstance;
    use sha2::{Digest, Sha256};
    use std::path::Path;

    const CLASS: &str = "/sys/class/hidraw";

    pub fn is_bluetooth(path: &str) -> bool {
        device(path).is_some()
    }

    pub(super) fn device(path: &str) -> Option<UsbInstance> {
        device_at(Path::new(CLASS), path)
    }

    pub(super) fn device_at(class: &Path, path: &str) -> Option<UsbInstance> {
        let name = path.strip_prefix("/dev/")?;
        let index = name.strip_prefix("hidraw")?;
        if index.is_empty() || !index.bytes().all(|n| n.is_ascii_digit()) {
            return None;
        }
        let info = std::fs::read_to_string(class.join(name).join("device/uevent")).ok()?;
        let line = |key: &str| info.lines().find_map(|line| line.strip_prefix(key));
        let mut id = line("HID_ID=")?.split(':');
        let mut number = || u32::from_str_radix(id.next()?, 16).ok();
        const BUS_BLUETOOTH: u32 = 5;
        if number()? != BUS_BLUETOOTH {
            return None;
        }
        let vid = u16::try_from(number()?).ok()?;
        let pid = u16::try_from(number()?).ok()?;
        let address = line("HID_UNIQ=").filter(|address| !address.is_empty())?;
        let key = format!("bluetooth:{vid:04x}:{pid:04x}:{}", address.to_lowercase());
        let digest = Sha256::digest(key);
        let id = u128::from_be_bytes(digest[..16].try_into().ok()?);
        Some(UsbInstance {
            vid,
            pid,
            id: format!("{id:032x}"),
        })
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn is_bluetooth(_: &str) -> bool {
    false
}

#[cfg(not(any(windows, target_os = "linux")))]
fn device(_: &str) -> Option<UsbInstance> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_model_is_read_from_classic_and_low_energy_paths() {
        let classic = r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0ce6#8&1&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let energy = r"\\?\HID#{00001812-0000-1000-8000-00805F9B34FB}_Dev_VID&02045E_PID&0B13_REV&0509_aabbccddeeff&IG_00#9&1&0&0000#{4d1e55b2}";
        assert_eq!(windows::model(classic), Some((0x054c, 0x0ce6)));
        assert_eq!(windows::model(energy), Some((0x045e, 0x0b13)));
        assert!(is_bluetooth(classic) && is_bluetooth(energy));
        let cable = r"\\?\hid#vid_054c&pid_0ce6&mi_03#8&1&0&0000#{4d1e55b2}";
        assert!(!is_bluetooth(cable) && !is_bluetooth("") && !is_bluetooth("a#b"));
        // Bez węzła w systemie nie zgadujemy egzemplarza.
        assert_eq!(device(classic), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_paired_device_is_known_by_its_address_and_a_cable_is_left_to_usb() {
        let class = tempfile::tempdir().unwrap();
        let write = |number: u8, text: &str| {
            let dir = class.path().join(format!("hidraw{number}/device"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("uevent"), text).unwrap();
        };
        write(
            0,
            "HID_ID=0005:0000054C:00000CE6\nHID_UNIQ=aa:bb:cc:dd:ee:01\n",
        );
        write(
            1,
            "HID_ID=0005:0000054C:00000CE6\nHID_UNIQ=aa:bb:cc:dd:ee:02\n",
        );
        write(
            2,
            "HID_ID=0003:0000054C:00000CE6\nHID_UNIQ=aa:bb:cc:dd:ee:01\n",
        );
        write(3, "HID_ID=0005:0000054C:00000CE6\nHID_UNIQ=\n");
        let at = |n: u8| linux::device_at(class.path(), &format!("/dev/hidraw{n}"));
        let first = at(0).unwrap();
        assert_eq!((first.vid, first.pid, first.id.len()), (0x054c, 0x0ce6, 32));
        assert_ne!(first.id, at(1).unwrap().id);
        assert!(at(2).is_none() && at(3).is_none() && at(4).is_none());
    }
}
