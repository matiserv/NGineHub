//! EndoNGine: klawiatury i myszy Endorfy, dawniej SPC Gear. Ustawienia trafiają
//! do pamięci urządzenia.

mod catalog;
mod evision;
mod viro;

use std::sync::Arc;

use catalog::{Driver, LIV_PLUS, LIV_PLUS_LAYOUT, Link, Model};
use evision::{Keyboard, lights::Live};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    device::Connection,
    lights::Shape,
    protocols::compx::{CompxBattery, CompxMouse},
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};

pub const INTEGRATION: Integration = Integration {
    id: "endorfy",
    name: "EndoNGine",
    vendor: "Endorfy, SPC Gear",
    icon: Icon::Mouse,
    accent: 0xe9e4d8,
    description: || t!("endorfy.summary"),
    devices: &[DeviceKind::Mouse, DeviceKind::Keyboard, DeviceKind::Headset],
    detect: |scan| {
        recognise(scan.usb())
            .into_iter()
            .map(|(model, usb)| DetectedDevice {
                kind: model.kind(),
                name: model.name.into(),
                instance: Some(usb.id.clone()),
                shared_rgb: model.shape().is_some(),
            })
            .collect()
    },
    mount: |tab, _, cx| device_panel::mount(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(connected()))),
    artwork: &[],
    background: None,
    isolated: || false,
};

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    catalog::MODELS
        .iter()
        .filter(|m| !matches!(m.driver, Driver::RecognisedOnly(_)))
        .map(|m| UsbModel::new(m.vid, m.pid))
}

/// Modele do listy w `checked.md`. Kabel i odbiornik to jeden wpis.
pub fn catalogue() -> Vec<Listed> {
    let mut names = Vec::new();
    catalog::MODELS
        .iter()
        .filter(|model| {
            let new = !names.contains(&model.name);
            names.push(model.name);
            new
        })
        .map(|model| {
            let mut same = catalog::MODELS.iter().filter(|m| m.name == model.name);
            let supported = same.any(|m| !matches!(m.driver, Driver::RecognisedOnly(_)));
            Listed::unchecked(model.kind(), model.name, supported)
        })
        .collect()
}

type Found<'a> = (&'static Model, &'a UsbInstance);

/// Klawiatura podłączona kablem i jej odbiornik to jedno urządzenie. Zostaje kabel.
fn recognise(devices: &[UsbInstance]) -> Vec<Found<'_>> {
    let mut found: Vec<Found> = devices
        .iter()
        .filter_map(|usb| Some((Model::find(usb.vid, usb.pid)?, usb)))
        .collect();
    let cables: Vec<_> = found
        .iter()
        .filter(|(model, _)| model.link == Link::Cable)
        .map(|(model, _)| model.name)
        .collect();
    for name in cables {
        let receiver = found
            .iter()
            .position(|(model, _)| model.link == Link::Receiver && model.name == name);
        if let Some(index) = receiver {
            found.remove(index);
        }
    }
    found
}

impl Model {
    fn leds(&self) -> Option<evision::lights::Leds> {
        match self.driver {
            Driver::Evision(_, leds) => leds,
            _ => None,
        }
    }

    fn shape(&self) -> Option<Shape> {
        self.leds().map(evision::lights::Leds::shape)
    }

    /// Klawiatura ma baterię, jeśli któryś numer USB jej modelu to odbiornik.
    fn is_wireless(&self) -> bool {
        catalog::MODELS
            .iter()
            .any(|model| model.name == self.name && model.link == Link::Receiver)
    }

    fn connect(&self, usb: &UsbInstance) -> Option<Arc<dyn Connection>> {
        let usb = usb.clone();
        Some(match self.driver {
            Driver::Evision(series, _) => {
                let wireless = self.is_wireless();
                Arc::new(Keyboard {
                    series,
                    wireless,
                    usb,
                })
            }
            Driver::LivPlus => {
                let UsbInstance { vid, pid, id } = usb;
                let mouse = CompxMouse::new(&LIV_PLUS, vid, pid, id);
                Arc::new(mouse.with_layout(LIV_PLUS_LAYOUT))
            }
            Driver::MouseBattery(transport) => Arc::new(CompxBattery::new(transport, usb)),
            Driver::ViroBattery => Arc::new(viro::Viro(usb)),
            Driver::RecognisedOnly(_) => return None,
        })
    }
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let mut found = recognise(scan.usb()).into_iter();
    let (model, usb) = found.find(|(_, usb)| usb.id == instance)?;
    let leds = model.leds()?;
    let port = evision::PLACE.open(usb).ok()?;
    Some(DirectLights {
        element: model.kind().art(),
        shape: leds.shape(),
        output: Box::new(Live::new(port, leds)),
    })
}

fn connected() -> Vec<Device> {
    recognise(HardwareSnapshot::default().usb())
        .into_iter()
        .map(|(model, usb)| Device {
            kind: model.kind(),
            name: model.name.into(),
            instance: usb.id.clone(),
            connection: model.connect(usb),
            lights: model.shape().map(Into::into),
            note: String::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn usb(vid: u16, pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid,
            pid,
            id: id.into(),
        }
    }

    #[test]
    fn a_charging_keyboard_and_its_receiver_are_one_device() {
        let devices = [
            usb(0x3738, 0x00c5, "receiver"),
            usb(0x3738, 0x00c4, "cable"),
        ];
        let found = recognise(&devices);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.id, "cable");
        assert!(found[0].0.is_wireless());
        assert_eq!(recognise(&devices[..1])[0].1.id, "receiver");
        let wired = Model::find(0x3738, 0x00ca).unwrap();
        assert!(!wired.is_wireless());
    }

    #[test]
    fn other_vendors_and_unknown_numbers_are_left_alone() {
        // Apple używa tego numeru, a jedno zgłoszenie podaje go dla klawiatury Endorfy.
        assert!(recognise(&[usb(0x05ac, 0x024f, "a"), usb(0x3738, 0xffff, "b")]).is_empty());
    }

    #[test]
    fn every_number_appears_once() {
        let mut seen = HashSet::new();
        for model in catalog::MODELS {
            assert!(seen.insert((model.vid, model.pid)), "{:04x}", model.pid);
        }
    }

    #[test]
    fn only_models_without_a_known_protocol_have_no_connection() {
        for model in catalog::MODELS {
            let recognised = matches!(model.driver, Driver::RecognisedOnly(_));
            let connection = model.connect(&usb(model.vid, model.pid, "a"));
            assert_eq!(connection.is_none(), recognised, "{}", model.name);
        }
    }
}
