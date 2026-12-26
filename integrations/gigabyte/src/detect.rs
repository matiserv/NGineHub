//! GigaNgine identyfikuje kontrolery po danych OpenRGB. Wykrycie płyty
//! w Windows samo w sobie nie jest podstawą do wysyłania komend podświetlenia.

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance, usb_instance_for_hid},
    layout::Element,
    openrgb::Controller,
};
use ngine_ui::DeviceKind;

use crate::k9;

fn branded(value: &str) -> bool {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token.eq_ignore_ascii_case("Gigabyte") || token.eq_ignore_ascii_case("AORUS"))
}

pub fn matches(controller: &Controller) -> bool {
    if controller.name.trim().is_empty() {
        return false;
    }
    let vendor = controller.vendor.trim();
    branded(vendor)
        || ((vendor.is_empty() || vendor.eq_ignore_ascii_case("ITE")) && branded(&controller.name))
}

/// Rodzaje kontrolerów OpenRGB. Pozostałe numery to układy płyty głównej.
const RAM: u32 = 1;
const GPU: u32 = 2;
const COOLER: u32 = 3;
const KEYBOARD: u32 = 5;
const MOUSE: u32 = 6;
const CASE: u32 = 15;
const LAPTOP: u32 = 19;

pub fn position(controller: &Controller) -> Element {
    match controller.kind {
        RAM => Element::Ram,
        GPU => Element::Gpu,
        // Hub nie ma dla nich kategorii, więc są wśród akcesoriów świetlnych.
        COOLER | CASE => Element::Strip,
        KEYBOARD | LAPTOP => Element::Keyboard,
        MOUSE => Element::Mouse,
        _ => Element::Motherboard,
    }
}

/// Egzemplarz USB urządzeń poza płytą i kartą. Płyta, karta i pamięć są
/// jedyne w swoim rodzaju, a ich zapisane kolory wskazuje adres magistrali.
pub fn instance(controller: &Controller) -> Option<String> {
    if !matches!(controller.kind, COOLER | KEYBOARD | MOUSE | CASE | LAPTOP) {
        return None;
    }
    let path = controller.location.strip_prefix("HID:")?.trim();
    usb_instance_for_hid(path)
}

/// Urządzenia USB poza płytą główną.
struct Peripheral {
    /// Producent używa dwóch VID, a ich numery PID się powtarzają: 1044:7A42
    /// to chłodzenie ATC800, 0414:7A42 to pasek świetlny laptopa.
    usb: (u16, u16),
    kind: DeviceKind,
    name: &'static str,
    openrgb: bool,
}

pub const K9_NAME: &str = "AORUS K9 Optical";

/// https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusLaptopController
/// https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusMouseController
/// https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusCPUCoolerController
/// https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteAorusPCCaseController
/// https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Controllers/GigabyteCastor3Controller
const PERIPHERALS: [Peripheral; 9] = [
    keyboard((0x0414, 0x7a3f), "AORUS 17X", true),
    keyboard((0x0414, 0x7a42), "AORUS 17X Backlight", true),
    keyboard((0x0414, 0x7a43), "AORUS 15BKF", true),
    keyboard((0x0414, 0x7a44), "AORUS 15BKF Backlight", true),
    keyboard((k9::VID, k9::PID), K9_NAME, false),
    Peripheral {
        usb: (0x1044, 0x7a40),
        kind: DeviceKind::Mouse,
        name: "AORUS M2",
        openrgb: true,
    },
    accessory((0x1044, 0x7a42), "AORUS ATC800"),
    accessory((0x1044, 0x7a30), "AORUS C300 GLASS"),
    accessory((0x0414, 0x7a5e), "AORUS WATERFORCE X II 360"),
];

const fn accessory(usb: (u16, u16), name: &'static str) -> Peripheral {
    Peripheral {
        usb,
        kind: DeviceKind::Strip,
        name,
        openrgb: true,
    }
}

const fn keyboard(usb: (u16, u16), name: &'static str, openrgb: bool) -> Peripheral {
    Peripheral {
        usb,
        kind: DeviceKind::Keyboard,
        name,
        openrgb,
    }
}

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    PERIPHERALS.iter().map(|p| UsbModel::new(p.usb.0, p.usb.1))
}

pub fn peripherals() -> impl Iterator<Item = (DeviceKind, &'static str)> {
    PERIPHERALS.iter().map(|item| (item.kind, item.name))
}

pub fn k9(usb: &[UsbInstance]) -> impl Iterator<Item = &UsbInstance> {
    usb.iter()
        .filter(|usb| (usb.vid, usb.pid) == (k9::VID, k9::PID) && !usb.id.is_empty())
}

pub struct Part {
    pub kind: DeviceKind,
    pub name: String,
    pub detail: String,
    pub instance: Option<String>,
    /// Podświetlenie obsługuje prywatna sesja OpenRGB.
    pub openrgb: bool,
}

impl Part {
    fn internal(kind: DeviceKind, model: &str, detail: &str) -> Self {
        Self {
            kind,
            name: format!("GIGABYTE {model}"),
            detail: detail.into(),
            instance: None,
            openrgb: true,
        }
    }
}

/// Dane lokalne, bez procesu pomocniczego i bez dostępu do magistrali SMBus.
pub fn telemetry(scan: &HardwareSnapshot) -> Vec<Part> {
    let mut parts = Vec::new();
    if let Some((vendor, model)) = scan.base_board()
        && branded(vendor)
    {
        let transport = if ngine_core::openrgb::has_usb_rgb_board(scan.usb()) {
            "RGB Fusion 2 · USB HID"
        } else {
            ""
        };
        parts.push(Part::internal(DeviceKind::Motherboard, model, transport));
    }
    for adapter in scan.gpus() {
        if adapter.subsystem_vendor() == 0x1458 {
            parts.push(Part::internal(DeviceKind::Gpu, &adapter.name, ""));
        }
    }
    parts.extend(scan.usb().iter().filter_map(peripheral));
    parts
}

fn peripheral(usb: &UsbInstance) -> Option<Part> {
    let model = PERIPHERALS
        .iter()
        .find(|model| model.usb == (usb.vid, usb.pid))?;
    (!usb.id.is_empty()).then(|| Part {
        kind: model.kind,
        name: model.name.into(),
        detail: String::new(),
        instance: Some(usb.id.clone()),
        openrgb: model.openrgb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_brand_without_guessing_from_the_bus_or_the_product_category() {
        let accepts = |vendor: &str, name: &str| {
            matches(&Controller {
                vendor: vendor.into(),
                name: name.into(),
                ..Controller::default()
            })
        };
        assert!(accepts("Gigabyte Technology Co., Ltd.", "RGB Fusion 2.0"));
        assert!(accepts("Gigabyte", "B550 GAMING X V2"));
        assert!(!accepts("Gigabyte", " "));
        assert!(accepts("AORUS", "GPU"));
        assert!(accepts("", "X570 Aorus Elite"));
        assert!(accepts("ITE", "GIGABYTE Controller"));
        assert!(!accepts("", "IT8297"));
        assert!(!accepts("", "GigabyteClone"));
        assert!(!accepts("Gainward", "GIGABYTE compatible"));
        assert!(!accepts("Other", "RGB Fusion 2.0"));
    }

    #[test]
    fn controllers_are_placed_by_their_openrgb_kind() {
        let place = |kind| {
            position(&Controller {
                kind,
                ..Controller::default()
            })
        };
        assert_eq!(place(0), Element::Motherboard);
        assert_eq!(place(RAM), Element::Ram);
        assert_eq!(place(GPU), Element::Gpu);
        assert_eq!(place(COOLER), Element::Strip);
        assert_eq!(place(LAPTOP), Element::Keyboard);
        assert_eq!(place(MOUSE), Element::Mouse);
        assert_eq!(place(CASE), Element::Strip);
    }

    #[test]
    fn internal_parts_keep_their_bus_address_as_identity() {
        let board = Controller {
            location: r"HID: \\?\hid#vid_048d&pid_5702#one".into(),
            ..Controller::default()
        };
        assert_eq!(instance(&board), None);
        let unknown = Controller {
            kind: MOUSE,
            location: "I2C: 1".into(),
            ..Controller::default()
        };
        assert_eq!(instance(&unknown), None);
    }

    #[test]
    fn peripherals_need_the_vendor_and_the_exact_instance() {
        let usb = |vid, pid, id: &str| UsbInstance {
            vid,
            pid,
            id: id.into(),
        };
        let backlight = peripheral(&usb(0x0414, 0x7a42, "one")).unwrap();
        assert_eq!(backlight.name, "AORUS 17X Backlight");
        assert_eq!(backlight.instance.as_deref(), Some("one"));
        // Ten sam PID ma chłodzenie ATC800.
        let cooler = peripheral(&usb(0x1044, 0x7a42, "one")).unwrap();
        assert_eq!(cooler.name, "AORUS ATC800");
        // Skan i lista OpenRGB muszą wskazywać tę samą kategorię.
        let controller = Controller {
            kind: COOLER,
            ..Controller::default()
        };
        assert!(cooler.openrgb && cooler.kind.art() == position(&controller));
        assert!(peripheral(&usb(0x1044, 0x7a40, "")).is_none());
        let two = [usb(k9::VID, k9::PID, "a"), usb(k9::VID, k9::PID, "b")];
        assert!(!peripheral(&two[0]).unwrap().openrgb);
        assert_eq!(k9(&two).count(), 2);
    }
}
