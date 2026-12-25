//! Płyta główna, karta graficzna i akcesoria ASUS podświetlane przez OpenRGB.
//! Myszy, klawiatury i słuchawki mają własny katalog i własne ustawienia.

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance, usb_instance_for_hid},
    layout::Element,
    openrgb::Controller,
};
use ngine_ui::DeviceKind;

pub const VID: u16 = 0x0b05;
/// Producent karty graficznej zapisany w jej identyfikatorze PCI.
const GPU_MAKER: u16 = 0x1043;

/// Rodzaje kontrolerów OpenRGB. Pozostałe numery to układy płyty głównej.
mod kind {
    pub const RAM: u32 = 1;
    pub const GPU: u32 = 2;
    pub const COOLER: u32 = 3;
    pub const STRIP: u32 = 4;
    pub const KEYBOARD: u32 = 5;
    pub const MOUSE: u32 = 6;
    pub const MOUSEPAD: u32 = 7;
    pub const HEADSET: u32 = 8;
    pub const HEADSET_STAND: u32 = 9;
    pub const LIGHT: u32 = 11;
    pub const MONITOR: u32 = 20;
}

pub fn matches(controller: &Controller) -> bool {
    let branded = |value: &str| {
        value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| ["asus", "asustek"].contains(&word.to_ascii_lowercase().as_str()))
    };
    let (vendor, name) = (controller.vendor.trim(), controller.name.trim());
    !name.is_empty() && (branded(vendor) || (vendor.is_empty() && branded(name)))
}

pub fn position(controller: &Controller) -> Element {
    match controller.kind {
        kind::RAM => Element::Ram,
        kind::GPU => Element::Gpu,
        kind::COOLER => Element::Fan,
        kind::STRIP | kind::HEADSET_STAND | kind::LIGHT => Element::Strip,
        kind::KEYBOARD => Element::Keyboard,
        kind::MOUSE => Element::Mouse,
        kind::MOUSEPAD => Element::Mousepad,
        kind::HEADSET => Element::Headset,
        kind::MONITOR => Element::Monitor,
        _ => Element::Motherboard,
    }
}

/// Płyta i karta są jedyne w swoim rodzaju. Pozostałe urządzenia wskazuje
/// dokładny egzemplarz USB.
pub fn instance(controller: &Controller) -> Option<String> {
    match position(controller) {
        Element::Motherboard | Element::Gpu | Element::Ram => None,
        _ => usb_instance_for_hid(controller.location.strip_prefix("HID:")?.trim()),
    }
}

/// Akcesoria, które mają na mapie własne miejsce.
const ACCESSORIES: [(u16, DeviceKind, &str); 5] = [
    (0x1890, DeviceKind::Mousepad, "ROG Balteus Qi"),
    (0x1891, DeviceKind::Mousepad, "ROG Balteus"),
    (0x18c5, DeviceKind::Strip, "ROG Throne Qi"),
    (0x18d9, DeviceKind::Strip, "ROG Throne"),
    (0x1994, DeviceKind::Strip, "ROG Throne Qi GUNDAM"),
];

/// Kontrolery Aura na złączu USB płyty głównej.
const USB_BOARDS: [u16; 9] = [
    0x1867, 0x1872, 0x18a3, 0x18a5, 0x18f3, 0x1939, 0x19af, 0x1aa6, 0x1bed,
];

pub struct Part {
    pub kind: DeviceKind,
    pub name: String,
    pub instance: Option<String>,
    pub shared_rgb: bool,
}

/// Dane lokalne z Windows. Nie otwiera żadnego kontrolera.
pub fn connected(scan: &HardwareSnapshot) -> Vec<Part> {
    let mut parts = Vec::new();
    if let Some((vendor, model)) = scan.base_board()
        && vendor.to_ascii_lowercase().starts_with("asus")
    {
        // Starsze płyty mają podświetlenie na magistrali systemowej,
        // której celowo nie używamy.
        let aura = scan
            .usb()
            .iter()
            .any(|usb| usb.vid == VID && USB_BOARDS.contains(&usb.pid));
        parts.push(Part {
            kind: DeviceKind::Motherboard,
            name: format!("ASUS {model}"),
            instance: None,
            shared_rgb: aura,
        });
    }
    for adapter in scan.gpus() {
        if adapter.subsystem_vendor() == GPU_MAKER {
            parts.push(Part {
                kind: DeviceKind::Gpu,
                name: format!("ASUS {}", adapter.name),
                instance: None,
                shared_rgb: true,
            });
        }
    }
    parts.extend(scan.usb().iter().filter_map(accessory));
    parts
}

fn accessory(usb: &UsbInstance) -> Option<Part> {
    let (_, kind, name) = ACCESSORIES
        .iter()
        .find(|(pid, ..)| usb.vid == VID && usb.pid == *pid)?;
    (!usb.id.is_empty()).then(|| Part {
        kind: *kind,
        name: format!("ASUS {name}"),
        instance: Some(usb.id.clone()),
        shared_rgb: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller(vendor: &str, name: &str, kind: u32) -> Controller {
        Controller {
            vendor: vendor.into(),
            name: name.into(),
            kind,
            ..Controller::default()
        }
    }

    #[test]
    fn only_the_brand_itself_is_accepted() {
        assert!(matches(&controller("ASUS", "ROG STRIX B550-F", 0)));
        assert!(matches(&controller("ASUSTeK COMPUTER INC.", "PRIME", 0)));
        assert!(matches(&controller("", "ASUS Aura Addressable", 0)));
        assert!(!matches(&controller("ASUS", " ", 0)));
        assert!(!matches(&controller("Other", "ASUS compatible", 0)));
        assert!(!matches(&controller("", "Asusual", 0)));
    }

    #[test]
    fn a_mouse_without_a_usb_path_has_no_identity() {
        let mut mouse = controller("ASUS", "ROG Keris", kind::MOUSE);
        assert_eq!(position(&mouse), Element::Mouse);
        mouse.location = "I2C: 1".into();
        assert_eq!(instance(&mouse), None);
        let board = controller("ASUS", "Aura", 0);
        assert_eq!(position(&board), Element::Motherboard);
    }

    #[test]
    fn accessories_need_the_vendor_and_an_exact_instance() {
        let usb = |vid, pid, id: &str| UsbInstance {
            vid,
            pid,
            id: id.into(),
        };
        let pad = accessory(&usb(VID, 0x1891, "one")).unwrap();
        assert_eq!(pad.instance.as_deref(), Some("one"));
        assert!(accessory(&usb(VID, 0x1891, "")).is_none());
        assert!(accessory(&usb(0x1234, 0x1891, "one")).is_none());
        // Obudowa dysku ROG Arion przechowuje dane, więc jej nie ruszamy.
        assert!(accessory(&usb(VID, 0x1932, "one")).is_none());
    }
}
