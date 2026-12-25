//! Wspólny transport HID. Integracje wybierają interfejs i kodują raporty.
//! Lista ścieżek nie otwiera urządzeń. Odczyt opisów i komunikacja należą
//! do wątków roboczych, nigdy do pętli renderowania okna.
use std::ffi::{CString, c_void};
use std::sync::Arc;
use std::sync::Mutex;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL,
    CM_NOTIFY_EVENT_DATA, CM_NOTIFY_EVENT_DATA_0_0, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0,
    CM_NOTIFY_FILTER_0_0, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification,
    CM_Unregister_Notification, CR_BUFFER_SMALL, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use windows::core::GUID;

pub use crate::adapters::{UsbInstance, usb_instance_for_hid, usb_instances};
use hidapi::HidApi;
pub use hidapi::{DeviceInfo, HidDevice, HidError, HidResult};

/// None oznacza błąd systemowy. Pusta lista oznacza odłączenie sprzętu.
pub fn interface_paths(class: &GUID) -> Option<Vec<String>> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    for _ in 0..3 {
        let mut len = 0;
        if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, class, None, flags) } != CR_SUCCESS
            || !(1..=4_194_304).contains(&len)
        {
            return None;
        }
        let mut data = vec![0u16; len as usize];
        match unsafe { CM_Get_Device_Interface_ListW(class, None, &mut data, flags) } {
            CR_SUCCESS => {
                return Some(
                    data.split(|&v| v == 0)
                        .take_while(|path| !path.is_empty())
                        .filter_map(|path| String::from_utf16(path).ok())
                        .collect(),
                );
            }
            CR_BUFFER_SMALL => continue,
            _ => return None,
        }
    }
    None
}

pub fn paths() -> Option<Vec<String>> {
    interface_paths(&GUID_DEVINTERFACE_HID)
}

/// Jeden kontekst na proces. Nie przełączamy globalnego trybu wykrywania
/// hidapi po starcie innej integracji. Transmisja nie blokuje tej sekcji.
fn with_api<T>(refresh: bool, action: impl FnOnce(&HidApi) -> HidResult<T>) -> HidResult<T> {
    static API: Mutex<Option<HidApi>> = Mutex::new(None);
    let mut slot = API.lock().unwrap_or_else(|error| error.into_inner());
    let api = match slot.as_mut() {
        Some(api) => {
            if refresh {
                api.refresh_devices()?;
            }
            api
        }
        None => slot.insert(HidApi::new()?),
    };
    action(api)
}

pub fn collections(vid: u16) -> HidResult<Vec<DeviceInfo>> {
    with_api(true, |api| {
        Ok(api
            .device_list()
            .filter(|d| d.vendor_id() == vid)
            .cloned()
            .collect())
    })
}

pub fn open_path(path: &str) -> HidResult<HidDevice> {
    let path = CString::new(path).map_err(|_| HidError::HidApiErrorEmpty)?;
    if path.as_bytes().is_empty() {
        return Err(HidError::HidApiErrorEmpty);
    }
    with_api(false, |api| api.open_path(&path))
}

/// Wszystkie kolekcje jednego egzemplarza USB.
pub fn instance_collections(
    vid: u16,
    pid: u16,
    instance: &str,
) -> Result<Vec<DeviceInfo>, crate::device::Error> {
    let belongs = |info: &DeviceInfo| {
        let path = info.path().to_str().ok();
        info.product_id() == pid && path.and_then(usb_instance_for_hid).as_deref() == Some(instance)
    };
    let mut devices = collections(vid).map_err(|_| crate::device::Error::Unavailable)?;
    devices.retain(belongs);
    Ok(devices)
}

/// Kolekcja HID, którą protokół urządzenia wybiera do rozmowy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Collection {
    pub vid: u16,
    pub pid: u16,
    /// Numer potrzebny tylko wtedy, gdy strona i funkcja HID się powtarzają.
    pub interface: Option<i32>,
    pub usage_page: u16,
    pub usage: u16,
}

impl Collection {
    fn describes(&self, info: &DeviceInfo) -> bool {
        info.vendor_id() == self.vid
            && info.product_id() == self.pid
            && info.usage_page() == self.usage_page
            && info.usage() == self.usage
            && self
                .interface
                .is_none_or(|number| number == info.interface_number())
    }

    /// Otwiera kolekcję dokładnie tego egzemplarza USB. Nigdy nie wybiera
    /// zastępczo innej sztuki o tym samym modelu.
    pub fn open(&self, instance: &str) -> Result<HidDevice, crate::device::Error> {
        use crate::device::Error;
        let devices = instance_collections(self.vid, self.pid, instance)?;
        let mut paths = devices
            .iter()
            .filter(|info| self.describes(info))
            .filter_map(|info| info.path().to_str().ok());
        let path = paths.next().ok_or(Error::Unavailable)?;
        if paths.next().is_some() {
            return Err(Error::Ambiguous);
        }
        open_path(path).map_err(|_| Error::Unavailable)
    }
}

/// Pierwszy bajt raportu to identyfikator wymagany przez HID.
pub fn send(device: &HidDevice, report: &[u8], feature: bool) -> HidResult<()> {
    if report.is_empty() {
        return Err(HidError::InvalidZeroSizeData);
    }
    if feature {
        device.send_feature_report(report)
    } else {
        device.write(report).map(drop)
    }
}

pub struct Watch {
    handle: HCMNOTIFICATION,
    context: Arc<Callback>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // Po pomyślnym wyrejestrowaniu żaden callback nie użyje już context.
        // Przy błędzie zachowujemy jedną referencję na potrzeby Windows.
        let status = unsafe { CM_Unregister_Notification(self.handle) };
        if status != CR_SUCCESS {
            std::mem::forget(self.context.clone());
            eprintln!("wyrejestrowanie powiadomień HID: {status:?}");
        }
    }
}

type Callback = Box<dyn Fn(Option<String>) + Send + Sync>;

/// Windows przekazuje zamkniętą ścieżkę przy odłączeniu, None przy ponownym skanie.
/// Callback powinien jedynie powiadomić wątek roboczy.
pub fn watch(notify: impl Fn(Option<String>) + Send + Sync + 'static) -> Option<Watch> {
    unsafe extern "system" fn changed(
        _: HCMNOTIFICATION,
        context: *const c_void,
        action: CM_NOTIFY_ACTION,
        event: *const CM_NOTIFY_EVENT_DATA,
        bytes: u32,
    ) -> u32 {
        // SAFETY: kontekst żyje do zakończenia CM_Unregister_Notification.
        let callback = unsafe { &*context.cast::<Callback>() };
        let removed = if action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL && !event.is_null() {
            // SAFETY: Windows określa długość zmiennej części przez EventDataSize.
            let data = unsafe { std::slice::from_raw_parts(event.cast::<u8>(), bytes as usize) };
            removed_path(data)
        } else {
            None
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(removed)));
        0
    }
    let filter = CM_NOTIFY_FILTER {
        cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        u: CM_NOTIFY_FILTER_0 {
            DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                ClassGuid: GUID_DEVINTERFACE_HID,
            },
        },
        ..Default::default()
    };
    let context: Arc<Callback> = Arc::new(Box::new(notify));
    let mut handle = HCMNOTIFICATION::default();
    let status = unsafe {
        CM_Register_Notification(
            &filter,
            Some(Arc::as_ptr(&context).cast()),
            Some(changed),
            &mut handle,
        )
    };
    if status != CR_SUCCESS {
        eprintln!("powiadomienia o urządzeniach: {status:?}");
        return None;
    }
    Some(Watch { handle, context })
}

// SymbolicLink jest tablicą o zmiennym rozmiarze. Nie zakładamy,
// że za jej buforem znajduje się jeszcze jeden znak kończący.
const PATH_OFFSET: usize = std::mem::offset_of!(CM_NOTIFY_EVENT_DATA, u)
    + std::mem::offset_of!(CM_NOTIFY_EVENT_DATA_0_0, SymbolicLink);

fn removed_path(data: &[u8]) -> Option<String> {
    let path: Vec<u16> = data
        .get(PATH_OFFSET..)?
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let end = path.iter().position(|&n| n == 0)?;
    if end == 0 {
        return None;
    }
    String::from_utf16(&path[..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_reads_only_the_reported_symbolic_link() {
        let mut data = vec![0; PATH_OFFSET];
        assert!(removed_path(&data[..4]).is_none());
        data.extend("hid#device#2".encode_utf16().flat_map(u16::to_le_bytes));
        assert!(removed_path(&data).is_none());
        data.extend([0, 0, 1, 0]);
        assert_eq!(removed_path(&data).as_deref(), Some("hid#device#2"));
    }

    #[test]
    fn rejects_incomplete_paths_before_initializing_hid() {
        assert!(open_path("").is_err());
        assert!(open_path("first\0second").is_err());
    }

    #[test]
    #[ignore = "Odczyt bieżącego drzewa urządzeń Windows bez otwierania HID"]
    fn physical_usb_instances_match_hid_paths() {
        let devices = usb_instances();
        let mut hits = 0;
        for path in paths().unwrap() {
            if let Some(id) = usb_instance_for_hid(&path) {
                assert!(devices.iter().any(|d| d.id == id));
                hits += 1;
            }
        }
        eprintln!("{} USB, {} HID", devices.len(), hits);
        assert!(hits > 0);
    }
}
