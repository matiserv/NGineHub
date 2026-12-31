//! Sprzęt Cooler Master rozpoznajemy po numerze USB. Nazwa producenta się nie
//! nadaje, bo klawiatury i część myszy podają OpenRGB własny napis.

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance, usb_instance_for_hid, usb_model_id},
    layout::Element,
    openrgb::Controller,
};
use ngine_ui::{DetectedDevice, DeviceKind, catalogue::Listed};

const VID: u16 = 0x2516;

struct Model {
    pid: u16,
    kind: DeviceKind,
    name: &'static str,
    /// OpenRGB 1.1 tworzy dla niego kontroler.
    lit: bool,
}

const fn lit(pid: u16, kind: DeviceKind, name: &'static str) -> Model {
    Model {
        pid,
        kind,
        name,
        lit: true,
    }
}

const fn known(pid: u16, kind: DeviceKind, name: &'static str) -> Model {
    Model {
        pid,
        kind,
        name,
        lit: false,
    }
}

use DeviceKind::{Gpu, Keyboard, Mouse, Mousepad, Strip};

/// Numery z OpenRGB 1.1, Controllers/CoolerMasterController. Monitory i biurko
/// nie mają w hubie kategorii, więc są wśród akcesoriów świetlnych.
const MODELS: [Model; 50] = [
    lit(0x003b, Keyboard, "MasterKeys Pro L"),
    lit(0x0047, Keyboard, "MasterKeys Pro L White"),
    lit(0x003c, Keyboard, "MasterKeys Pro S"),
    lit(0x009f, Keyboard, "CK530"),
    lit(0x0147, Keyboard, "CK530 V2"),
    lit(0x007f, Keyboard, "CK550 / CK552"),
    lit(0x0145, Keyboard, "CK550 V2"),
    lit(0x008f, Keyboard, "MK730"),
    lit(0x0067, Keyboard, "MK750"),
    lit(0x0149, Keyboard, "SK622 Black"),
    lit(0x014b, Keyboard, "SK622 White"),
    lit(0x0089, Keyboard, "SK630"),
    lit(0x008d, Keyboard, "SK650"),
    lit(0x015d, Keyboard, "SK652"),
    lit(0x01ab, Keyboard, "SK653"),
    // Mają w OpenRGB detektor, ale nie powstaje z niego kontroler.
    known(0x0069, Keyboard, "MK850"),
    known(0x0157, Keyboard, "SK620 Black"),
    known(0x0159, Keyboard, "SK620 White"),
    known(0x014f, Keyboard, "CK351"),
    known(0x01e8, Keyboard, "CK570 V2"),
    known(0x016b, Keyboard, "CK720"),
    known(0x016d, Keyboard, "CK721"),
    known(0x01ee, Keyboard, "CK721 Line"),
    known(0x016f, Keyboard, "MK721"),
    known(0x01d5, Keyboard, "MK770"),
    known(0x008b, Keyboard, "SK631 Black"),
    known(0x0125, Keyboard, "SK631 White"),
    known(0x0091, Keyboard, "SK651 Black"),
    known(0x0127, Keyboard, "SK651 White"),
    lit(0x0065, Mouse, "MM530"),
    known(0x0097, Mouse, "MM531"),
    known(0x012f, Mouse, "MM710"),
    lit(0x0101, Mouse, "MM711"),
    lit(crate::mouse::MM712, Mouse, "MM712"),
    known(crate::mouse::MM731, Mouse, "MM731"),
    known(crate::mouse::RECEIVER, Mouse, "MM712 / MM731"),
    lit(0x0141, Mouse, "MM720"),
    lit(0x0165, Mouse, "MM730"),
    lit(0x0105, Mousepad, "MP750 Medium"),
    lit(0x0107, Mousepad, "MP750 Large"),
    lit(0x0109, Mousepad, "MP750 XL"),
    lit(0x1011, Strip, "ARGB LED Controller"),
    lit(0x1000, Strip, "Small ARGB LED Controller"),
    lit(0x004f, Strip, "RGB LED Controller"),
    lit(0x0173, Strip, "ARGB Gen 2 A1"),
    lit(0x01c9, Strip, "ARGB Gen 2 A1 V2"),
    lit(0x01cb, Strip, "ARGB Gen 2 A1 Mini"),
    lit(0x01bb, Strip, "GM27-FQS ARGB"),
    lit(0x01bf, Strip, "GM34-CWQ ARGB"),
    lit(0x01a9, Strip, "GD160 ARGB"),
];

/// Kontrolery Cooler Master na referencyjnych kartach AMD.
const CARDS: [Model; 2] = [
    lit(0x014d, Gpu, "Radeon RX 6000"),
    lit(0x015b, Gpu, "Radeon RX 6900"),
];

fn model(vid: u16, pid: u16) -> Option<&'static Model> {
    let mut all = MODELS.iter().chain(&CARDS);
    all.find(|model| vid == VID && model.pid == pid)
}

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    MODELS
        .iter()
        .chain(&CARDS)
        .filter(|m| m.lit || crate::mouse::has_settings(m.pid))
        .map(|m| UsbModel::new(VID, m.pid))
}

pub fn catalogue() -> impl Iterator<Item = Listed> {
    MODELS.iter().chain(&CARDS).map(|model| {
        Listed::unchecked(
            model.kind,
            model.name(),
            model.lit
                || crate::keyboard::native(model.pid)
                || crate::mouse::has_settings(model.pid),
        )
        .usb(VID, model.pid)
    })
}

impl Model {
    fn name(&self) -> String {
        match self.kind {
            Gpu => format!("AMD {}", self.name),
            _ => format!("Cooler Master {}", self.name),
        }
    }
}

/// Klawiatury podają samą ścieżkę, pozostałe sterowniki dopisują „HID:”.
fn path(controller: &Controller) -> &str {
    let location = controller.location.trim();
    location.strip_prefix("HID:").unwrap_or(location).trim()
}

fn lit_model(controller: &Controller) -> Option<&'static Model> {
    let (vid, pid) = path(controller).split('#').find_map(usb_model_id)?;
    model(vid, pid).filter(|model| model.lit && !crate::keyboard::native(model.pid))
}

pub fn matches(controller: &Controller) -> bool {
    !controller.name.trim().is_empty() && lit_model(controller).is_some()
}

pub fn position(controller: &Controller) -> Element {
    lit_model(controller).map_or(Element::Strip, |model| model.kind.art())
}

pub fn instance(controller: &Controller) -> Option<String> {
    match position(controller) {
        Element::Gpu => None,
        _ => usb_instance_for_hid(path(controller)),
    }
}

/// Dane z Windows. Nie otwiera żadnego urządzenia.
pub fn connected(scan: &HardwareSnapshot) -> Vec<DetectedDevice> {
    visible(scan.usb()).filter_map(device).collect()
}

/// Odbiornik nie dostaje osobnej karty, gdy jego mysz jest na kablu.
fn visible(usb: &[UsbInstance]) -> impl Iterator<Item = &UsbInstance> {
    use crate::mouse::{MM712, MM731, RECEIVER};
    let is_wired = usb
        .iter()
        .any(|unit| unit.vid == VID && matches!(unit.pid, MM712 | MM731));
    usb.iter()
        .filter(move |unit| !(is_wired && (unit.vid, unit.pid) == (VID, RECEIVER)))
}

/// Nazwa z listy modeli.
pub fn name(usb: &UsbInstance) -> Option<String> {
    model(usb.vid, usb.pid).map(Model::name)
}

fn device(usb: &UsbInstance) -> Option<DetectedDevice> {
    let model = model(usb.vid, usb.pid)?;
    let native = crate::keyboard::native(model.pid);
    if native {
        ngine_ui::hardware::register_direct(&usb.id, crate::keyboard::open);
    }
    let built_in = model.kind == Gpu;
    (built_in || !usb.id.is_empty()).then(|| DetectedDevice {
        kind: model.kind,
        name: model.name(),
        // Hub wskazuje karty nazwą i miejscem, a nie numerem USB.
        instance: (!built_in).then(|| usb.id.clone()),
        shared_rgb: (model.lit || native) && !matches!(usb.pid, 0x016b | 0x016d),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller(location: &str) -> Controller {
        Controller {
            name: "x".into(),
            location: location.into(),
            ..Controller::default()
        }
    }

    fn usb(vid: u16, pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn keyboards_without_the_hid_prefix_are_recognised() {
        let raw = controller(r"\\?\hid#vid_2516&pid_0067&mi_01#a");
        let prefixed = controller(r"HID: \\?\hid#vid_2516&pid_1011&mi_00#a");
        assert!(matches(&raw) && matches(&prefixed));
        assert_eq!(position(&raw), Element::Keyboard);
        assert_eq!(position(&prefixed), Element::Strip);
        assert_eq!(path(&raw), raw.location);
    }

    #[test]
    fn other_devices_of_the_same_factory_are_left_alone() {
        // AMD Wraith Prism ma VID Cooler Master, ale to chłodzenie AMD.
        for location in [
            r"HID: \\?\hid#vid_2516&pid_0051&mi_00#a",
            r"HID: \\?\hid#vid_1234&pid_0067&mi_01#a",
            r"HID: \\?\hid#vid_2516&pid_0069&mi_01#a",
            "I2C: 1",
            "",
        ] {
            assert!(!matches(&controller(location)), "{location}");
        }
    }

    #[test]
    fn numbers_are_unique_and_need_an_exact_instance() {
        let mut seen = std::collections::HashSet::new();
        for model in MODELS.iter().chain(&CARDS) {
            assert!(seen.insert(model.pid), "{}", model.name);
        }
        let mouse = device(&usb(VID, 0x0101, "one")).unwrap();
        assert_eq!(mouse.instance.as_deref(), Some("one"));
        assert!(mouse.shared_rgb);
        assert!(device(&usb(VID, 0x0101, "")).is_none());
        assert!(device(&usb(0x1234, 0x0101, "one")).is_none());
        for id in [0x0069, 0x0157, 0x0159, 0x016b, 0x016d] {
            assert_eq!(
                device(&usb(VID, id, "keyboard")).unwrap().shared_rgb,
                !matches!(id, 0x016b | 0x016d)
            );
            assert!(!matches(&controller(&format!(
                r"HID: \\?\hid#vid_2516&pid_{id:04x}&mi_01#a"
            ))));
        }
        assert!(!device(&usb(VID, 0x01ee, "line")).unwrap().shared_rgb);
        let radio = usb(VID, crate::mouse::RECEIVER, "radio");
        let cable = usb(VID, crate::mouse::MM712, "cable");
        let shown =
            |usb: &[UsbInstance]| -> Vec<_> { visible(usb).map(|unit| unit.id.clone()).collect() };
        assert_eq!(shown(&[radio.clone(), cable]), ["cable"]);
        assert_eq!(shown(&[radio]), ["radio"]);
        let card = device(&usb(VID, 0x014d, "one")).unwrap();
        assert!(card.instance.is_none() && card.name == "AMD Radeon RX 6000");
    }
}
