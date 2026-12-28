//! QmkNGine: klawiatury z QMK, które rozmawiają przez VIA albo Vial. Modelu nie
//! ma na żadnej liście, więc klawiatura sama mówi, co potrafi.

mod actions;
mod art;
mod board;
mod definition;
mod feature;
mod keychron;
mod names;
mod native;
mod standard;

use std::collections::BTreeSet;
use std::sync::Arc;

use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription},
    layout::Element,
    protocols::qmk::{self, presence},
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport, catalogue::Listed,
    device_panel::Device, icons::Icon, service,
};

use board::{Board, Knowledge};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "via",
    name: "QmkNGine",
    vendor: "QMK, VIA, Vial",
    icon: Icon::Keyboard,
    accent: 0x5fb3ff,
    description: || t!("via.summary"),
    devices: &[DeviceKind::Keyboard],
    detect: |scan| keyboards(scan).iter().map(Found::detected).collect(),
    mount: |tab, _, cx| service::probe_panel(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: art::ALL,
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

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::{Qualifier, UsbModel};
    native::IDS
        .iter()
        .map(|&(vid, pid, _, name)| {
            let usb = UsbModel::new(vid, pid);
            name.map_or(usb, |text| usb.matching(Qualifier::Product(text)))
        })
        .chain([
            UsbModel::new(0x7470, 0x0002),
            UsbModel::new(0x3434, 0x0a30),
            UsbModel::new(0x3434, 0xd030),
        ])
        .chain(keychron::models().map(|(pid, _)| UsbModel::new(0x3434, pid)))
        .chain(feature::models().map(|(vid, pid, _)| UsbModel::new(vid, pid)))
}

const K3_MAX: &str = "Keychron K3 Max ANSI RGB";

pub fn catalogue() -> Vec<Listed> {
    let device = |name: &str| Listed::unchecked(DeviceKind::Keyboard, name, true);
    let mut list = vec![
        device("Vial"),
        device("VIA"),
        device("Anvil Native").usb(0x7470, 0x0002),
    ];
    for pid in [0x0a30, 0xd030] {
        list.push(device(K3_MAX).usb(0x3434, pid));
    }
    list.extend(native::models().map(|(vid, pid, name)| device(name).usb(vid, pid)));
    list.extend(keychron::models().map(|(pid, model)| device(model.name).usb(0x3434, pid)));
    list.extend(feature::models().map(|(vid, pid, name)| device(name).usb(vid, pid)));
    list
}

struct Found {
    board: Board,
    name: String,
    stock: Option<feature::Device>,
}

impl Found {
    fn new(device: &UsbDescription) -> Self {
        let name = match device.product.trim() {
            "" => "QMK",
            product => product,
        };
        let board = Board {
            usb: device.usb.clone(),
            has_vial_mark: device.serial.contains(qmk::SERIAL_MARK),
        };
        // The firmware product string can be just "QMK" or "GMMK".
        // Use the catalogue label without changing the selected protocol.
        let name = match (device.usb.vid, device.usb.pid) {
            (0x372e, 0x106c) => "AULA 8K",
            (0x3554, 0xfa09) => "AULA 2.4 GHz",
            (0x320f, _) => feature::Device::for_usb(&device.usb).map_or(name, |d| d.title()),
            (0x3434, 0x0a30) => K3_MAX,
            // A shared receiver alone does not identify a keyboard.
            // The non-Vial probe validates 3434:0a30 in identify_k3.
            (0x3434, 0xd030)
                if !board.has_vial_mark && matches!(board.knowledge(), Knowledge::Profile(_)) =>
            {
                K3_MAX
            }
            (0x3434, pid) => keychron::model(pid).map_or(name, |model| model.name),
            _ => native::title(&device.usb).unwrap_or(name),
        };
        Self {
            stock: None,
            board,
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
            shared_rgb: self.stock.is_none() && shared_rgb,
        }
    }

    fn device(self) -> Device {
        if let Some(stock) = self.stock {
            return Device {
                lights: None,
                note: String::new(),
                kind: DeviceKind::Keyboard,
                name: self.name,
                instance: self.board.usb.id.clone(),
                connection: Some(Arc::new(stock)),
            };
        }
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
    choose(scan.usb_descriptions(), &raw_hid, &owned(scan))
}

fn choose(devices: &[UsbDescription], raw_hid: &[String], owned: &BTreeSet<String>) -> Vec<Found> {
    devices
        .iter()
        .filter(|device| {
            (native::matches(device)
                || (native::title(&device.usb).is_none() && raw_hid.contains(&device.usb.id))
                || feature::Device::for_usb(&device.usb).is_some())
                && !owned.contains(&device.usb.id)
                && !OTHER_BRANDS.contains(&device.usb.vid)
        })
        .map(|device| {
            let mut found = Found::new(device);
            if !found.board.has_vial_mark
                && !raw_hid.contains(&device.usb.id)
                && let Some(stock) = feature::Device::for_usb(&device.usb)
            {
                found.name = stock.title().into();
                found.stock = Some(stock);
            }
            found
        })
        .filter(|found| {
            let is_other = matches!(found.board.knowledge(), Knowledge::NotQmk);
            // Nowszy Vial, którego jeszcze nie znamy, zostaje na liście.
            found.stock.is_some() || !is_other || found.board.has_vial_mark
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

/// The host de-duplicates these initial reads and refreshes the panel.
fn connected() -> Vec<service::Probe> {
    keyboards(&HardwareSnapshot::default())
        .into_iter()
        .map(|found| {
            let initialize = (found.stock.is_none()
                && native::title(&found.board.usb).is_none()
                && matches!(found.board.knowledge(), Knowledge::Nothing))
            .then(|| {
                let board = found.board.clone();
                Box::new(move || {
                    let _ = board.profile();
                }) as Box<dyn FnOnce() + Send>
            });
            service::Probe {
                device: found.device(),
                initialize,
            }
        })
        .collect()
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let found = keyboards(&HardwareSnapshot::default());
    let found = found.iter().find(|found| found.board.usb.id == instance)?;
    if found.stock.is_some() {
        return None;
    }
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
    fn glorious_qmk_keeps_the_via_route_and_stock_never_auto_probes() {
        let mut candidate = usb("GMMK", "");
        candidate.usb.vid = 0x320f;
        candidate.usb.pid = 0x5044;
        let raw = [candidate.usb.id.clone()];
        let devices = [candidate];
        let stock = choose(&devices, &[], &BTreeSet::new());
        assert!(stock[0].stock.is_some());
        assert!(!stock[0].detected().shared_rgb);
        let qmk = choose(&devices, &raw, &BTreeSet::new());
        assert!(qmk[0].stock.is_none());
        assert_eq!(qmk[0].name, "Glorious GMMK Pro");
        assert_eq!(qmk[0].name, stock[0].name);
    }

    #[test]
    fn known_wired_boards_keep_their_catalogue_titles_on_generic_firmware() {
        for (vid, pid, title) in [
            (0x3434, 0x0a30, K3_MAX),
            (0x3434, 0x0b10, "Keychron Q1 HE"),
            (0x3434, 0x0e40, "Keychron K4 HE"),
            (0x3434, 0xd030, "Receiver"),
            (0x3434, 0xffff, "Receiver"),
            (0x320f, 0x5045, "Glorious GMMK 2 65%"),
            (0x320f, 0x504b, "Glorious GMMK 2 96%"),
        ] {
            let mut candidate = usb("Receiver", "");
            candidate.usb.vid = vid;
            candidate.usb.pid = pid;
            let found = Found::new(&candidate);
            assert_eq!(found.detected().name, title);
            let shown = found.device();
            assert_eq!(shown.name, title);
            assert_eq!(shown.instance, candidate.usb.id);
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
