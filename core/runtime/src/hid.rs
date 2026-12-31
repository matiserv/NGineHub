//! Wspólny transport HID. Integracje wybierają interfejs i kodują raporty.
//! Lista ścieżek nie otwiera urządzeń. Odczyt opisów i komunikacja należą
//! do wątków roboczych, nigdy do pętli renderowania okna.
//! Każda otwarta kolekcja zapisuje rozmowę w `trace`, dlatego integracje nie
//! używają `hidapi` bezpośrednio.
use std::ffi::CString;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

mod device;
pub mod lent;
mod survey;
#[cfg(windows)]
mod win;

/// Wielkość raportu wyjściowego danej kolekcji z jej deskryptora HID.
#[cfg(windows)]
pub fn output_length(path: &str) -> Option<usize> {
    win::output_length(path)
}

/// Wielkość raportu Feature według deskryptora wybranej kolekcji.
#[cfg(windows)]
pub fn feature_length(path: &str) -> Option<usize> {
    win::feature_length(path)
}
#[cfg(windows)]
pub use win::{Watch, interface_paths, paths, watch};
#[cfg(windows)]
use win::{descriptor, serial, shape};
#[cfg(windows)]
pub(crate) use win::{model, spot};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Watch, paths, watch};
#[cfg(target_os = "linux")]
use linux::{descriptor, serial, shape};
#[cfg(target_os = "linux")]
pub(crate) use linux::{model, spot};

pub use crate::adapters::{UsbInstance, instance_for_hid, usb_instance_for_hid, usb_instances};
use crate::trace;
pub use device::HidDevice;
#[cfg(windows)]
pub use device::Requests;
use hidapi::HidApi;
pub use hidapi::{DeviceInfo, HidError, HidResult, MAX_REPORT_DESCRIPTOR_SIZE};
pub use survey::{Interface, Shape, describe, survey};

/// Opis raportów jednej wybranej kolekcji bez skanowania pozostałych
/// urządzeń. Nadawca nadal otwiera uchwyt dla konkretnego egzemplarza.
pub fn report_shape(path: &str) -> Option<Shape> {
    let instance = instance_for_hid(path)?;
    let _hold = lent::enter(&instance).ok()?;
    shape(path)
}

/// Jeden kontekst na proces. Nie przełączamy globalnego trybu wykrywania
/// hidapi po starcie innej integracji. Transmisja nie blokuje tej sekcji.
pub(crate) fn with_api<T>(
    refresh: bool,
    action: impl FnOnce(&HidApi) -> HidResult<T>,
) -> HidResult<T> {
    static API: Mutex<Option<Listed>> = Mutex::new(None);
    let mut slot = API.lock().unwrap_or_else(|error| error.into_inner());
    let turn = || {
        // Spis w Windows pyta każde urządzenie o nazwę i numer seryjny, a to,
        // które nagrywa inny program, ma nie dostać od nas nic.
        #[cfg(windows)]
        return lent::enter_any();
        #[cfg(not(windows))]
        HidResult::Ok(())
    };
    let listed = match slot.as_mut() {
        Some(listed) => {
            if refresh || listed.old {
                listed.old = true;
                if let Ok(_turn) = turn() {
                    listed.api.refresh_devices()?;
                    listed.old = false;
                }
            }
            listed
        }
        None => slot.insert(match turn() {
            Ok(_turn) => Listed {
                api: HidApi::new()?,
                old: false,
            },
            Err(_) => {
                HidApi::disable_device_discovery();
                Listed {
                    api: HidApi::new()?,
                    old: true,
                }
            }
        }),
    };
    POSTPONED.store(listed.old, Ordering::Relaxed);
    action(&listed.api)
}

static POSTPONED: AtomicBool = AtomicBool::new(false);

/// Ostatni spis urządzeń może być stary, bo trwało nagrywanie. Trzeba go
/// powtórzyć.
pub fn is_survey_postponed() -> bool {
    POSTPONED.load(Ordering::Relaxed)
}

struct Listed {
    api: HidApi,
    /// Spis czeka na koniec nagrania.
    old: bool,
}

fn matching(api: &HidApi, vid: u16) -> Vec<DeviceInfo> {
    api.device_list()
        .filter(|d| d.vendor_id() == vid)
        .cloned()
        .collect()
}

pub fn collections(vid: u16) -> HidResult<Vec<DeviceInfo>> {
    with_api(true, |api| Ok(matching(api, vid)))
}

/// Tylko bieżący spis. Sprawdzamy odroczenie pod tą samą blokadą co odczyt,
/// zanim inny wątek zdąży odświeżyć listę.
pub fn surveyed_collections(vid: u16) -> HidResult<Option<Vec<DeviceInfo>>> {
    with_api(true, |api| {
        Ok((!is_survey_postponed()).then(|| matching(api, vid)))
    })
}

pub fn open_path(path: &str) -> HidResult<HidDevice> {
    open_checked(path, None)
}

fn open_checked(path: &str, expected: Option<&str>) -> HidResult<HidDevice> {
    let name = CString::new(path).map_err(|_| HidError::HidApiErrorEmpty)?;
    if name.as_bytes().is_empty() {
        return Err(HidError::HidApiErrorEmpty);
    }
    let watched = lent::Watched::new(path, expected)?;
    let held = watched.enter()?;
    let result = with_api(false, |api| api.open_path(&name));
    if result.is_ok() {
        watched.confirm(instance_for_hid(path).as_deref(), expected)?;
    }
    // Dopiero teraz, bo otwarta ścieżka nie przejdzie już na inne urządzenie.
    let link = link(path);
    trace::opened(link, result.as_ref().err().map(|error| error as _));
    drop(held);
    result.map(|device| HidDevice::new(device, link, watched, path))
}

/// Miejsce kolekcji w dzienniku. Opis pytamy systemu przy każdym otwarciu, bo
/// lista z hidapi może być sprzed ponownego podłączenia.
fn link(path: &str) -> trace::LinkId {
    let same = |info: &&DeviceInfo| info.path().to_bytes() == path.as_bytes();
    let find = |api: &HidApi| Ok(api.device_list().find(same).cloned());
    let listed = with_api(false, find).ok().flatten();
    let listed_model = |info: &DeviceInfo| (info.vendor_id(), info.product_id());
    let model = model(path).or_else(|| listed.as_ref().map(listed_model))?;
    let identity = trace::Identity {
        model,
        instance: instance_for_hid(path),
        serial: serial(path),
        spot: spot(path),
    };
    if let Some(known) = trace::find(path, &identity) {
        return Some(known);
    }
    let listed = listed.filter(|info| listed_model(info) == model);
    let usages = &identity.spot.usages;
    let of_maker = usages.iter().find(|(page, _)| *page >= 0xff00);
    let (usage_page, usage) = of_maker.or(usages.first()).copied().unwrap_or_default();
    let place = trace::Place {
        vid: model.0,
        pid: model.1,
        interface: listed.as_ref().map_or_else(
            || identity.spot.interface.map_or(-1, i32::from),
            DeviceInfo::interface_number,
        ),
        usage_page,
        usage,
        instance: identity.instance.clone().unwrap_or_default(),
    };
    let serial = listed.as_ref().and_then(DeviceInfo::serial_number);
    trace::add(path, identity, place, serial)
}

/// Po otwarciu uchwytu, ale przed pierwszym raportem, potwierdzamy
/// identyfikator z wcześniejszego skanu. Ścieżki mogą być przydzielane ponownie.
pub fn open_instance_path(path: &str, instance: &str) -> HidResult<HidDevice> {
    open_checked(path, Some(instance))
}

/// Wszystkie kolekcje jednego egzemplarza, na kablu albo przez Bluetooth.
pub fn instance_collections(
    vid: u16,
    pid: u16,
    instance: &str,
) -> Result<Vec<DeviceInfo>, crate::device::Error> {
    let belongs = |info: &DeviceInfo| {
        let path = info.path().to_str().ok();
        info.product_id() == pid && path.and_then(instance_for_hid).as_deref() == Some(instance)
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
