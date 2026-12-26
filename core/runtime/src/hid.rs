//! Wspólny transport HID. Integracje wybierają interfejs i kodują raporty.
//! Lista ścieżek nie otwiera urządzeń. Odczyt opisów i komunikacja należą
//! do wątków roboczych, nigdy do pętli renderowania okna.
use std::ffi::CString;
use std::sync::Mutex;

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::{Watch, interface_paths, paths, watch};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Watch, paths, watch};

pub use crate::adapters::{UsbInstance, usb_instance_for_hid, usb_instances};
use hidapi::HidApi;
pub use hidapi::{DeviceInfo, HidDevice, HidError, HidResult};

/// Jeden kontekst na proces. Nie przełączamy globalnego trybu wykrywania
/// hidapi po starcie innej integracji. Transmisja nie blokuje tej sekcji.
pub(crate) fn with_api<T>(
    refresh: bool,
    action: impl FnOnce(&HidApi) -> HidResult<T>,
) -> HidResult<T> {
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

/// Linux ponownie przydziela numery hidraw. Po otwarciu uchwytu, ale
/// przed pierwszym raportem, potwierdzamy identyfikator z wcześniejszego skanu.
pub fn open_instance_path(path: &str, instance: &str) -> HidResult<HidDevice> {
    let device = open_path(path)?;
    #[cfg(target_os = "linux")]
    if usb_instance_for_hid(path).as_deref() != Some(instance) {
        return Err(HidError::HidApiErrorEmpty);
    }
    #[cfg(windows)]
    let _ = instance;
    Ok(device)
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
        if paths.any(|other| !cfg!(target_os = "linux") || other != path) {
            return Err(Error::Ambiguous);
        }
        open_instance_path(path, instance).map_err(|_| Error::Unavailable)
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

#[cfg(test)]
mod tests {
    use super::*;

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
