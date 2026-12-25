//! DarkNgine: klawiatury i myszy Dark Project. Ustawienia trafiają do pamięci
//! urządzenia. Numerów USB słuchawek producent nie publikuje.

mod catalog;
mod mice;
mod protocols;

use std::sync::Arc;

use catalog::{Kind, Older};
use mice::{Link, Mouse};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
    badge::Badge,
    device::Connection,
    hid::Collection,
    protocols::{
        compx::CompxMouse,
        qmk::{self, Firmware, QmkKeyboard},
        sonix::{Model, SonixKeyboard},
    },
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};
use protocols::{dp_one::DpOne, gsky::Gsky, kd98::Kd98, witmod::Witmod};

pub const INTEGRATION: Integration = Integration {
    id: "dark",
    name: "DarkNgine",
    vendor: "Dark Project",
    icon: Icon::Keyboard,
    accent: Badge::Dark.accent(),
    description: || t!("dark.summary"),
    devices: &[DeviceKind::Keyboard, DeviceKind::Mouse],
    detect: |scan| {
        recognise(scan.usb_descriptions())
            .iter()
            .map(|found| DetectedDevice {
                kind: found.kind(),
                name: found.name(),
                instance: Some(found.instance()),
                shared_rgb: false,
            })
            .collect()
    },
    mount: |tab, _, cx| device_panel::mount(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: None,
    input_profiles: false,
    game_events: false,
    features: &[],
    background: None,
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let keyboards = (catalog::SONIX.iter().map(Keyboard::Sonix))
        .chain(catalog::OLDER.iter().map(Keyboard::Older))
        .chain([Keyboard::Vial])
        .map(|keyboard| {
            let has_settings =
                !matches!(&keyboard, Keyboard::Older(model) if model.kind == Kind::RecognisedOnly);
            Listed::unchecked(DeviceKind::Keyboard, keyboard.name(), has_settings)
        });
    // Odbiornik może należeć do kilku modeli, a kabel tylko do jednego.
    let cables = mice::MICE.iter().filter(|mouse| mouse.link == Link::Cable);
    let mice = cables.map(|mouse| {
        let name = format!("Dark Project {}", mouse.name);
        Listed::unchecked(DeviceKind::Mouse, name, !mouse.models.is_empty())
    });
    keyboards.chain(mice).collect()
}

enum Keyboard {
    Sonix(&'static Model),
    Older(&'static Older),
    /// Terra Nova i Terra Nostra po zmianie oprogramowania na Vial.
    Vial,
}

impl Keyboard {
    fn recognise(device: &UsbDescription) -> Option<Self> {
        const TERRA_WITH_VIAL: (u16, u16) = (0x342d, 0xe40b);
        let usb = &device.usb;
        if let Some(model) = Model::find(catalog::SONIX, usb.vid, usb.pid, &device.product) {
            return Some(Self::Sonix(model));
        }
        if let Some(model) = Older::find(usb.vid, usb.pid, &device.product) {
            return Some(Self::Older(model));
        }
        let has_vial = device.serial.contains(qmk::SERIAL_MARK);
        (has_vial && (usb.vid, usb.pid) == TERRA_WITH_VIAL).then_some(Self::Vial)
    }

    fn name(&self) -> String {
        let model = match self {
            Self::Sonix(model) => model.name,
            Self::Older(model) => model.name,
            Self::Vial => "Terra Nova / Nostra",
        };
        format!("Dark Project {model}")
    }

    fn connect(&self, device: &UsbDescription) -> Option<Arc<dyn Connection>> {
        let UsbInstance { vid, pid, id } = device.usb.clone();
        Some(match self {
            Self::Sonix(model) => Arc::new(SonixKeyboard::new(model, id)),
            Self::Vial => Arc::new(QmkKeyboard::new(Firmware::Vial, vid, pid, id)),
            Self::Older(model) => return connect_older(model.kind, device),
        })
    }
}

fn connect_older(kind: Kind, device: &UsbDescription) -> Option<Arc<dyn Connection>> {
    let UsbInstance { vid, pid, id } = device.usb.clone();
    let collection = |interface, usage_page, usage| Collection {
        vid,
        pid,
        interface: Some(interface),
        usage_page,
        usage,
    };
    Some(match kind {
        Kind::Gsky { wireless } => Arc::new(protocols::Keyboard {
            family: Gsky {
                iso: device.product.contains("ISO"),
                wireless,
            },
            collection: collection(2, 0xff01, 0x01),
            instance: id,
        }),
        Kind::DpOne { iso } => Arc::new(protocols::Keyboard {
            family: DpOne { iso },
            collection: collection(3, 0xff00, 0x02),
            instance: id,
        }),
        Kind::Kd98 => Arc::new(protocols::Keyboard {
            family: Kd98,
            collection: collection(2, 0xff13, 0x01),
            instance: id,
        }),
        Kind::Witmod => Arc::new(protocols::Keyboard {
            family: Witmod,
            collection: collection(2, 0xff1b, 0x91),
            instance: id,
        }),
        Kind::Via => Arc::new(QmkKeyboard::new(Firmware::Via, vid, pid, id)),
        Kind::RecognisedOnly => return None,
    })
}

/// Jedno urządzenie z listy USB, zanim ktokolwiek z nim porozmawia.
enum Found<'a> {
    Keyboard(Keyboard, &'a UsbDescription),
    Mouse(&'static Mouse, &'a UsbDescription),
}

impl<'a> Found<'a> {
    fn new(device: &'a UsbDescription) -> Option<Self> {
        if let Some(mouse) = Mouse::find(device.usb.vid, device.usb.pid) {
            return Some(Self::Mouse(mouse, device));
        }
        Some(Self::Keyboard(Keyboard::recognise(device)?, device))
    }

    fn kind(&self) -> DeviceKind {
        match self {
            Self::Keyboard(..) => DeviceKind::Keyboard,
            Self::Mouse(..) => DeviceKind::Mouse,
        }
    }

    fn name(&self) -> String {
        match self {
            Self::Keyboard(keyboard, _) => keyboard.name(),
            Self::Mouse(mouse, usb) => usb.possibly(&format!("Dark Project {}", mouse.name)),
        }
    }

    fn instance(&self) -> String {
        let (Self::Keyboard(_, device) | Self::Mouse(_, device)) = self;
        device.usb.id.clone()
    }

    fn connect(&self) -> Option<Arc<dyn Connection>> {
        match self {
            Self::Keyboard(keyboard, device) => keyboard.connect(device),
            Self::Mouse(mouse, _) if mouse.models.is_empty() => None,
            Self::Mouse(mouse, device) => {
                let UsbInstance { vid, pid, id } = device.usb.clone();
                Some(Arc::new(CompxMouse::new(mouse.models, vid, pid, id)))
            }
        }
    }
}

/// Mysz podłączona kablem i jej odbiornik to jedno urządzenie. Zostaje kabel.
fn recognise(devices: &[UsbDescription]) -> Vec<Found<'_>> {
    let mut found: Vec<_> = devices.iter().filter_map(Found::new).collect();
    let cables: Vec<_> = found.iter().filter_map(mouse_on(Link::Cable)).collect();
    for cable in cables {
        let receiver = found.iter().position(|device| {
            mouse_on(Link::Receiver)(device).is_some_and(|other| shares_a_model(cable, other))
        });
        if let Some(index) = receiver {
            found.remove(index);
        }
    }
    found
}

fn mouse_on(link: Link) -> impl Fn(&Found) -> Option<&'static Mouse> {
    move |device| match device {
        Found::Mouse(mouse, _) if mouse.link == link => Some(*mouse),
        _ => None,
    }
}

fn shares_a_model(one: &Mouse, other: &Mouse) -> bool {
    let has = |name| other.models.iter().any(|model| model.name == name);
    one.models.iter().any(|model| has(model.name))
}

fn connected() -> Vec<Device> {
    recognise(HardwareSnapshot::default().usb_descriptions())
        .iter()
        .map(|found| Device {
            kind: found.kind(),
            name: found.name(),
            instance: found.instance(),
            connection: found.connect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(vid: u16, pid: u16, product: &str, serial: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid,
                pid,
                id: "one".into(),
            },
            product: product.into(),
            serial: serial.into(),
        }
    }

    fn name(device: &UsbDescription) -> Option<String> {
        Found::new(device).map(|found| found.name())
    }

    #[test]
    fn the_same_usb_name_can_mean_two_different_boards() {
        const NAME: &str = "DPKB_ONIONITE_87_ANSI_BL_WL";
        let gsky = usb(0x342d, 0xe410, NAME, "");
        let sonix = usb(0x0c45, 0x810a, NAME, "");
        assert!(matches!(
            Keyboard::recognise(&gsky),
            Some(Keyboard::Older(_))
        ));
        assert!(matches!(
            Keyboard::recognise(&sonix),
            Some(Keyboard::Sonix(_))
        ));
    }

    #[test]
    fn models_without_a_known_protocol_are_listed_but_never_connected() {
        let dongle = usb(0x342d, 0xe411, "ONIONITE87_2.4G", "");
        assert!(name(&dongle).is_some());
        let keyboard = Keyboard::recognise(&dongle).unwrap();
        assert!(keyboard.connect(&dongle).is_none());
        // Panel numeryczny innej klawiatury ma ten sam numer USB.
        assert_eq!(name(&usb(0x0c45, 0x8007, "NumPad", "")), None);
        assert_eq!(name(&usb(0x342d, 0xe40b, "Terra", "")), None);
    }

    #[test]
    fn a_shared_usb_number_never_promises_a_model() {
        let named = usb(0x3554, 0xf53d, "Gaming Mouse", "");
        assert_eq!(name(&named).unwrap(), "Gaming Mouse (Dark Project Nexus?)");
        let wired = usb(0x2ea8, 0x2203, "", "");
        assert_eq!(name(&wired).unwrap(), "Dark Project ME4 One Wired?");
        assert!(Found::new(&wired).unwrap().connect().is_none());
        assert!(Found::new(&named).unwrap().connect().is_some());
    }

    #[test]
    fn a_charging_mouse_hides_only_its_own_receiver() {
        let count = |numbers: &[(u16, u16)]| {
            let devices: Vec<_> = numbers
                .iter()
                .map(|(vid, pid)| usb(*vid, *pid, "Mouse", ""))
                .collect();
            recognise(&devices).len()
        };
        assert_eq!(count(&[(0x3554, 0xfb05), (0x3554, 0xfb07)]), 1);
        assert_eq!(count(&[(0x25a7, 0xfa7c), (0x25a7, 0xfa7b)]), 1);
        // Nexus nie używa odbiornika Novusa, a dwa odbiorniki to dwie myszy.
        assert_eq!(count(&[(0x3554, 0xf53d), (0x3554, 0xfb08)]), 2);
        assert_eq!(count(&[(0x3554, 0xfb08), (0x3554, 0xfb08)]), 2);
    }
}
