//! GeneNGine: sprzęt Genesis. Thor 230 korzysta wyłącznie z ramek ulotnych.

mod art;
mod catalog;
mod protocols;
mod thor230;

use std::sync::Arc;

use catalog::{Link, Model, Owner, Protocol, ZIRCON_XIII};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
    badge::Badge,
    device::Connection,
    protocols::compx::CompxMouse,
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};
use protocols::{
    Family,
    battery::{Percent, Voltage},
    thor300::{Thor300, Thor303},
    thor404::Thor404,
    xenon200::Xenon200,
    xenon770::Xenon770,
    zircon500::Zircon500,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "genesis",
    name: "GeneNGine",
    vendor: "Genesis",
    icon: Icon::Mouse,
    accent: Badge::Gene.accent(),
    description: || t!("genesis.summary"),
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Headset,
        DeviceKind::Microphone,
    ],
    detect: |scan| {
        recognise(scan.usb_descriptions())
            .iter()
            .map(Recognised::detected)
            .collect()
    },
    controls: Some(|_| connected()),
    mount: |tab, _, cx| device_panel::mount(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: Some(ngine_ui::RgbSupport::Direct(thor230::open)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(connected()))),
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::{Qualifier, UsbModel};

    catalog::MODELS
        .iter()
        .filter(|m| m.protocol != Protocol::RecognisedOnly)
        .map(|m| {
            let usb = UsbModel::new(m.vid, m.pid);
            if matches!((m.vid, m.pid), (0x25a7, 0xfa7b | 0xfa7c)) {
                return usb.matching(Qualifier::ProductContains("zircon"));
            }
            match m.owner {
                Owner::SharedByName(word) => usb.matching(Qualifier::ProductContains(word)),
                _ => usb,
            }
        })
}

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let named = |model: &Model| {
        let has_settings = model.protocol != Protocol::RecognisedOnly;
        let name = format!("Genesis {}", model.name?);
        Some(Listed::unchecked(model.kind, name, has_settings).usb(model.vid, model.pid))
    };
    catalog::MODELS.iter().filter_map(named).collect()
}

struct Recognised<'a> {
    model: &'static Model,
    device: &'a UsbDescription,
}

/// Mysz podłączona kablem i jej odbiornik to jedno urządzenie. Zostaje kabel.
fn recognise(devices: &[UsbDescription]) -> Vec<Recognised<'_>> {
    let mut found: Vec<_> = devices.iter().filter_map(Recognised::new).collect();
    let cables: Vec<_> = found
        .iter()
        .filter(|device| device.model.link == Link::Cable)
        .filter_map(|device| device.model.name)
        .collect();
    for name in cables {
        let receiver = found.iter().position(|device| {
            device.model.link == Link::Receiver && device.model.name == Some(name)
        });
        if let Some(index) = receiver {
            found.remove(index);
        }
    }
    found
}

impl<'a> Recognised<'a> {
    fn new(device: &'a UsbDescription) -> Option<Self> {
        let model = Model::find(device.usb.vid, device.usb.pid)?;
        let found = Self { model, device };
        // Numer bez znanego protokołu i bez nazwy Genesis o niczym nie świadczy.
        let stranger = matches!(model.owner, Owner::SharedByName(_))
            && model.protocol == Protocol::RecognisedOnly
            && !found.is_named();
        (!stranger).then_some(found)
    }

    /// Czy sama nazwa produktu USB wskazuje ten model.
    fn is_named(&self) -> bool {
        match self.model.owner {
            Owner::Genesis => true,
            Owner::Shared => false,
            Owner::SharedByName(text) => self.device.product.to_lowercase().contains(text),
        }
    }

    /// Przy wspólnym numerze USB nie obiecujemy modelu.
    fn name(&self) -> String {
        let product = self.device.product.trim();
        match self.model.name {
            None if product.is_empty() => "Genesis".into(),
            None => product.into(),
            Some(name) if self.is_named() => format!("Genesis {name}"),
            Some(name) => self.device.possibly(&format!("Genesis {name}")),
        }
    }

    fn connect(&self) -> Option<Arc<dyn Connection>> {
        if matches!(self.model.owner, Owner::SharedByName(_)) && !self.is_named() {
            return None;
        }
        let usb = self.device.usb.clone();
        Some(match self.model.protocol {
            Protocol::ZirconXiii => {
                let UsbInstance { vid, pid, id } = usb;
                Arc::new(CompxMouse::new(ZIRCON_XIII, vid, pid, id))
            }
            Protocol::Zircon500 => connection(Zircon500, usb),
            Protocol::Xenon770 => connection(Xenon770, usb),
            Protocol::Xenon200 => connection(Xenon200, usb),
            Protocol::Thor300 => connection(Thor300, usb),
            Protocol::Thor303 => connection(Thor303, usb),
            Protocol::Thor404 => connection(Thor404, usb),
            Protocol::BatteryVoltage => connection(Voltage, usb),
            Protocol::BatteryPercent => connection(Percent, usb),
            Protocol::Thor230 | Protocol::RecognisedOnly => return None,
        })
    }

    fn detected(&self) -> DetectedDevice {
        DetectedDevice {
            kind: self.model.kind,
            name: self.name(),
            instance: Some(self.device.usb.id.clone()),
            shared_rgb: self.model.protocol == Protocol::Thor230,
        }
    }
}

fn connection<F: Family>(family: F, usb: UsbInstance) -> Arc<dyn Connection> {
    Arc::new(protocols::Device { family, usb })
}

fn connected() -> Vec<Device> {
    recognise(HardwareSnapshot::default().usb_descriptions())
        .iter()
        .map(|found| Device {
            lights: (found.model.protocol == Protocol::Thor230).then(|| thor230::shape().into()),
            note: if found.model.protocol == Protocol::Thor230 {
                t!("genesis.thor230").into()
            } else {
                String::new()
            },
            kind: found.model.kind,
            name: found.name(),
            instance: found.device.usb.id.clone(),
            connection: found.connect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(vid: u16, pid: u16, product: &str, id: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid,
                pid,
                id: id.into(),
            },
            product: product.into(),
            serial: String::new(),
        }
    }

    fn names(devices: &[UsbDescription]) -> Vec<String> {
        recognise(devices).iter().map(Recognised::name).collect()
    }

    #[test]
    fn catalogue_status_follows_the_connection_of_each_usb_variant() {
        use ngine_ui::catalogue::Support;
        for row in catalogue() {
            let (vid, pid) = row.usb.expect("missing Genesis USB variant");
            let devices = [usb(vid, pid, &row.name, "simulation")];
            let found = recognise(&devices);
            let [device] = found.as_slice() else {
                panic!("unknown or ambiguous {vid:04x}:{pid:04x}");
            };
            assert_eq!(device.model.kind, row.kind);
            let settings_or_battery = device.connect().is_some();
            let lights = device.detected().shared_rgb
                && (vid, pid) == (0x331a, 0x5020)
                && matches!(INTEGRATION.rgb, Some(ngine_ui::RgbSupport::Direct(_)))
                && !thor230::shape().spots().is_empty();
            assert_eq!(
                row.support != Support::Recognised,
                settings_or_battery || lights,
                "{} {vid:04x}:{pid:04x}",
                row.name
            );
        }
    }

    #[test]
    fn a_charging_mouse_and_its_receiver_are_one_device() {
        let pairs = [
            ((0x25a7, 0xfa7b), (0x25a7, 0xfa7c)),
            ((0x248a, 0x5b2e), (0x248a, 0x5b2f)),
            ((0x331a, 0x5031), (0x331a, 0x502e)),
            ((0x331a, 0x5032), (0x331a, 0x503f)),
        ];
        for (cable, receiver) in pairs {
            let devices = [
                usb(receiver.0, receiver.1, "Receiver", "receiver"),
                usb(cable.0, cable.1, "Mouse", "cable"),
            ];
            let found = recognise(&devices);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].device.usb.id, "cable");
            assert_eq!(recognise(&devices[..1]).len(), 1);
        }
    }

    #[test]
    fn two_mice_of_one_model_stay_separate() {
        let cable = |id| usb(0x331a, 0x5032, "Mouse", id);
        let receiver = |id| usb(0x331a, 0x503f, "Receiver", id);
        let devices = [cable("a"), receiver("b"), receiver("c")];
        let ids: Vec<_> = recognise(&devices)
            .iter()
            .map(|found| found.device.usb.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "c"]);
        assert_eq!(recognise(&[cable("a"), cable("b")]).len(), 2);
    }

    #[test]
    fn shared_usb_numbers_never_promise_a_model() {
        let devices = [
            usb(0x25a7, 0xfa7c, "2.4G Receiver", "a"),
            usb(0x331a, 0x500e, "USB Keyboard", "b"),
            usb(0x331a, 0x5001, "USB Gaming Mouse", "c"),
        ];
        assert_eq!(
            names(&devices),
            [
                "2.4G Receiver (Genesis Zircon XIII?)",
                "Genesis Thor 303 TKL",
                "USB Gaming Mouse",
            ]
        );
    }

    #[test]
    fn thor_300_is_connected_only_when_it_gives_its_name() {
        // Tak samo przedstawia się klawiatura innej marki z tym numerem.
        let unnamed = [usb(0x258a, 0x0090, "Mechanical Keyboard", "a")];
        let found = recognise(&unnamed);
        assert_eq!(
            found[0].name(),
            "Mechanical Keyboard (Genesis Thor 300 RGB?)"
        );
        assert!(found[0].connect().is_none());
        let named = [usb(0x258a, 0x0090, "GENESIS THOR 300 RGB", "a")];
        assert!(recognise(&named)[0].connect().is_some());
    }

    #[test]
    fn a_borrowed_audio_number_needs_the_product_name() {
        assert!(names(&[usb(0x28f8, 0x0001, "USB Audio", "a")]).is_empty());
        let headset = [usb(0x28f8, 0x0001, "Genesis HX88", "a")];
        assert_eq!(names(&headset), ["Genesis HX88"]);
    }

    #[test]
    fn thor_230_live_frames_are_separate_from_persistent_settings_and_lite() {
        let scan = [usb(0x331a, 0x5020, "", "a"), usb(0x331a, 0x501f, "", "b")];
        let devices = recognise(&scan);
        assert!(devices[0].detected().shared_rgb);
        assert!(devices[0].connect().is_none());
        assert!(!devices[1].detected().shared_rgb);
    }

    #[test]
    fn models_without_a_known_protocol_are_never_connected() {
        for pid in [0x501f, 0x5018, 0x500d, 0x5035, 0x5006, 0x5031, 0x5025] {
            let devices = [usb(0x331a, pid, "", "a")];
            assert!(recognise(&devices)[0].connect().is_none(), "{pid:04x}");
        }
        for (vid, pid) in [(0x30fa, 0x2350), (0x258a, 0x001f)] {
            let devices = [usb(vid, pid, "", "a")];
            assert!(recognise(&devices)[0].connect().is_none(), "{pid:04x}");
        }
    }
}
