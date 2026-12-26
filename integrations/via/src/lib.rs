//! QmkNgine: klawiatury z QMK, które rozmawiają przez VIA albo Vial. Modelu nie
//! ma na żadnej liście, więc klawiatura sama mówi, co potrafi.

mod actions;
mod board;
mod definition;
mod names;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::{App, AppContext};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription},
    layout::Element,
    protocols::qmk::{self, presence},
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, Inventory, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};

use board::{Board, Knowledge};

pub const INTEGRATION: Integration = Integration {
    id: "via",
    name: "QmkNgine",
    vendor: "QMK, VIA, Vial",
    icon: Icon::Keyboard,
    accent: 0x5fb3ff,
    description: || t!("via.summary"),
    devices: &[DeviceKind::Keyboard],
    detect: |scan| keyboards(scan).iter().map(Found::detected).collect(),
    mount: |tab, _, cx| {
        let tried = RefCell::new(BTreeSet::new());
        let devices = move |cx: &App| connected(&tried, cx);
        device_panel::mount_from(&INTEGRATION, devices, tab, Vec::new(), cx)
    },
    startup: None,
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: &[],
    background: None,
    isolated: || false,
};

/// Klawiatury innych integracji. Mają już swoją stronę w hubie.
const OWNERS: [&Integration; 3] = [
    &nubi::INTEGRATION,
    &dark::INTEGRATION,
    &genesis::INTEGRATION,
];

/// Marki, z którymi rozmawiają własne integracje, także gdy interfejs o tym
/// samym numerze znaczy u nich coś innego.
const OTHER_BRANDS: [u16; 14] = [
    0x03f0, 0x046d, 0x0951, 0x0b05, 0x0db0, 0x1038, 0x1044, 0x10f5, 0x1462, 0x1532, 0x1b1c, 0x1e7d,
    0x2516, 0x31e3,
];

/// Każda klawiatura ma własną nazwę, więc lista mówi tylko o rodzaju
/// oprogramowania.
pub fn catalogue() -> Vec<Listed> {
    ["Vial", "VIA"]
        .map(|firmware| Listed::unchecked(DeviceKind::Keyboard, firmware, true))
        .into()
}

struct Found {
    board: Board,
    name: String,
}

impl Found {
    fn new(device: &UsbDescription) -> Self {
        let name = match device.product.trim() {
            "" => "QMK",
            product => product,
        };
        Self {
            board: Board {
                usb: device.usb.clone(),
                has_vial_mark: device.serial.contains(qmk::SERIAL_MARK),
            },
            name: name.into(),
        }
    }

    fn detected(&self) -> DetectedDevice {
        // Do pierwszej rozmowy wiadomo tylko, że Vial zwykle ma diody RGB.
        let shared_rgb = match self.board.knowledge() {
            Knowledge::Profile(profile) => profile.shape.is_some(),
            Knowledge::Nothing => self.board.has_vial_mark,
            Knowledge::NotQmk => false,
        };
        DetectedDevice {
            kind: DeviceKind::Keyboard,
            name: self.name.clone(),
            instance: Some(self.board.usb.id.clone()),
            shared_rgb,
        }
    }

    fn device(self) -> Device {
        let lights = match self.board.knowledge() {
            Knowledge::Profile(profile) => profile.shape.clone().map(Into::into),
            _ => None,
        };
        Device {
            lights,
            note: String::new(),
            kind: DeviceKind::Keyboard,
            name: self.name,
            instance: self.board.usb.id.clone(),
            connection: Some(Arc::new(self.board)),
        }
    }
}

/// Opisy Windows, bez otwierania urządzeń.
fn keyboards(scan: &HardwareSnapshot) -> Vec<Found> {
    let raw_hid = presence::raw_hid_instances();
    if raw_hid.is_empty() {
        return Vec::new();
    }
    choose(scan.usb_descriptions(), &raw_hid, &owned(scan))
}

fn choose(devices: &[UsbDescription], raw_hid: &[String], owned: &BTreeSet<String>) -> Vec<Found> {
    devices
        .iter()
        .filter(|device| {
            raw_hid.contains(&device.usb.id)
                && !owned.contains(&device.usb.id)
                && !OTHER_BRANDS.contains(&device.usb.vid)
        })
        .map(Found::new)
        .filter(|found| {
            let is_other = matches!(found.board.knowledge(), Knowledge::NotQmk);
            // Nowszy Vial, którego jeszcze nie znamy, zostaje na liście.
            !is_other || found.board.has_vial_mark
        })
        .collect()
}

fn owned(scan: &HardwareSnapshot) -> BTreeSet<String> {
    OWNERS
        .iter()
        .flat_map(|owner| (owner.detect)(scan))
        .filter_map(|device| device.instance)
        .collect()
}

/// Nieznane klawiatury poznajemy w tle, a potem strona rysuje się od nowa.
/// `tried` pilnuje, żeby milcząca klawiatura dostała jedną próbę na otwarcie.
fn connected(tried: &RefCell<BTreeSet<String>>, cx: &App) -> Vec<Device> {
    let found = keyboards(&HardwareSnapshot::default());
    let unknown: Vec<_> = found
        .iter()
        .map(|found| &found.board)
        .filter(|board| matches!(board.knowledge(), Knowledge::Nothing))
        .filter(|board| tried.borrow_mut().insert(board.usb.id.clone()))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        cx.spawn(async move |cx| {
            cx.background_spawn(async move {
                for board in unknown {
                    // Błąd pokaże panel, który i tak czyta tę klawiaturę.
                    let _ = board.profile();
                }
            })
            .await;
            cx.update(|cx| {
                Inventory::refresh(cx);
                device_panel::reload(cx);
            });
        })
        .detach();
    }
    found.into_iter().map(Found::device).collect()
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let found = keyboards(&HardwareSnapshot::default());
    let found = found.iter().find(|found| found.board.usb.id == instance)?;
    let (shape, output) = found.board.open_lights()?;
    Some(DirectLights {
        element: Element::Keyboard,
        shape,
        output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::adapters::UsbInstance;

    fn usb(product: &str, serial: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid: 0x4b42,
                pid: 0x6067,
                id: format!("test {product} {serial}"),
            },
            product: product.into(),
            serial: serial.into(),
        }
    }

    #[test]
    fn before_the_first_talk_only_vial_is_offered_shared_lights() {
        let vial = Found::new(&usb("KBD67", "vial:f64c2b3c"));
        assert!(vial.detected().shared_rgb);
        let via = Found::new(&usb(" ", ""));
        assert!(!via.detected().shared_rgb);
        assert_eq!(via.name, "QMK");
        assert!(via.device().lights.is_none());
    }

    #[test]
    fn keyboards_of_other_integrations_are_left_to_them() {
        let mut brand = usb("Razer", "");
        brand.usb.vid = 0x1532;
        let devices = [usb("Mine", ""), usb("Nubi", ""), usb("Mouse", ""), brand];
        let id = |n: usize| devices[n].usb.id.clone();
        let raw_hid = [id(0), id(1), id(3)];
        let found = choose(&devices, &raw_hid, &BTreeSet::from([id(1)]));
        let names: Vec<_> = found.iter().map(|found| found.name.as_str()).collect();
        assert_eq!(names, ["Mine"]);
    }

    #[test]
    fn shared_lights_and_the_page_use_the_same_name() {
        let device = usb("KBD67", "vial:f64c2b3c");
        let detected = Found::new(&device).detected();
        let shown = Found::new(&device).device();
        assert_eq!(
            (detected.name, detected.instance),
            (shown.name, Some(shown.instance))
        );
    }
}
