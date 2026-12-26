//! NubiNgine: klawiatury Nubi. Ustawienia trafiają do pamięci klawiatury.

mod catalog;

use std::sync::Arc;

use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription},
    badge::Badge,
    device::Connection,
    layout::Element,
    lights::Shape,
    protocols::{
        qmk::{self, Firmware, QmkKeyboard},
        sonix::{Model, SonixKeyboard},
    },
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};

pub const INTEGRATION: Integration = Integration {
    id: "nubi",
    name: "NubiNgine",
    vendor: "Nubi",
    icon: Icon::Keyboard,
    accent: Badge::Nubi.accent(),
    description: || t!("nubi.summary"),
    devices: &[DeviceKind::Keyboard],
    detect: |scan| {
        scan.usb_descriptions()
            .iter()
            .filter_map(detected)
            .collect()
    },
    mount: |tab, _, cx| device_panel::mount(&INTEGRATION, connected, tab, cx),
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

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    catalog::MODELS.iter().flat_map(UsbModel::sonix)
}

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let keyboards = catalog::MODELS.iter().map(Keyboard::Sonix);
    keyboards
        .chain([Keyboard::Vial])
        .map(|keyboard| Listed::unchecked(DeviceKind::Keyboard, keyboard.name(), true))
        .collect()
}

/// Podłączona klawiatura i protokół, którym się z nią rozmawia.
enum Keyboard {
    Sonix(&'static Model),
    /// NK68 CNC. Producent nie podaje jej identyfikatora USB.
    Vial,
}

impl Keyboard {
    fn recognise(device: &UsbDescription) -> Option<Self> {
        let usb = &device.usb;
        if let Some(model) = Model::find(catalog::MODELS, usb.vid, usb.pid, &device.product) {
            return Some(Self::Sonix(model));
        }
        let is_nk68 = device.product.to_ascii_lowercase().contains("nk68");
        (is_nk68 && device.serial.contains(qmk::SERIAL_MARK)).then_some(Self::Vial)
    }

    fn name(&self) -> String {
        match self {
            Self::Sonix(model) => format!("Nubi {}", model.name),
            Self::Vial => "Nubi NK68 CNC".into(),
        }
    }

    fn connect(&self, device: &UsbDescription) -> Arc<dyn Connection> {
        match self {
            Self::Sonix(model) => Arc::new(SonixKeyboard::new(model, device.usb.id.clone())),
            Self::Vial => Arc::new(vial(device)),
        }
    }

    /// Diody, którym program wysyła kolory. Dla SONiX nikt nie sprawdził, czy
    /// takie klatki omijają pamięć.
    fn lights(&self) -> Option<Shape> {
        matches!(self, Self::Vial).then_some(Shape::Keys { full: false })
    }
}

fn vial(device: &UsbDescription) -> QmkKeyboard {
    let usb = &device.usb;
    QmkKeyboard::new(Firmware::Vial, usb.vid, usb.pid, usb.id.clone())
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let mut devices = scan.usb_descriptions().iter();
    let device = devices.find(|device| device.usb.id == instance)?;
    Some(DirectLights {
        element: Element::Keyboard,
        shape: Keyboard::recognise(device)?.lights()?,
        output: vial(device).live().ok()?,
    })
}

fn detected(device: &UsbDescription) -> Option<DetectedDevice> {
    let keyboard = Keyboard::recognise(device)?;
    Some(DetectedDevice {
        kind: DeviceKind::Keyboard,
        name: keyboard.name(),
        instance: Some(device.usb.id.clone()),
        shared_rgb: keyboard.lights().is_some(),
    })
}

fn connected() -> Vec<Device> {
    HardwareSnapshot::default()
        .usb_descriptions()
        .iter()
        .filter_map(|device| {
            let keyboard = Keyboard::recognise(device)?;
            Some(Device {
                lights: keyboard.lights().map(Into::into),
                note: String::new(),
                kind: DeviceKind::Keyboard,
                name: keyboard.name(),
                instance: device.usb.id.clone(),
                connection: Some(keyboard.connect(device)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::adapters::UsbInstance;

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

    #[test]
    fn keyboards_are_recognised_by_name_and_vial_also_by_its_mark() {
        let name = |device| detected(&device).map(|device| device.name);
        let live = |device| detected(&device).unwrap().shared_rgb;
        assert!(live(usb(0x1234, 1, "NK68 CNC", "vial:f64c2b3c")));
        assert!(!live(usb(0x0c45, 0x80c9, "NK68-HE-WH", "")));
        let he = usb(0x0c45, 0x80c9, "NK68-HE-WH", "");
        assert_eq!(name(he).as_deref(), Some("Nubi NK68 HE"));
        let cnc = usb(0x1234, 1, "NK68 CNC", "vial:f64c2b3c");
        assert_eq!(name(cnc).as_deref(), Some("Nubi NK68 CNC"));
        assert_eq!(name(usb(0x1234, 1, "NK68 CNC", "")), None);
        assert_eq!(name(usb(0x1234, 1, "Other", "vial:f64c2b3c")), None);
    }
}
