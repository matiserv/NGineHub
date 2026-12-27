//! Rozmiarów łańcuchów ARGB nie da się odczytać z przewodu danych.
//! https://openrgb.org/resize.html
//! W prywatnym serwerze odtwarzamy wyłącznie liczby LED przypisane przez
//! użytkownika do tego samego modelu, portu USB i złącza.
#[cfg(windows)]
use super::{Client, Endpoint, MAX_LEDS, discover_at};
#[cfg(any(windows, test))]
use super::{Controller, Data, MAX_CONTROLLERS, MAX_PACKET, invalid, parse_controller};
use serde::Deserialize;
#[cfg(any(windows, test))]
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

// Identyfikatory USB detektora Gigabyte RGB Fusion 2 USB w OpenRGB 1.1.
const IDS: [(u16, u16); 5] = [
    (0x048d, 0x8297),
    (0x048d, 0x8950),
    (0x048d, 0x5702),
    (0x048d, 0x5711),
    (0x0414, 0xa100),
];

/// Kontroler ze złączami ARGB, których długość zna tylko użytkownik.
struct Model {
    kind: u32,
    vendor: &'static str,
    usb: &'static [(u16, u16)],
    headers: &'static [&'static str],
}

const MOTHERBOARD: u32 = 0;
const LED_STRIP: u32 = 4;
/// Płyty MSI mają numer produktu równy numerowi modelu, jest ich ponad sto.
const ANY_PRODUCT: u16 = 0;

const MODELS: [Model; 6] = [
    Model {
        kind: MOTHERBOARD,
        vendor: "Gigabyte",
        usb: &IDS,
        headers: &FUSION_HEADERS,
    },
    Model {
        kind: MOTHERBOARD,
        vendor: "MSI",
        usb: &[(0x1462, ANY_PRODUCT), (0x0db0, 0x0076)],
        headers: &[
            "JRAINBOW1",
            "JRAINBOW2",
            "JRAINBOW3",
            "JCORSAIR",
            "JAF",
            "JARGB 1",
            "JARGB 2",
            "JARGB 3",
        ],
    },
    Model {
        kind: LED_STRIP,
        vendor: "Cooler Master",
        usb: &[(0x2516, 0x1011)],
        headers: &[
            "Addressable RGB Header 1",
            "Addressable RGB Header 2",
            "Addressable RGB Header 3",
            "Addressable RGB Header 4",
        ],
    },
    Model {
        kind: LED_STRIP,
        vendor: "Cooler Master",
        usb: &[(0x2516, 0x1000)],
        headers: &["Addressable RGB Header"],
    },
    Model {
        kind: MOTHERBOARD,
        vendor: "ASUS",
        usb: &[
            (0x0b05, 0x1867),
            (0x0b05, 0x1872),
            (0x0b05, 0x18a3),
            (0x0b05, 0x18a5),
            (0x0b05, 0x18f3),
            (0x0b05, 0x1939),
            (0x0b05, 0x19af),
            (0x0b05, 0x1aa6),
            (0x0b05, 0x1bed),
        ],
        headers: &[
            "Addressable RGB Header 1",
            "Addressable RGB Header 2",
            "Addressable RGB Header 3",
            "Addressable RGB Header 4",
            "Addressable RGB Header 5",
            "Addressable RGB Header 6",
            "Addressable RGB Header 7",
            "Addressable RGB Header 8",
        ],
    },
    Model {
        kind: LED_STRIP,
        vendor: "CoolerMaster",
        usb: &[(0x2516, 0x0173), (0x2516, 0x01c9), (0x2516, 0x01cb)],
        headers: &["Port 1 (Gen1)", "Port 2 (Gen1)", "Port 3 (Gen1)"],
    },
];

impl Model {
    fn has_usb(&self, (vid, pid): (u16, u16)) -> bool {
        self.usb
            .iter()
            .any(|id| *id == (vid, pid) || *id == (vid, ANY_PRODUCT))
    }

    // W 1.0rc2 złącza na B550 GAMING X V2 nazywały się np. "D_LED2 Top".
    // W 1.1 mają inne indeksy, a nazwy ograniczono do "D_LED2". Złącza ARGB
    // drugiej generacji i wyjścia wspólne mają w 1.1 własne nazwy.
    fn connector(&self, zone: &Zone) -> Option<&'static str> {
        let named = |header: &&&str| {
            zone.name
                .strip_prefix(**header)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        self.headers.iter().find(named).copied()
    }

    #[cfg(any(windows, test))]
    fn header(&self, zone: &Zone) -> Option<&'static str> {
        self.connector(zone).filter(|_| {
            zone.kind == 1
                && zone.min < zone.max
                && (zone.min == 0
                    || self.vendor == "CoolerMaster" && zone.min == 6 && zone.max == 60)
        })
    }
}

const FUSION_HEADERS: [&str; 11] = [
    "D_LED",
    "D_LED1",
    "D_LED2",
    "D_LED3",
    "D_LED4",
    "D_LED1/D_LED2",
    "ARGB_V2_1",
    "ARGB_V2_2",
    "ARGB_V2_3",
    "ARGB_V2_4",
    "ARGB_V2_1/ARGB_V2_3",
];

/// Odczyt listy obecnych urządzeń PnP. Nie otwiera uchwytu HID ani SMBus.
pub fn usb_rgb_board_present() -> bool {
    has_usb_rgb_board(&crate::adapters::usb_instances())
}

pub fn has_usb_rgb_board(usb: &[crate::adapters::UsbInstance]) -> bool {
    usb.iter().any(|u| IDS.contains(&(u.vid, u.pid)))
}

pub(super) fn usb_id(path: &str) -> Option<(u16, u16)> {
    #[cfg(target_os = "linux")]
    if let Some((kind, node)) = path.split_once(':')
        && (kind.eq_ignore_ascii_case("HID") || kind.eq_ignore_ascii_case("HIDRAW"))
        && node.trim().starts_with("/dev/hidraw")
    {
        return crate::adapters::usb_model_for_hid(node.trim());
    }
    path.split(['\\', '#'])
        .find_map(crate::adapters::usb_model_id)
}

/// Używamy tej samej listy modeli co przy imporcie rozmiarów. Brak przypisania
/// USB nie pozwala udostępnić zmiany liczby diod.
pub(super) fn connector(device: &super::Controller, zone: &Zone) -> Option<&'static str> {
    let usb = usb_id(&device.location)?;
    if let (0x2516, pid @ (0x0173 | 0x01c9 | 0x01cb)) = usb {
        // A1 and A1 V2 have three ports. The Mini exposes only port 1.
        if device.kind != LED_STRIP
            || !device
                .vendor
                .replace(' ', "")
                .eq_ignore_ascii_case("CoolerMaster")
        {
            return None;
        }
        let count = if pid == 0x01cb { 1 } else { 3 };
        const GEN1: [&str; 3] = ["Port 1 (Gen1)", "Port 2 (Gen1)", "Port 3 (Gen1)"];
        const GEN2: [[&str; 5]; 3] = [
            [
                "Port 1, Gen2 Subport 1",
                "Port 1, Gen2 Subport 2",
                "Port 1, Gen2 Subport 3",
                "Port 1, Gen2 Subport 4",
                "Port 1, Gen2 Subport 5",
            ],
            [
                "Port 2, Gen2 Subport 1",
                "Port 2, Gen2 Subport 2",
                "Port 2, Gen2 Subport 3",
                "Port 2, Gen2 Subport 4",
                "Port 2, Gen2 Subport 5",
            ],
            [
                "Port 3, Gen2 Subport 1",
                "Port 3, Gen2 Subport 2",
                "Port 3, Gen2 Subport 3",
                "Port 3, Gen2 Subport 4",
                "Port 3, Gen2 Subport 5",
            ],
        ];
        return match (zone.min, zone.max) {
            (6, 60) => GEN1[..count]
                .iter()
                .copied()
                .find(|name| *name == zone.name),
            (n, m) if n == m && (1..=60).contains(&n) => GEN2[..count]
                .iter()
                .flatten()
                .copied()
                .find(|name| *name == zone.name),
            _ => None,
        };
    }
    if device.vendor.eq_ignore_ascii_case("ASUS") && zone.max > 500 {
        return None;
    }
    MODELS
        .iter()
        .find(|model| {
            model.kind == device.kind
                && model.vendor.eq_ignore_ascii_case(&device.vendor)
                && model.has_usb(usb)
        })?
        .connector(zone)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Zone {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: u32,
    #[serde(rename = "leds_min")]
    pub min: u32,
    #[serde(rename = "leds_max")]
    pub max: u32,
    #[serde(rename = "leds_count")]
    pub count: u32,
    #[serde(skip)]
    pub segmented: bool,
}

impl Zone {
    /// Serwer robi to samo dla klientów SDK starszych niż wersja 5.
    pub fn shrink_to_one_led(&mut self) {
        self.segmented = false;
        let size = self.count.min(1);
        (self.min, self.max, self.count) = (size, size, size);
    }
}

#[cfg(any(windows, test))]
#[derive(Deserialize)]
struct Board {
    name: String,
    vendor: String,
    location: String,
    #[serde(rename = "type")]
    kind: u32,
    zones: Vec<Zone>,
}

#[cfg(any(windows, test))]
impl Board {
    fn model(&self) -> Option<&'static Model> {
        let id = usb_id(&self.location)?;
        MODELS.iter().find(|model| {
            model.kind == self.kind
                && model.vendor.eq_ignore_ascii_case(&self.vendor)
                && model.has_usb(id)
        })
    }

    fn matches(&self, device: &Controller) -> bool {
        self.kind == device.kind
            && self.vendor.eq_ignore_ascii_case(&device.vendor)
            && !self.name.is_empty()
            && self.name.eq_ignore_ascii_case(&device.name)
            && self.location.eq_ignore_ascii_case(&device.location)
            && self.model().is_some()
    }

    fn size_for(&self, target: &Zone) -> Option<u32> {
        if target.count > 0 {
            return None;
        }
        let model = self.model()?;
        let port = model.header(target)?;
        let mut candidates = self
            .zones
            .iter()
            .filter(|zone| model.header(zone) == Some(port));
        let zone = candidates.next()?;
        let max = target.max.min(zone.max).min(1024);
        (candidates.next().is_none() && (1..=max).contains(&zone.count)).then_some(zone.count)
    }
}

#[cfg(any(windows, test))]
fn read_limited(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(path)?
        .take(MAX_PACKET as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PACKET {
        return Err(invalid());
    }
    Ok(bytes)
}

#[cfg(any(windows, test))]
fn legacy(bytes: &[u8]) -> io::Result<Vec<Board>> {
    let mut data = Data(bytes);
    if data.take(16)? != b"OPENRGB_PROFILE\0" {
        return Err(invalid());
    }
    let version = data.u32()?;
    if !(1..=5).contains(&version) {
        return Err(invalid());
    }
    let mut boards = Vec::new();
    for _ in 0..MAX_CONTROLLERS {
        if data.0.is_empty() {
            break;
        }
        let record = data.0;
        let length = data.u32()? as usize;
        data.take(length.checked_sub(4).ok_or_else(invalid)?)?;
        let Ok(details) = parse_controller(&record[..length], version) else {
            continue;
        };
        let device = details.device;
        boards.push(Board {
            name: device.name,
            vendor: device.vendor,
            location: device.location,
            kind: device.kind,
            zones: details.zones,
        });
    }
    Ok(boards)
}

#[cfg(any(windows, test))]
fn saved(root: &Path) -> io::Result<Vec<Board>> {
    match read_limited(&root.join("Configuration.json")) {
        Ok(bytes) => {
            #[derive(Deserialize)]
            struct Configuration {
                controllers: Vec<serde_json::Value>,
            }
            let config: Configuration = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            Ok(config
                .controllers
                .into_iter()
                .take(MAX_CONTROLLERS as usize)
                .filter_map(|controller| serde_json::from_value(controller).ok())
                .collect())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            legacy(&read_limited(&root.join("sizes.ors"))?)
        }
        Err(error) => Err(error),
    }
}

/// Tylko dla procesu zarządzanego przez NGineHub. ResizeZone zapisuje zmiany
/// w katalogu konfiguracji serwera, więc nigdy nie wywołujemy go na porcie 6742.
#[cfg(windows)]
pub(super) fn restore_private_sizes(endpoint: Endpoint) -> io::Result<()> {
    let Some(app_data) = std::env::var_os("APPDATA") else {
        return Ok(());
    };
    let Ok(boards) = saved(&Path::new(&app_data).join("OpenRGB")) else {
        return Ok(());
    };
    if boards.is_empty() {
        return Ok(());
    }
    let devices = discover_at(endpoint)?;
    for (index, device) in devices.iter().enumerate() {
        let mut candidates = boards.iter().filter(|board| board.matches(device));
        let Some(board) = candidates.next() else {
            continue;
        };
        if candidates.next().is_some() || devices.iter().filter(|d| board.matches(d)).count() != 1 {
            continue;
        }
        let id = index as u32;
        let mut client = Client::connect(endpoint)?;
        let mut current = client.details(id)?;
        if &current.device != device {
            return Err(invalid());
        }
        for zone_index in 0..current.zones.len() {
            let Some(size) = current
                .zones
                .get(zone_index)
                .and_then(|zone| board.size_for(zone))
            else {
                continue;
            };
            let expected_leds = current.device.leds + size as usize;
            if expected_leds > MAX_LEDS {
                return Err(invalid());
            }
            current = client.resize_zone(id, zone_index, size)?;
            if !board.matches(&current.device)
                || current.device.leds != expected_leds
                || current.zones.get(zone_index).map(|zone| zone.count) != Some(size)
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connector(name: &str, count: u32) -> Zone {
        Zone {
            name: name.into(),
            kind: 1,
            min: 0,
            max: 1024,
            count,
            segmented: false,
        }
    }

    fn field(record: &mut Vec<u8>, value: &str) {
        record.extend(((value.len() + 1) as u16).to_le_bytes());
        record.extend(value.bytes());
        record.push(0);
    }

    // Mała, syntetyczna wersja układu v5. Stare D_LED2 jest trzecie,
    // a po aktualizacji OpenRGB trafia na drugą pozycję.
    fn legacy_fixture() -> Vec<u8> {
        let mut bytes = b"OPENRGB_PROFILE\0".to_vec();
        bytes.extend(5u32.to_le_bytes());
        let start = bytes.len();
        bytes.extend([0; 8]); // długość i typ kontrolera
        for value in [
            "B550 GAMING X V2",
            "Gigabyte",
            "",
            "",
            "",
            "HID: HID#VID_048D&PID_5702&Col02#test",
        ] {
            field(&mut bytes, value);
        }
        bytes.extend([0; 6]); // brak trybów w atrapie
        bytes.extend(3u16.to_le_bytes());
        for (port, size) in [
            ("12V RGB Strips", 0),
            ("D_LED1 Bottom", 0),
            ("D_LED2 Top", 14u32),
        ] {
            field(&mut bytes, port);
            for number in [1, 0, 1024, size] {
                bytes.extend(number.to_le_bytes());
            }
            bytes.extend([0; 8]); // macierz, segmenty i flagi
        }
        bytes.extend(14u16.to_le_bytes());
        for _ in 0..14 {
            field(&mut bytes, "LED");
            bytes.extend([0; 4]);
        }
        bytes.extend(14u16.to_le_bytes());
        bytes.extend([0; 14 * 4 + 6]); // kolory, alternatywne nazwy i flagi
        let len = (bytes.len() - start) as u32;
        bytes[start..start + 4].copy_from_slice(&len.to_le_bytes());
        bytes
    }

    #[test]
    fn transfers_only_sizes_of_the_same_board_and_connector() {
        let data = legacy_fixture();
        let boards = legacy(&data).unwrap();
        let board = &boards[0];
        let mut target = Controller {
            vendor: "Gigabyte".into(),
            name: "B550 GAMING X V2".into(),
            location: "HID: HID#vid_048d&pid_5702&col02#test".into(),
            ..Controller::default()
        };
        assert!(board.matches(&target));
        target.location.push('2');
        assert!(!board.matches(&target));
        assert_eq!(board.size_for(&connector("D_LED2", 0)), Some(14));
        assert_eq!(board.size_for(&connector("D_LED2", 6)), None);
        assert_eq!(board.size_for(&connector("D_LED1", 0)), None);
        assert_eq!(board.size_for(&connector("LED_C1", 0)), None);
        let header = |name| MODELS[0].header(&connector(name, 0));
        assert_eq!(header("D_LED2 + Aux"), Some("D_LED2"));
        assert_eq!(header("ARGB_V2_3"), Some("ARGB_V2_3"));
        assert_eq!(header("D_LED1/D_LED2"), Some("D_LED1/D_LED2"));
        for n in 0..data.len() {
            assert!(legacy(&data[..n]).map_or(true, |v| v.is_empty()));
        }
    }

    #[test]
    fn reads_only_zone_geometry_from_new_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let config = serde_json::json!({"controllers":[{
            "name": "B550 GAMING X V2", "vendor":"Gigabyte", "type":0,
            "location":"HID: HID#VID_048D&PID_5702#test",
            "zones":[{"name":"D_LED2", "type":1, "leds_count":14, "leds_min":0, "leds_max":1024}],
            "configuration":{"unrelated":true}
        }]});
        std::fs::write(dir.path().join("Configuration.json"), config.to_string()).unwrap();
        let mut board = saved(dir.path()).unwrap().pop().unwrap();
        let target = connector("D_LED2", 0);
        assert_eq!(board.size_for(&target), Some(14));
        board.zones[0].count = 1025;
        assert_eq!(board.size_for(&target), None);
        board.zones[0].count = 14;
        board.zones.push(connector("D_LED2", 14));
        assert_eq!(board.size_for(&target), None);
    }

    #[test]
    fn matches_only_complete_usb_identifiers() {
        let model = |vendor: &str, kind, location: &str| {
            let board = Board {
                name: "x".into(),
                vendor: vendor.into(),
                location: location.into(),
                kind,
                zones: Vec::new(),
            };
            board.model().map(|model| model.headers.len())
        };
        let fusion = |location| model("Gigabyte", MOTHERBOARD, location);
        assert!(fusion(r"USB\VID_048D&PID_5702\device").is_some());
        assert!(fusion("HID#vid_048d&pid_8297&col02").is_some());
        assert!(fusion("HID#vid_048d&pid_57021").is_none());
        assert!(fusion("HID#vid_048d&pid_1234").is_none());
        let msi = |location| model("MSI", MOTHERBOARD, location);
        assert!(msi("HID: HID#vid_1462&pid_7d75#a").is_some());
        assert!(msi("HID: HID#vid_0db0&pid_0076#a").is_some());
        assert!(msi("HID: HID#vid_0db0&pid_0b30#a").is_none());
        assert!(msi("HID: HID#vid_2516&pid_1011#a").is_none());
        // Dwa kontrolery Cooler Master nazywają złącza inaczej.
        let cooler = |location| model("Cooler Master", LED_STRIP, location);
        assert_eq!(cooler("HID: HID#vid_2516&pid_1011&mi_00#a"), Some(4));
        assert_eq!(cooler("HID: HID#vid_2516&pid_1000&mi_00#a"), Some(1));
        assert_eq!(cooler("HID: HID#vid_2516&pid_0173&mi_01#a"), None);
    }

    #[test]
    fn numbered_headers_are_never_confused() {
        let msi = &MODELS[1];
        assert_eq!(msi.header(&connector("JARGB 2", 0)), Some("JARGB 2"));
        assert_eq!(msi.header(&connector("JARGB 20", 0)), None);
        assert_eq!(msi.header(&connector("JARGB", 0)), None);
        assert_eq!(msi.header(&connector("JRGB1", 0)), None);
        let argb = &MODELS[2];
        let third = "Addressable RGB Header 3";
        assert_eq!(argb.header(&connector(third, 0)), Some(third));
        let mut fixed = connector("JRAINBOW1", 1);
        fixed.min = 1;
        assert_eq!(msi.header(&fixed), None);
    }
}
