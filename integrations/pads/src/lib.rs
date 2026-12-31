//! PadNGine: kontrolery do gier. Bateria, test przycisków i gałek, wibracje,
//! światła i kalibracja, o ile pozwala na to model i połączenie.

mod art;
mod catalog;
mod protocols;

use std::sync::Arc;

use catalog::{MODELS, Model, Motors, Protocol};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
    device::Connection,
    gamepad::Motor,
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};
use protocols::{nintendo::Nintendo, radio::Radio, sony::Sony, steam::Steam, xinput};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "pads",
    name: "PadNGine",
    vendor: "Sony, Xbox, Nintendo, Valve, 8BitDo, Flydigi, GameSir, BEITONG, ASUS ROG, BIGBIG WON, LeadJoy, NVIDIA SHIELD",
    icon: Icon::Gamepad,
    accent: 0xff9ecb,
    description: || t!("pad.summary"),
    devices: &[DeviceKind::Gamepad],
    detect: |scan| {
        recognise(scan.usb_descriptions(), scan.bluetooth())
            .iter()
            .map(Recognised::detected)
            .collect()
    },
    controls: Some(|_| connected()),
    mount: |tab, _, cx| device_panel::mount(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: None,
    input_profiles: false,
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(connected()))),
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

/// Pady, z którymi program rozmawia sam. Xbox obsługuje system, więc na
/// Linuksie nie potrzebuje reguły dostępu.
pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    let own = MODELS
        .iter()
        .filter(|model| !matches!(model.protocol, Protocol::Xbox(_)));
    own.map(|model| ngine_ui::catalogue::UsbModel::new(model.vid, model.pid))
}

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    MODELS
        .iter()
        .map(|model| {
            Listed::unchecked(DeviceKind::Gamepad, model.name, true).usb(model.vid, model.pid)
        })
        .collect()
}

struct Recognised<'a> {
    model: &'static Model,
    usb: &'a UsbInstance,
    is_bluetooth: bool,
    /// Żaden inny podłączony pad nie korzysta z XInput.
    is_only: bool,
}

fn recognise<'a>(
    usb: &'a [UsbDescription],
    bluetooth: &'a [UsbDescription],
) -> Vec<Recognised<'a>> {
    let all = usb.iter().map(|device| (device, false));
    let all = all.chain(bluetooth.iter().map(|device| (device, true)));
    let mut found: Vec<_> = all
        .filter_map(|(device, is_bluetooth)| {
            let UsbInstance { vid, pid, .. } = device.usb;
            Some(Recognised {
                model: Model::find(vid, pid, is_bluetooth)?,
                usb: &device.usb,
                is_bluetooth,
                is_only: false,
            })
        })
        .collect();
    let common = |device: &&mut Recognised| device.model.uses_xinput();
    if let [only] = found
        .iter_mut()
        .filter(common)
        .collect::<Vec<_>>()
        .as_mut_slice()
    {
        only.is_only = true;
    }
    found
}

impl Recognised<'_> {
    fn system_pad(&self, motors: Motors) -> xinput::Pad {
        xinput::Pad {
            model: (self.model.vid, self.model.pid),
            is_only: self.is_only,
            motors: match motors {
                Motors::None => &[],
                Motors::Two => &[Motor::Strong, Motor::Weak],
                Motors::Four => &[
                    Motor::Strong,
                    Motor::Weak,
                    Motor::LeftTrigger,
                    Motor::RightTrigger,
                ],
            },
        }
    }

    fn connect(&self) -> Option<Arc<dyn Connection>> {
        let usb = self.usb.clone();
        let is_bluetooth = self.is_bluetooth;
        Some(match self.model.protocol {
            Protocol::Sony(kind) => Arc::new(Sony {
                kind,
                usb,
                is_bluetooth,
            }),
            Protocol::Nintendo(kind) => Arc::new(Nintendo {
                kind,
                usb,
                is_bluetooth,
            }),
            Protocol::Steam(kind) => Arc::new(Steam { kind, usb }),
            Protocol::Radio(brand) => {
                let has_view = cfg!(windows) && self.model.uses_xinput();
                let pad = has_view.then(|| self.system_pad(Motors::Two));
                Arc::new(Radio::new(brand, usb, pad))
            }
            Protocol::Xbox(_) if !cfg!(windows) => return None,
            Protocol::Xbox(motors) => Arc::new(xinput::Xbox {
                pad: self.system_pad(motors),
                usb,
                is_bluetooth,
            }),
        })
    }

    fn detected(&self) -> DetectedDevice {
        DetectedDevice {
            kind: DeviceKind::Gamepad,
            name: self.model.name.into(),
            instance: Some(self.usb.id.clone()),
            shared_rgb: false,
        }
    }

    fn device(&self) -> Device {
        Device {
            lights: None,
            note: String::new(),
            kind: DeviceKind::Gamepad,
            name: self.model.name.into(),
            instance: self.usb.id.clone(),
            connection: self.connect(),
        }
    }
}

fn connected() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    recognise(scan.usb_descriptions(), scan.bluetooth())
        .iter()
        .map(Recognised::device)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::Link;
    use std::collections::HashSet;

    fn device(vid: u16, pid: u16, id: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid,
                pid,
                id: id.into(),
            },
            product: String::new(),
            serial: String::new(),
        }
    }

    #[test]
    fn every_number_appears_once_and_has_a_picture() {
        let mut seen = HashSet::new();
        for model in MODELS {
            assert!(seen.insert((model.vid, model.pid)), "{}", model.name);
            assert!(!model.links.is_empty());
            let art = ngine_ui::artwork::find(art::ALL, DeviceKind::Gamepad, model.name);
            assert!(art.is_some(), "{}", model.name);
        }
    }

    #[test]
    fn the_same_number_is_told_apart_by_the_connection() {
        let pads = [device(0x054c, 0x0ce6, "a")];
        assert!(!recognise(&pads, &[])[0].is_bluetooth);
        assert!(recognise(&[], &pads)[0].is_bluetooth);
        // Ten numer Xbox istnieje tylko w Bluetooth, a tamten tylko na kablu.
        assert!(recognise(&[device(0x045e, 0x0b13, "a")], &[]).is_empty());
        assert!(recognise(&[], &[device(0x045e, 0x0b12, "a")]).is_empty());
    }

    /// Po tej końcówce hub poznaje odbiornik i chowa go, gdy pad ma kabel.
    #[test]
    fn a_receiver_is_named_after_the_pad_on_a_cable() {
        for receiver in MODELS
            .iter()
            .filter(|model| model.links == [Link::Receiver])
        {
            let (name, link) = ngine_core::layout::split_link(receiver.name);
            let mut others = MODELS.iter().filter(|model| model.links != receiver.links);
            let has_cable = others.any(|model| model.name == name);
            assert_eq!(link.is_some(), has_cable, "{}", receiver.name);
        }
    }

    #[test]
    fn a_lone_system_pad_is_known_even_when_others_speak_for_themselves() {
        let xbox = device(0x045e, 0x0b12, "xbox");
        let sony = device(0x054c, 0x0ce6, "sony");
        let flydigi = device(0x37d7, 0x2501, "flydigi");
        let alone = [xbox.clone(), sony];
        let found = recognise(&alone, &[]);
        assert_eq!([found[0].is_only, found[1].is_only], [true, false]);
        let two = [xbox, flydigi];
        assert!(recognise(&two, &[]).iter().all(|pad| !pad.is_only));
    }

    #[test]
    fn every_supported_pad_has_a_connection_on_windows() {
        for model in MODELS {
            let pads = [device(model.vid, model.pid, "a")];
            let is_bluetooth = model.links == [Link::Bluetooth];
            let found = match is_bluetooth {
                true => recognise(&[], &pads),
                false => recognise(&pads, &[]),
            };
            let has_connection = found[0].connect().is_some();
            let needs_windows = matches!(model.protocol, Protocol::Xbox(_));
            assert_eq!(has_connection, cfg!(windows) || !needs_windows);
        }
    }
}
