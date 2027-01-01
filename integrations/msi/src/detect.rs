//! Co MSI ma w komputerze i który kontroler OpenRGB do tego należy.
//! Tylko dane z Windows, bez otwierania urządzeń.

use std::sync::Arc;

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance, usb_instance_for_hid},
    layout::Element,
    openrgb::{Controller, has_msi_rgb_board, msi_graphics_cards, msi_motherboards},
};
use ngine_ui::{
    DetectedDevice, DeviceKind,
    catalogue::{Listed, Support},
    device_panel::Device,
};

use crate::{
    battery::{self, Dialect, Monitor},
    light::{self, Dock, Model},
    link,
    mouse::{self, Mouse},
};

const VID: u16 = 0x0db0;

/// Producent karty graficznej zapisany w jej identyfikatorze PCI.
const GPU_MAKER: u16 = 0x1462;

/// Rodzaje kontrolerów OpenRGB. Pozostałe numery to układy płyty głównej.
const GPU: u32 = 2;
const STRIP: u32 = 4;
const KEYBOARD: u32 = 5;
const LAPTOP: u32 = 19;
const MONITOR: u32 = 20;

/// Sterownik Optix pokazuje jako listwę ten sam monitor, który drugi sterownik
/// opisuje dokładniej. Dwa kontrolery wysyłałyby kolory jeden przez drugi.
pub fn matches(controller: &Controller) -> bool {
    controller.vendor.trim() == "MSI"
        && !controller.name.trim().is_empty()
        && controller.kind != STRIP
        && !(position(controller) == Element::Motherboard
            && ngine_core::openrgb::msi_motherboards().any(|name| controller.name.contains(name)))
}

pub fn position(controller: &Controller) -> Element {
    match controller.kind {
        GPU => Element::Gpu,
        KEYBOARD | LAPTOP => Element::Keyboard,
        // Hub nie ma kategorii monitorów, więc są wśród akcesoriów świetlnych.
        MONITOR => Element::Strip,
        _ => Element::Motherboard,
    }
}

/// Płyta i karta są jedyne w swoim rodzaju. Resztę wskazuje egzemplarz USB.
pub fn instance(controller: &Controller) -> Option<String> {
    match position(controller) {
        Element::Motherboard | Element::Gpu => None,
        _ => usb_instance_for_hid(controller.location.strip_prefix("HID:")?.trim()),
    }
}

const PERIPHERALS: [((u16, u16), DeviceKind, &str); 2] = [
    ((0x0db0, 0x0b30), DeviceKind::Keyboard, "Vigor GK30"),
    // Wszystkie monitory z Mystic Light mają ten sam numer USB.
    ((0x1462, 0x3fa4), DeviceKind::Strip, "Gaming Monitor"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Protocol {
    /// Wszystkie ustawienia i światła.
    Mouse,
    /// Same światła.
    Dock,
    Battery(Dialect),
}

impl Protocol {
    fn lamp(self) -> Option<Model> {
        match self {
            Self::Mouse => Some(Model::Mouse),
            Self::Dock => Some(Model::Dock),
            Self::Battery(_) => None,
        }
    }
}

/// Urządzenie z własnym protokołem, poza OpenRGB.
#[derive(Clone, Copy, Debug)]
struct Desk {
    pid: u16,
    kind: DeviceKind,
    name: &'static str,
    protocol: Protocol,
}

const MOUSE: Desk = Desk {
    pid: mouse::PID,
    kind: DeviceKind::Mouse,
    name: "VERSA PRO WIRELESS",
    protocol: Protocol::Mouse,
};
/// Stacja ładująca sprzedawana z myszą. Ma własny numer USB i własne światła.
const DOCK: Desk = Desk {
    pid: link::DOCK,
    kind: DeviceKind::Strip,
    name: "MOUSE DOCK PRO",
    protocol: Protocol::Dock,
};
/// Mysz na kablu jest przed swoim odbiornikiem, bo on wtedy milczy.
const OTHERS: [Desk; 4] = [
    Desk {
        pid: 0x9e22,
        kind: DeviceKind::Mouse,
        name: "VERSA 300 ELITE WIRELESS",
        protocol: Protocol::Battery(battery::VERSA_300),
    },
    Desk {
        pid: 0x0d3b,
        kind: DeviceKind::Mouse,
        name: "CLUTCH GM31 LIGHTWEIGHT WIRELESS",
        protocol: Protocol::Battery(battery::CLUTCH),
    },
    Desk {
        pid: 0x0d3c,
        kind: DeviceKind::Mouse,
        name: "CLUTCH GM31 LIGHTWEIGHT WIRELESS",
        protocol: Protocol::Battery(battery::CLUTCH),
    },
    Desk {
        pid: 0x1620,
        kind: DeviceKind::Keyboard,
        name: "STRIKE PRO WIRELESS",
        protocol: Protocol::Battery(Dialect::Pro),
    },
];

impl Desk {
    fn find<'a>(&self, usb: &'a [UsbInstance]) -> Option<&'a UsbInstance> {
        let mut usb = usb.iter();
        usb.find(|usb| (usb.vid, usb.pid) == (VID, self.pid) && !usb.id.is_empty())
    }

    fn at(&self, usb: &UsbInstance) -> DetectedDevice {
        let is_lit = self.protocol.lamp().is_some();
        if is_lit {
            ngine_ui::hardware::register_direct(&usb.id, light::open);
        }
        DetectedDevice {
            instance: Some(usb.id.clone()),
            ..part(self.kind, self.name, is_lit)
        }
    }
}

/// Mysz na kablu ma jedną kartę razem ze swoim odbiornikiem. Stacja świeci
/// niezależnie od myszy, więc ma osobną.
fn desk(usb: &[UsbInstance]) -> Vec<(Desk, &UsbInstance)> {
    let mut found: Vec<(Desk, &UsbInstance)> = Vec::new();
    for model in [MOUSE, DOCK].into_iter().chain(OTHERS) {
        if let Some(unit) = model.find(usb)
            && !found.iter().any(|(other, _)| other.name == model.name)
        {
            found.push((model, unit));
        }
    }
    found
}

/// Urządzenia, z którymi program rozmawia sam.
pub fn own(usb: &[UsbInstance]) -> Vec<Device> {
    let devices = desk(usb).into_iter().map(|(model, unit)| {
        let usb = unit.clone();
        Device {
            kind: model.kind,
            name: format!("MSI {}", model.name),
            instance: unit.id.clone(),
            connection: match model.protocol {
                Protocol::Mouse => Some(Arc::new(Mouse(usb))),
                Protocol::Dock => Some(Arc::new(Dock(usb))),
                Protocol::Battery(dialect) => Some(Arc::new(Monitor { usb, dialect })),
            },
            lights: model.protocol.lamp().map(|lamp| lamp.shape().into()),
            note: String::new(),
        }
    });
    devices.collect()
}

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    PERIPHERALS
        .iter()
        .map(|&((vid, pid), _, _)| UsbModel::new(vid, pid))
        .chain([MOUSE.pid, DOCK.pid, 0x0076].map(|pid| UsbModel::new(VID, pid)))
        .chain(OTHERS.map(|model| UsbModel::new(VID, model.pid)))
}

pub fn catalogue() -> impl Iterator<Item = Listed> {
    PERIPHERALS
        .iter()
        .map(|(_, kind, name)| Listed::unchecked(*kind, format!("MSI {name}"), true))
        .chain(
            msi_motherboards().map(|name| {
                Listed::unchecked(DeviceKind::Motherboard, format!("MSI {name}"), true)
            }),
        )
        .chain(msi_graphics_cards().map(|name| Listed::unchecked(DeviceKind::Gpu, name, true)))
        .chain([MOUSE, DOCK].into_iter().chain(OTHERS).map(|model| {
            let support = match model.protocol {
                Protocol::Mouse | Protocol::Dock => Support::Checked,
                Protocol::Battery(_) => Support::Expected,
            };
            Listed::new(model.kind, format!("MSI {}", model.name), support).usb(VID, model.pid)
        }))
}

pub fn connected(scan: &HardwareSnapshot) -> Vec<DetectedDevice> {
    ngine_core::dpi_shift::register(
        crate::INTEGRATION.id,
        MOUSE
            .find(scan.usb())
            .map(|usb| (usb.id.clone(), mouse::shift::source(usb.clone()))),
    );
    let board = scan
        .base_board()
        .and_then(|board| motherboard(board, scan.usb()));
    let cards = scan
        .gpus()
        .iter()
        .filter(|card| card.subsystem_vendor() == GPU_MAKER)
        .map(|card| part(DeviceKind::Gpu, &card.name, true));
    board
        .into_iter()
        .chain(cards)
        .chain(scan.usb().iter().filter_map(peripheral))
        .chain(
            desk(scan.usb())
                .into_iter()
                .map(|(model, usb)| model.at(usb)),
        )
        .collect()
}

fn part(kind: DeviceKind, model: &str, shared_rgb: bool) -> DetectedDevice {
    DetectedDevice {
        kind,
        name: format!("MSI {model}"),
        instance: None,
        shared_rgb,
    }
}

/// Płyta bez kontrolera, który wolno włączyć, jest tylko rozpoznana.
fn motherboard(board: (&str, &str), usb: &[UsbInstance]) -> Option<DetectedDevice> {
    let maker = board.0.to_ascii_lowercase();
    (maker == "msi" || maker.starts_with("micro-star")).then(|| {
        if let Some(unit) = ngine_core::openrgb::msi_761(board, usb) {
            super::native::adopt_look(&unit.id, board.1);
            ngine_ui::hardware::register_direct(&unit.id, super::native::open);
            ngine_core::lights::argb::register(&unit.id, super::native::ports());
            let mut found = part(DeviceKind::Motherboard, board.1, true);
            found.instance = Some(unit.id.clone());
            return found;
        }
        part(
            DeviceKind::Motherboard,
            board.1,
            has_msi_rgb_board(board, usb),
        )
    })
}

fn peripheral(usb: &UsbInstance) -> Option<DetectedDevice> {
    let (_, kind, name) = PERIPHERALS
        .iter()
        .find(|(id, ..)| *id == (usb.vid, usb.pid))?;
    (!usb.id.is_empty()).then(|| DetectedDevice {
        instance: Some(usb.id.clone()),
        ..part(*kind, name, true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller(vendor: &str, kind: u32) -> Controller {
        Controller {
            vendor: vendor.into(),
            name: "x".into(),
            kind,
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
    fn catalogue_includes_pc_parts_without_claiming_hardware_tests() {
        let entries: Vec<_> = catalogue().collect();
        for model in &entries {
            let support = match &*model.name {
                "MSI VERSA PRO WIRELESS" | "MSI MOUSE DOCK PRO" => Support::Checked,
                _ => Support::Expected,
            };
            assert_eq!(model.support, support, "{}", model.name);
        }
        for (kind, name) in [
            (
                DeviceKind::Gpu,
                "MSI GeForce RTX 3080 12GB Gaming Z Trio LHR",
            ),
            (
                DeviceKind::Motherboard,
                "MSI MAG X870 TOMAHAWK WIFI (MS-7E51)",
            ),
            (DeviceKind::Keyboard, "MSI Vigor GK30"),
        ] {
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.kind == kind && entry.name == name)
            );
        }
        assert_eq!(usb_models().count(), PERIPHERALS.len() + OTHERS.len() + 3);
    }

    #[test]
    fn a_mouse_and_its_dock_are_lit_separately() {
        let both = [usb(0x0db0, 0x1188, "dock"), usb(0x0db0, 0x1fc6, "mouse")];
        let cards = desk(&both);
        let cards = cards.iter().map(|(model, unit)| model.at(unit));
        let cards: Vec<_> = cards
            .map(|card| (card.name, card.instance.unwrap(), card.shared_rgb))
            .collect();
        assert_eq!(
            cards,
            [
                ("MSI VERSA PRO WIRELESS".into(), "mouse".into(), true),
                ("MSI MOUSE DOCK PRO".into(), "dock".into(), true),
            ]
        );
        let zones = |device: Device| device.lights.unwrap().shape.spots().len();
        assert_eq!(
            own(&both).into_iter().map(zones).collect::<Vec<_>>(),
            [3, 1]
        );
        assert!(desk(&[usb(0x0db0, 0x1fc6, "")]).is_empty());
    }

    #[test]
    fn a_wired_mouse_hides_its_own_receiver() {
        let radio = usb(0x0db0, 0x0d3c, "radio");
        let both = [radio.clone(), usb(0x0db0, 0x0d3b, "cable")];
        let shown = |usb: &[UsbInstance]| -> Vec<_> {
            own(usb).into_iter().map(|device| device.instance).collect()
        };
        assert_eq!(shown(&both), ["cable"]);
        assert_eq!(shown(&[radio]), ["radio"]);
    }

    #[test]
    fn every_own_device_matches_its_card() {
        let all =
            [0x1fc6, 0x1188, 0x9e22, 0x0d3c, 0x1620].map(|pid| usb(0x0db0, pid, &pid.to_string()));
        let cards: Vec<_> = desk(&all)
            .into_iter()
            .map(|(model, usb)| model.at(usb))
            .collect();
        let own = own(&all);
        assert_eq!(own.len(), 5);
        for device in own {
            assert!(cards.iter().any(|card| {
                (card.kind, &card.name, card.instance.as_ref())
                    == (device.kind, &device.name, Some(&device.instance))
            }));
        }
    }

    #[test]
    fn one_monitor_never_becomes_two_controllers() {
        assert!(matches(&controller("MSI", MONITOR)));
        assert!(!matches(&controller("MSI", STRIP)));
        assert!(matches(&controller("MSI", 0)));
        assert!(!matches(&controller("SteelSeries", KEYBOARD)));
        assert!(!matches(&controller("", 0)));
    }

    #[test]
    fn a_board_is_lit_only_through_a_safe_controller() {
        let board = ("Micro-Star International Co., Ltd.", "B550 (MS-7C91)");
        let lit = motherboard(board, &[usb(0x1462, 0x7c91, "a")]).unwrap();
        assert!(lit.shared_rgb && lit.name == "MSI B550 (MS-7C91)");
        // Numer z listy detektorów, które OpenRGB uważa za niesprawdzone.
        assert!(
            !motherboard(board, &[usb(0x1462, 0x7c42, "a")])
                .unwrap()
                .shared_rgb
        );
        assert!(!motherboard(board, &[]).unwrap().shared_rgb);
        assert!(motherboard(("Dell Inc.", "x"), &[usb(0x1462, 0x7c91, "a")]).is_none());
    }

    #[test]
    fn the_scan_and_openrgb_agree_on_the_category() {
        for ((vid, pid), kind) in [((0x0db0, 0x0b30), KEYBOARD), ((0x1462, 0x3fa4), MONITOR)] {
            let found = peripheral(&usb(vid, pid, "one")).unwrap();
            assert_eq!(found.kind.art(), position(&controller("MSI", kind)));
            assert_eq!(found.instance.as_deref(), Some("one"));
            assert!(peripheral(&usb(vid, pid, "")).is_none());
        }
        assert!(peripheral(&usb(0x0db0, 0x3fa4, "one")).is_none());
        assert_eq!(instance(&controller("MSI", KEYBOARD)), None);
    }
}
