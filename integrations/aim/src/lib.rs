//! AimNGine: wspólne sterowniki myszy wielu producentów i bateria słuchawek
//! bez własnej integracji. Ustawienia trafiają do pamięci urządzenia.

mod art;
mod catalog;
mod protocols;

use std::sync::Arc;

use catalog::{Link, Model, Protocol};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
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
    Family, endgame::Endgame, glorious, lamzu::Lamzu, polling::Polling, sonix::Sonix,
    telemetry::Status, wireless::Wireless4k,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "aim",
    name: "AimNGine",
    vendor: "Lamzu, Pulsar, Endgame Gear, Glorious, VXE, Zaopin, Scyrox, Attack Shark, Hator, LunaFury, CRDRAKO, Vancer, Unius, AJAZZ, Lingbao, Xinmeng, Redragon, 8BitDo, A4Tech, HECATE, Delux, MCHOSE, Hitscan, ATK, Rapoo, Darmoshark, Ninjutso, Incott, VAXEE, Angry Miao, VGN, Fantech, G-Wolves, Keychron, Finalmouse, WLMouse, ZOWIE, Machenike, AULA, Sprime, Audeze, AKG, JBL, Skullcandy, Alienware, Jabra, Poly, EPOS, Fractal Design, MOONDROP, FIFINE, Sony, Lenovo, CHERRY",
    icon: Icon::Mouse,
    accent: 0xb6e35a,
    description: || t!("aim.summary"),
    devices: &[DeviceKind::Mouse, DeviceKind::Headset, DeviceKind::Keyboard],
    detect: |scan| {
        let found = recognise(scan.usb_descriptions());
        ngine_core::dpi_shift::register(
            INTEGRATION.id,
            found.iter().filter_map(|m| {
                if !matches!(m.model.protocol, Protocol::R36) {
                    return None;
                }
                let source = ngine_core::dpi_shift::Source::live(132..=11264, m.connect()?);
                Some((m.device.usb.id.clone(), source))
            }),
        );
        found.iter().map(Recognised::detected).collect()
    },
    controls: Some(|_| connected()),
    mount: |tab, _, cx| device_panel::mount(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: None,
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

    catalog::models()
        .filter(|m| !matches!(m.protocol, Protocol::RecognisedOnly))
        .map(|m| {
            let usb = UsbModel::new(m.vid, m.pid);
            match m.only_if_named {
                Some(word) => usb.matching(Qualifier::ProductContains(word)),
                None => usb,
            }
        })
}

/// Modele do listy w `checked.md`. Każda droga łączności ma osobną ocenę.
pub fn catalogue() -> Vec<Listed> {
    catalog::models()
        .map(|model| {
            let supported = !matches!(model.protocol, Protocol::RecognisedOnly);
            Listed::unchecked(model.kind, model.name, supported).usb(model.vid, model.pid)
        })
        .collect()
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
        .map(|device| device.model.name)
        .collect();
    for name in cables {
        let receiver = found
            .iter()
            .position(|device| device.model.link == Link::Receiver && device.model.name == name);
        if let Some(index) = receiver {
            found.remove(index);
        }
    }
    found
}

impl<'a> Recognised<'a> {
    fn new(device: &'a UsbDescription) -> Option<Self> {
        let UsbInstance { vid, pid, .. } = device.usb;
        let model = Model::find(vid, pid, &device.product)?;
        Some(Self { model, device })
    }

    fn connect(&self) -> Option<Arc<dyn Connection>> {
        let radio = self.model.link == Link::Receiver;
        Some(match self.model.protocol {
            Protocol::Compx(models, layout) => {
                let UsbInstance { vid, pid, id } = self.device.usb.clone();
                Arc::new(CompxMouse::new(models, vid, pid, id).with_layout(*layout))
            }
            Protocol::Lamzu(lowest, highest, highest_dpi) => {
                let rates = (lowest, highest);
                self.connection(Lamzu {
                    rates,
                    highest_dpi,
                    usb: (self.model.vid, self.model.pid),
                })
            }
            Protocol::Endgame(sensor) => self.connection(Endgame(sensor)),
            Protocol::Ot => self.connection(protocols::ot::Ot(self.model.pid)),
            Protocol::Sonix(link, highest_rate) => self.connection(Sonix { link, highest_rate }),
            Protocol::PulsarPro => self.connection(protocols::pro::Pulsar {
                radio: self.model.link == Link::Receiver,
            }),
            Protocol::Wireless4k => self.connection(Wireless4k(self.model.pid)),
            Protocol::Glorious(firmware) => self.connection(glorious::Wired { firmware }),
            Protocol::R36 => self.connection(protocols::bloody::R36),
            Protocol::Retro => self.connection(protocols::retro::Retro),
            Protocol::Holtek => self.connection(protocols::holtek::Holtek(self.model.pid)),
            Protocol::Hecate => {
                self.connection(protocols::hecate::Hecate(self.model.link == Link::Receiver))
            }
            Protocol::Sora => self.polling(Status::Sora(radio)),
            Protocol::Incott => self.polling(Status::Incott(radio)),
            Protocol::Report8Battery => Arc::new(ngine_core::protocols::compx::CompxBattery::new(
                ngine_core::protocols::compx::Transport::Output,
                self.device.usb.clone(),
            )),
            Protocol::Infinity => self.connection(protocols::gearhub::Infinity(self.model.pid)),
            Protocol::Finalmouse => self.connection(Status::Finalmouse(self.model.pid != 0x0100)),
            Protocol::WlMouse => self.polling(Status::WlMouse),
            Protocol::Keychron => self.polling(Status::Keychron(self.model.pid)),
            Protocol::Vaxee => self.connection(protocols::vaxee::E1 { radio }),
            Protocol::VaxeeBattery => self.connection(protocols::vaxee::Basic),
            Protocol::Rapoo => self.polling(Status::Rapoo(self.model.pid)),
            Protocol::M5 => self.polling(Status::M5),
            Protocol::Redragon => self.polling(Status::Redragon(self.model.pid)),
            Protocol::Delux => self.polling(Status::Delux(radio)),
            Protocol::Beken => self.connection(Status::Beken),
            Protocol::Mirage => self.polling(Status::Mirage(radio)),
            Protocol::Gear => self.connection(protocols::gearhub::Gear(self.model.pid)),
            Protocol::ModelI => self.connection(protocols::model_i::ModelI),
            Protocol::GloriousRadio => {
                self.connection(protocols::radio::Glorious::new(self.model.pid))
            }
            Protocol::Headset(headset) => self.connection(headset),
            Protocol::Keyboard(keyboard) => self.connection(keyboard),
            Protocol::MouseBattery(mouse) => self.connection(mouse),
            Protocol::RecognisedOnly => return None,
        })
    }

    fn polling(&self, status: Status) -> Arc<dyn Connection> {
        self.connection(Polling::new(status))
    }

    fn connection<F: Family>(&self, family: F) -> Arc<dyn Connection> {
        Arc::new(protocols::Device {
            family,
            usb: self.device.usb.clone(),
            is_shared: self.model.is_shared_receiver(),
        })
    }

    fn detected(&self) -> DetectedDevice {
        DetectedDevice {
            kind: self.model.kind,
            name: self.model.name.into(),
            instance: Some(self.device.usb.id.clone()),
            shared_rgb: false,
        }
    }

    fn device(&self) -> Device {
        Device {
            lights: None,
            note: String::new(),
            kind: self.model.kind,
            name: self.model.name.into(),
            instance: self.device.usb.id.clone(),
            connection: self.connect(),
        }
    }
}

fn connected() -> Vec<Device> {
    recognise(HardwareSnapshot::default().usb_descriptions())
        .iter()
        .map(Recognised::device)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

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

    fn names(devices: &[UsbDescription]) -> Vec<&str> {
        let found = recognise(devices);
        found.iter().map(|device| device.model.name).collect()
    }

    #[test]
    fn a_number_shared_with_other_brands_needs_the_product_name() {
        for pid in [0xfa7b, 0xfa7c] {
            assert!(names(&[usb(0x25a7, pid, "2.4G Receiver", "a")]).is_empty());
            let lamzu = [usb(0x25a7, pid, "LAMZU ATLANTIS", "a")];
            assert_eq!(names(&lamzu), ["Lamzu Atlantis"]);
            assert!(recognise(&lamzu)[0].connect().is_some());
            // Nazwa wybiera sterownik. Przy otwarciu obowiązuje dodatkowo CID:MID.
            let pulsar = [usb(0x25a7, pid, "Pulsar X2 Wireless", "a")];
            assert_eq!(names(&pulsar), ["Pulsar X2 Wireless"]);
            assert!(recognise(&pulsar)[0].connect().is_some());
        }
    }

    #[test]
    fn mice_of_other_brands_and_update_modes_are_left_alone() {
        let strangers = [
            // CRDRAKO, Attack Shark i Vancer pod wspólnym numerem producenta.
            (0x373e, 0x006a),
            (0x373e, 0x0046),
            (0x373e, 0x0066),
            // Tryby aktualizacji Lamzu.
            (0x37b0, 0x0002),
            (0x37b0, 0x0004),
            (0x37b0, 0x0008),
            (0x37b0, 0x000a),
            // Scyrox i Dark Project.
            (0x3554, 0xf517),
            (0x3554, 0xf53d),
        ];
        for (vid, pid) in strangers {
            assert!(names(&[usb(vid, pid, "Mouse", "a")]).is_empty(), "{pid:x}");
        }
    }

    #[test]
    fn compx_names_are_disjoint_on_shared_numbers() {
        for pid in [0xf515, 0xf517] {
            let devices = [
                usb(0x3554, pid, "Scyrox V8S", "s"),
                usb(0x3554, pid, "Attack Shark RS3 Ultra", "a"),
            ];
            assert_eq!(names(&devices), ["Scyrox V8S", "Attack Shark RS3 Ultra"]);
        }
    }

    #[test]
    fn a_charging_mouse_and_its_receiver_are_one_device() {
        let devices = [
            usb(0x37b0, 0x0010, "LAMZU INCA 8K Receiver", "receiver"),
            usb(0x37b0, 0x0009, "LAMZU INCA 8K", "cable"),
        ];
        let found = recognise(&devices);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].device.usb.id, "cable");
        assert_eq!(names(&devices[..1]), ["Lamzu Inca 8K"]);
    }

    #[test]
    fn only_devices_without_a_known_protocol_have_no_connection() {
        for model in catalog::models() {
            let product = model.only_if_named.unwrap_or_default();
            let devices = [usb(model.vid, model.pid, product, "a")];
            let found = recognise(&devices);
            assert_eq!(found[0].model.name, model.name);
            let recognised = matches!(model.protocol, Protocol::RecognisedOnly);
            assert_eq!(found[0].connect().is_none(), recognised, "{}", model.name);
        }
    }

    #[test]
    fn every_number_appears_once() {
        let mut seen = HashSet::new();
        for model in catalog::models() {
            let key = (model.vid, model.pid, model.only_if_named);
            assert!(seen.insert(key), "{:04x}:{:04x}", model.vid, model.pid);
        }
    }

    #[test]
    fn one_answer_points_to_one_model() {
        for model in catalog::models() {
            let Protocol::Compx(models, _) = model.protocol else {
                continue;
            };
            let mut seen = HashSet::new();
            for mid in models.iter().flat_map(|model| model.mids) {
                assert!(seen.insert(mid), "{} {mid:02x}", model.name);
            }
        }
    }

    #[test]
    fn a_shared_receiver_is_known_by_its_mouse_or_not_at_all() {
        use ngine_core::device::{Identity, Origin, Settings, Storage};
        let shared = catalog::models().filter(|model| model.is_shared_receiver());
        let mut silent = Vec::new();
        for model in shared {
            match model.protocol {
                Protocol::Compx(_, layout) => assert!(layout.greeting, "{}", model.name),
                Protocol::Sonix(protocols::sonix::Link::SharedReceiver(_), _) => {}
                // Tożsamość z 0x0e jest wymagana ponownie przed zapisem.
                Protocol::Wireless4k | Protocol::Gear | Protocol::Beken | Protocol::Redragon => {}
                Protocol::Lamzu(..) if model.vid == 0x3770 => {}
                // Model stoi w odpowiedzi. Nieznany zostaje bez nazwy.
                Protocol::MouseBattery(protocols::mice::MouseBattery::Mchose) => {}
                _ => silent.push(model.name),
            }
        }
        silent.dedup();
        let expected = [
            "Lamzu Maya M, Thorn V2",
            "MCHOSE A7 V3, A5 V3, K7 V2",
            "VXE R1 NK, ATK NearLink",
            "Darmoshark N5, M3S Pro",
        ];
        assert_eq!(silent, expected);

        let device = |is_shared| protocols::Device {
            family: protocols::battery::Pro,
            usb: usb(1, 1, "", "a").usb,
            is_shared,
        };
        let settings = Settings::new(Storage::Device, Origin::Device);
        assert_eq!(device(false).mark(settings.clone()), settings);
        let marked = device(true).mark(settings.clone());
        assert_eq!(marked.identity, Identity::Unknown);
        let mut named = settings;
        named.identity = Identity::Own("3409".into());
        assert_eq!(device(true).mark(named.clone()), named);
    }
}
