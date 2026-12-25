//! Podłączone urządzenia, które udostępniają dany interfejs Windows.

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows_core::{GUID, PCWSTR};

/// Ścieżki do otwarcia urządzeń. Nie otwiera żadnego z nich.
pub fn paths(interface: &GUID) -> Vec<String> {
    let mut length = 0;
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    let mut paths;
    unsafe {
        let result =
            CM_Get_Device_Interface_List_SizeW(&mut length, interface, PCWSTR::null(), flags);
        if result != CR_SUCCESS {
            return Vec::new();
        }
        paths = vec![0u16; length as usize];
        let result = CM_Get_Device_Interface_ListW(interface, PCWSTR::null(), &mut paths, flags);
        if result != CR_SUCCESS {
            return Vec::new();
        }
    }
    let paths = paths.split(|c| *c == 0).filter(|path| !path.is_empty());
    paths.map(String::from_utf16_lossy).collect()
}
