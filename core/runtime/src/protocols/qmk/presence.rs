//! Klawiatury z interfejsem QMK według systemu, bez otwierania ich.

/// Egzemplarze USB z kolekcją FF60, 61. Mają ją także urządzenia bez QMK, więc
/// o tym, co to jest, rozstrzyga dopiero `keymap::identify`.
#[cfg(windows)]
pub fn raw_hid_instances() -> Vec<String> {
    let paths = crate::hid::paths().unwrap_or_default();
    let mut instances: Vec<_> = paths
        .iter()
        .filter(|path| hardware_ids(path).is_some_and(|ids| is_raw_hid(&ids)))
        .filter_map(|path| crate::hid::usb_instance_for_hid(path))
        .collect();
    instances.sort_unstable();
    instances.dedup();
    instances
}

#[cfg(target_os = "linux")]
pub fn raw_hid_instances() -> Vec<String> {
    crate::hid::with_api(true, |api| {
        let mut ids: Vec<_> = api
            .device_list()
            .filter(|d| d.usage_page() == super::USAGE_PAGE && d.usage() == super::USAGE)
            .filter_map(|d| crate::hid::usb_instance_for_hid(d.path().to_str().ok()?))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    })
    .unwrap_or_default()
}

/// Lista tekstów zakończonych zerami, dokładnie taka, jaką podaje Windows.
#[cfg(windows)]
fn hardware_ids(path: &str) -> Option<Vec<u16>> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_Get_Device_Interface_PropertyW, CM_LOCATE_DEVNODE_NORMAL,
        CM_Locate_DevNodeW, CR_SUCCESS, MAX_DEVICE_ID_LEN,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_HardwareIds, DEVPKEY_Device_InstanceId, DEVPROP_TYPE_STRING,
        DEVPROP_TYPE_STRING_LIST, DEVPROPTYPE,
    };
    use windows::core::{HSTRING, PCWSTR};

    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut bytes = size_of_val(&id) as u32;
    let mut kind = DEVPROPTYPE::default();
    let mut node = 0;
    let mut ids = vec![0u16; 1024];
    // SAFETY: bufory żyją do końca wywołań, a rozmiary podajemy w bajtach.
    // Identyfikator trafia dalej tylko z kończącym zerem.
    let found = unsafe {
        CM_Get_Device_Interface_PropertyW(
            &HSTRING::from(path),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(id.as_mut_ptr().cast()),
            &mut bytes,
            0,
        ) == CR_SUCCESS
            && kind == DEVPROP_TYPE_STRING
            && id.contains(&0)
            && CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
                == CR_SUCCESS
    };
    if !found {
        return None;
    }
    let mut bytes = size_of_val(&ids[..]) as u32;
    let read = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_HardwareIds,
            &mut kind,
            Some(ids.as_mut_ptr().cast()),
            &mut bytes,
            0,
        )
    };
    ids.truncate(bytes as usize / 2);
    (read == CR_SUCCESS && kind == DEVPROP_TYPE_STRING_LIST).then_some(ids)
}

#[cfg(windows)]
fn is_raw_hid(ids: &[u16]) -> bool {
    ids.split(|unit| *unit == 0)
        .filter_map(|id| String::from_utf16(id).ok())
        .any(|id| id.eq_ignore_ascii_case("HID_DEVICE_UP:FF60_U:0061"))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_collection_is_recognised_by_its_exact_identifier() {
        let ids = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let keyboard = "HID\\VID_4B42&PID_6067&MI_01\0HID_DEVICE_UP:FF60_U:0061\0HID_DEVICE\0\0";
        assert!(is_raw_hid(&ids(keyboard)));
        assert!(!is_raw_hid(&ids("HID_DEVICE_UP:FF60_U:0062\0\0")));
        assert!(!is_raw_hid(&ids("HID_DEVICE_UP:0001_U:0006\0\0")));
        assert!(!is_raw_hid(&[]));
    }

    #[test]
    #[ignore = "Odczyt bieżącego drzewa urządzeń Windows bez otwierania HID"]
    fn windows_describes_every_collection_by_its_usage() {
        let paths = crate::hid::paths().unwrap();
        let described = paths.iter().filter(|path| {
            let ids = hardware_ids(path).unwrap_or_default();
            String::from_utf16_lossy(&ids).contains("HID_DEVICE_UP:")
        });
        let count = described.count();
        eprintln!("{} HID, {count} z opisem", paths.len());
        assert!(count > 0);
    }
}
