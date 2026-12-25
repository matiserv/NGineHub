//! Urządzenia SteelSeries po USB.

pub mod headset;
pub mod keyboard;
pub mod lamp;
pub mod mouse;
pub mod station;

use std::ffi::CString;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice, HidResult};
use steelngine_core::packet::Packet;
use steelngine_core::{headsets, keyboards, lamps, mice, nova};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows::core::GUID;

const VENDOR: u16 = 0x1038;
const RETRY: Duration = Duration::from_secs(2);
/// Nie pozwalamy, aby stały strumień raportów zagłodził kolejkę poleceń.
const MAX_DRAIN: usize = 32;
/// Tyle odstępu między poleceniami znoszą także najstarsze urządzenia.
const GAP: Duration = Duration::from_millis(50);
const HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);

/// Jedna kolekcja HID urządzenia.
#[derive(Clone, Debug)]
pub struct Found {
    pub pid: u16,
    pub interface: i32,
    pub page: u16,
    usage: u16,
    path: CString,
    pub name: String,
}

struct Seen {
    names: Vec<String>,
    changed: Instant,
    read: Instant,
    found: Vec<Found>,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static API: Mutex<Option<HidApi>> = Mutex::new(None);

/// Podłączone kolekcje HID firmy SteelSeries, same nazwy. Tanie, więc służy
/// do wykrywania zmian.
fn names() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let mut length = 0;
        let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        if CM_Get_Device_Interface_List_SizeW(&mut length, &HID, None, flags) == CR_SUCCESS {
            names.resize(length as usize, 0);
            if CM_Get_Device_Interface_ListW(&HID, None, &mut names, flags) != CR_SUCCESS {
                names.clear();
            }
        }
    }
    let vendor = format!("vid_{VENDOR:04x}");
    let names = String::from_utf16_lossy(&names).to_lowercase();
    names
        .split('\0')
        .filter(|name| name.contains(&vendor))
        .map(Into::into)
        .collect()
}

/// Czyta opisy kolekcji. Trwa długo, bo Windows otwiera przy tym wszystkie.
fn enumerate() -> Vec<Found> {
    let mut slot = API.lock().unwrap();
    let ready = match &mut *slot {
        Some(api) => api.refresh_devices(),
        None => HidApi::new().map(|api| *slot = Some(api)),
    };
    let Some(api) = slot.as_ref().filter(|_| ready.is_ok()) else {
        return Vec::new();
    };
    api.device_list()
        // Biblioteka w Windows nie filtruje producenta, a numery innych firm
        // mogą pokryć się z naszymi.
        .filter(|d| d.vendor_id() == VENDOR)
        .map(|d| Found {
            pid: d.product_id(),
            interface: d.interface_number(),
            page: d.usage_page(),
            usage: d.usage(),
            path: d.path().to_owned(),
            name: d.product_string().unwrap_or_default().trim().to_owned(),
        })
        .collect()
}

/// Kolekcje podłączonych urządzeń. Szuka ich od nowa tylko po zmianie.
pub fn found() -> Vec<Found> {
    const SETTLE: Duration = Duration::from_secs(8);
    let names = names();
    let mut seen = SEEN.lock().unwrap();
    let now = Instant::now();
    let read = match &*seen {
        Some(last) if last.names == names => {
            // Świeżo podłączone urządzenie nie od razu mówi o sobie wszystko.
            (last.read - last.changed < SETTLE && now - last.read > RETRY).then_some(last.changed)
        }
        _ => Some(now),
    };
    if let Some(changed) = read {
        let found = if names.is_empty() {
            Vec::new()
        } else {
            enumerate()
        };
        *seen = Some(Seen {
            names,
            changed,
            read: now,
            found,
        });
    }
    seen.as_ref().map(|s| s.found.clone()).unwrap_or_default()
}

/// Która kolekcja najlepiej pasuje do opisu. Mniej znaczy lepiej.
fn fit(found: &Found, interface: i32, page: u16) -> Option<u8> {
    // Myszy i klawiatury systemowej Windows nie pozwala otworzyć.
    if found.page == 1 && matches!(found.usage, 2 | 6) {
        return None;
    }
    let here = found.interface == interface || (interface == 0 && found.interface < 0);
    let vendor = found.page >= 0xff00;
    match (here, found.page == page) {
        (true, true) => Some(0),
        (false, true) if page != 0 => Some(1),
        (true, _) if vendor => Some(2),
        // Ten sam numer interfejsu nie wystarcza do wysłania komendy
        // producenta na standardową kolekcję (np. klawisze multimedialne).
        _ => None,
    }
}

fn open_one(found: &Found) -> Option<HidDevice> {
    API.lock().unwrap().as_ref()?.open_path(&found.path).ok()
}

/// Kolekcja, przez którą urządzenie przyjmuje polecenia.
fn open(pid: u16, interface: i32, page: u16) -> Option<HidDevice> {
    let found = found();
    let best = found
        .iter()
        .filter(|f| f.pid == pid)
        .filter_map(|f| Some((fit(f, interface, page)?, f)))
        .min_by_key(|(fit, _)| *fit)?;
    open_one(best.1)
}

/// Dokładnie ta kolekcja albo żadna.
fn open_exact(pid: u16, interface: Option<i32>, page: u16) -> Option<HidDevice> {
    let same =
        |f: &&Found| f.pid == pid && f.page == page && interface.is_none_or(|n| n == f.interface);
    open_one(found().iter().find(same)?)
}

/// Pierwszy podłączony model z listy.
fn plugged(models: impl IntoIterator<Item = u16>) -> Option<u16> {
    let found = found();
    models
        .into_iter()
        .find(|pid| found.iter().any(|f| f.pid == *pid))
}

/// Podłączone urządzenia, których nie ma w żadnej z naszych tabel.
pub fn unknown() -> Vec<(u16, String)> {
    let known = |pid: u16| {
        mice::find(pid).is_some()
            || keyboards::find(pid).is_some()
            || lamps::find(pid).is_some()
            || headsets::find(pid).is_some()
            || nova::name(pid).is_some()
    };
    let mut list: Vec<(u16, String)> = Vec::new();
    for found in found() {
        if !known(found.pid) && list.iter().all(|(pid, _)| *pid != found.pid) {
            list.push((found.pid, found.name));
        }
    }
    list
}

/// Wysyła pakiety z odstępem, żeby starsze urządzenia nadążały.
struct Line<'a> {
    device: &'a HidDevice,
    gap: Duration,
    ready: Instant,
}

impl<'a> Line<'a> {
    fn new(device: &'a HidDevice, gap: Duration) -> Self {
        Self {
            device,
            gap,
            ready: Instant::now(),
        }
    }

    fn send(&mut self, packet: &Packet) -> HidResult<()> {
        thread::sleep(self.ready.saturating_duration_since(Instant::now()));
        if packet.feature {
            self.device.send_feature_report(&packet.raw())?;
        } else {
            self.device.write(&packet.raw())?;
        }
        if packet.reply {
            self.device.read_timeout(&mut [0; 64], 200)?;
        }
        self.ready = Instant::now() + self.gap;
        Ok(())
    }

    fn send_all(&mut self, packets: &[Packet]) -> HidResult<()> {
        packets.iter().try_for_each(|packet| self.send(packet))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(interface: i32, page: u16, usage: u16) -> Found {
        Found {
            pid: 1,
            interface,
            page,
            usage,
            path: CString::default(),
            name: String::new(),
        }
    }

    #[test]
    fn the_described_collection_wins() {
        assert_eq!(fit(&at(3, 0xffc0, 1), 3, 0xffc0), Some(0));
        assert_eq!(fit(&at(2, 0xffc0, 1), 0, 0xffc0), Some(1));
        assert_eq!(fit(&at(0, 0xff00, 1), 0, 0xffc0), Some(2));
        assert_eq!(fit(&at(-1, 0x0c, 1), 0, 0xffc0), None);
        assert_eq!(fit(&at(0, 0x0c, 1), 0, 0xffc0), None);
        assert_eq!(fit(&at(-1, 0xffc0, 1), 0, 0xffc0), Some(0));
        assert_eq!(fit(&at(1, 0x0c, 1), 0, 0xffc0), None);
        assert_eq!(fit(&at(0, 0xff00, 1), 0, 0), Some(2));
        assert_eq!(fit(&at(1, 0, 1), 0, 0), None);
    }

    #[test]
    fn system_mouse_and_keyboard_are_never_opened() {
        assert_eq!(fit(&at(0, 1, 2), 0, 0xffc0), None);
        assert_eq!(fit(&at(0, 1, 6), 0, 0xffc0), None);
    }

    #[test]
    fn no_model_belongs_to_two_threads() {
        let all = mice::profiles().iter().flat_map(|p| &p.models).map(|m| m.0);
        for pid in all {
            assert!(keyboards::find(pid).is_none() && headsets::find(pid).is_none());
        }
        for model in &headsets::MODELS {
            assert!(nova::name(model.pid).is_none() && keyboards::find(model.pid).is_none());
        }
    }
}
