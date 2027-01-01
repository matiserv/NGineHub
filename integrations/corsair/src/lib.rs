//! CorsNGine: peryferia Corsaira. Rozmawia z nimi bez iCUE, a gdy iCUE
//! działa, niczego nie wysyła.

mod art;
mod catalog;
mod icue;
mod protocols;

use std::sync::Arc;

use catalog::{Driver, Model};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    badge::Badge,
    device::{Connection, Error},
    lights::{Output, Shape, argb},
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};
use protocols::{
    Family, bragi,
    bragi::{
        headset::Headset,
        peripheral::{Peripheral, Receiver, Role},
    },
    link, nxp, open,
    special::Kind,
    void::Void,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "corsair",
    name: "CorsNGine",
    vendor: "Corsair",
    icon: Icon::Mouse,
    accent: Badge::Cors.accent(),
    description: || t!("corsair.summary"),
    devices: &[
        DeviceKind::Mouse,
        DeviceKind::Keyboard,
        DeviceKind::Headset,
        DeviceKind::Mousepad,
        DeviceKind::Strip,
    ],
    detect: |scan| {
        link::retain_connected(scan.usb());
        ngine_core::dpi_shift::register(
            INTEGRATION.id,
            present(scan.usb()).filter_map(|(model, usb)| {
                let range = match model.driver {
                    Driver::Katar => 200..=10_000,
                    Driver::NxpMouse(Some(18_000), _) if matches!(usb.pid, 0x1b5c | 0x1b5d) => {
                        100..=18_000
                    }
                    _ => return None,
                };
                let source = ngine_core::dpi_shift::Source::live(range, model.connect(usb)?);
                Some((usb.id.clone(), source))
            }),
        );
        present(scan.usb())
            .map(|(model, usb)| {
                if link::is_lcd(usb.pid) {
                    link::register_screen(usb, &model.title());
                }
                DetectedDevice {
                    kind: model.kind(),
                    name: model.title(),
                    instance: Some(usb.id.clone()),
                    // Wspólne RGB włącza się samo dla nowych urządzeń, więc nie
                    // może nikomu zabrać przycisków.
                    shared_rgb: model.shared_rgb(usb),
                }
            })
            .collect()
    },
    controls: Some(|_| connected()),
    mount: |tab, _, cx| {
        device_panel::mount_with(
            &INTEGRATION,
            connected,
            tab,
            ngine_ui::extras::peripherals::editors("icue-link", "LINK", link::peripherals(), cx),
            cx,
        )
    },
    startup: None,
    rgb: Some(RgbSupport::Yielding(open_lights, icue::running)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(connected()))),
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    catalog::MODELS
        .iter()
        .map(|model| {
            // Connection constructors allocate the adapter only, never open HID.
            let usb = UsbInstance {
                vid: catalog::CORSAIR,
                pid: model.pid,
                id: String::new(),
            };
            let routed = matches!(model.driver, Driver::Node(_) | Driver::Link)
                || model.shape().is_some()
                || model.connect(&usb).is_some();
            Listed::unchecked(model.kind(), model.title(), routed).usb(usb.vid, usb.pid)
        })
        .collect()
}

fn present(devices: &[UsbInstance]) -> impl Iterator<Item = (&'static Model, &UsbInstance)> {
    devices
        .iter()
        .filter_map(|usb| Some((Model::find(usb.vid, usb.pid)?, usb)))
}

type Text = fn() -> &'static str;

impl Model {
    fn shared_rgb(&self, usb: &UsbInstance) -> bool {
        if self.geometry(usb).is_none() {
            return false;
        }
        ngine_ui::hardware::register_direct(&usb.id, open_lights);
        self.side_effect().is_none() && !matches!(self.driver, Driver::Link)
    }

    fn title(&self) -> String {
        format!("Corsair {}", self.name)
    }

    fn geometry(&self, usb: &UsbInstance) -> Option<Shape> {
        match self.driver {
            Driver::Node(node) => {
                argb::register(&usb.id, node.ports(&usb.id));
                Some(node.shape(&usb.id))
            }
            Driver::Link => {
                argb::register(&usb.id, link::ports(usb));
                Some(link::shape(usb))
            }
            _ => self.shape(),
        }
    }

    fn shape(&self) -> Option<Shape> {
        match self.driver {
            Driver::Special(kind) => kind.shape(self.pid),
            Driver::BragiMouse(_, Some((leds, _)))
            | Driver::BragiKeyboard(Some((leds, _)))
            | Driver::BragiMousepad((leds, _)) => Some(leds.shape()),
            Driver::NxpMouse(_, Some(leds))
            | Driver::NxpKeyboard(Some(leds))
            | Driver::NxpLights(_, leds) => Some(leds.shape()),
            _ => None,
        }
    }

    /// Co przestaje działać, dopóki program steruje światłami. Zwykłe klawisze
    /// i przyciski działają zawsze.
    fn side_effect(&self) -> Option<Text> {
        match self.driver {
            Driver::Special(Kind::Nightsword | Kind::Sabre3 | Kind::Receiver | Kind::DarkCore)
            | Driver::BragiMouse(_, Some(_))
            | Driver::NxpMouse(_, Some(_)) => Some(|| t!("corsair.lights.mouse")),
            Driver::Special(Kind::Clipper)
            | Driver::BragiKeyboard(Some(_))
            | Driver::NxpLights(_, nxp::lights::Leds::K55) => {
                Some(|| t!("corsair.lights.keyboard"))
            }
            _ => None,
        }
    }

    /// Ustawienia myszy i klawiatur Bragi. Reszta ma własne protokoły.
    fn peripheral(&self) -> Option<Peripheral> {
        let (role, notice): (_, Option<Text>) = match self.driver {
            Driver::BragiMouse(limits, None) => {
                (Role::Mouse(limits), Some(|| t!("corsair.notice.mouse")))
            }
            Driver::BragiMouse(limits, Some(_)) => (
                Role::Mouse(limits),
                Some(|| t!("corsair.notice.mouse_lights")),
            ),
            Driver::BragiKeyboard(_) => (Role::Keyboard, self.side_effect()),
            Driver::BragiMousepad(_) => (Role::Mousepad, None),
            _ => return None,
        };
        Some(Peripheral { role, notice })
    }

    fn connect(&self, usb: &UsbInstance) -> Option<Arc<dyn Connection>> {
        if let Some(family) = self.peripheral() {
            if self.pid == 0x1bc6 {
                return Some(device(bragi::verified::Optical(family), usb));
            }
            return Some(device(family, usb));
        }
        Some(match self.driver {
            Driver::Katar => device(bragi::verified::Katar(self.pid), usb),
            Driver::Special(Kind::Hs80) => return None,
            Driver::Special(kind) => device(kind.settings(usb), usb),
            Driver::Slipstream => device(Receiver { known: paired }, usb),
            Driver::Wireless(_) => match self.pid {
                0x1b62 | 0x2b07 => device(bragi::peripheral::KeyboardReceiver(self.pid), usb),
                0x1b50 => device(nxp::K63Receiver, usb),
                0x0a45 | 0x0a6a => device(bragi::headset::Probe(self.pid), usb),
                _ => return None,
            },
            Driver::Headset {
                sidetone,
                noise_cancelling,
            } => {
                let family = Headset {
                    sidetone,
                    noise_cancelling,
                };
                device(family, usb)
            }
            Driver::Void { wireless } => {
                let instance = usb.id.clone();
                device(Void { instance, wireless }, usb)
            }
            Driver::NxpMouse(highest_dpi, _) => {
                let notice = self.side_effect();
                let family = nxp::mouse::Mouse {
                    pid: self.pid,
                    highest_dpi,
                    notice,
                };
                device(family, usb)
            }
            Driver::NxpKeyboard(_) => device(nxp::Keyboard, usb),
            _ => return None,
        })
    }

    fn output(&self, usb: &UsbInstance) -> Result<Box<dyn Output>, Error> {
        match self.driver {
            Driver::Node(node) => node.output(usb),
            Driver::Special(kind) if kind.shape(self.pid).is_some() => kind.output(usb),
            Driver::BragiMouse(_, Some((leds, only)))
            | Driver::BragiKeyboard(Some((leds, only)))
            | Driver::BragiMousepad((leds, only)) => {
                let _turn = protocols::turn(&usb.id);
                let port = if self.pid == 0x1bc6 {
                    bragi::verified::optical_port(usb)?
                } else {
                    open(usb, bragi::PLACE, None)?
                };
                Ok(Box::new(bragi::lights::Live::new(
                    port, &usb.id, leds, only,
                )))
            }
            Driver::NxpMouse(_, Some(leds))
            | Driver::NxpKeyboard(Some(leds))
            | Driver::NxpLights(_, leds) => {
                let port = open(usb, nxp::PLACE, None)?;
                Ok(Box::new(nxp::lights::Live::new(port, &usb.id, leds)))
            }
            _ => Err(Error::Unavailable),
        }
    }

    fn device(&self, usb: &UsbInstance) -> Device {
        Device {
            kind: self.kind(),
            name: self.title(),
            instance: usb.id.clone(),
            connection: self.connect(usb),
            lights: self.geometry(usb).map(Into::into),
            note: match self.driver {
                Driver::Node(node) => node.note().into(),
                Driver::Link => link::note(usb),
                _ => self.side_effect().map_or("", |text| text()).into(),
            },
        }
    }
}

fn device<F: Family>(family: F, usb: &UsbInstance) -> Arc<dyn Connection> {
    let usb = usb.clone();
    Arc::new(protocols::Device { family, usb })
}

/// Mysz za odbiornikiem podaje numer, który miałaby po podłączeniu kablem.
/// Świateł przez odbiornik nie przejmujemy, więc zostaje sama uwaga o czułości.
fn paired(pid: u16) -> Option<(&'static str, Peripheral)> {
    let model = Model::find(catalog::CORSAIR, pid)?;
    let Driver::BragiMouse(limits, _) = model.driver else {
        return None;
    };
    let mouse = Peripheral {
        role: Role::Mouse(limits),
        notice: Some(|| t!("corsair.notice.mouse")),
    };
    Some((model.name, mouse))
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let (model, usb) = present(scan.usb()).find(|(_, usb)| usb.id == instance)?;
    if matches!(model.driver, Driver::Link) {
        return link::open_lights(usb).ok();
    }
    Some(DirectLights {
        element: model.kind().art(),
        shape: model.geometry(usb)?,
        output: model.output(usb).ok()?,
    })
}

pub use protocols::link::{screens_start, screens_stop};

fn connected() -> Vec<Device> {
    present(HardwareSnapshot::default().usb())
        .map(|(model, usb)| model.device(usb))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(pid: u16) -> UsbInstance {
        UsbInstance {
            vid: catalog::CORSAIR,
            pid,
            id: format!("{pid:032x}"),
        }
    }

    fn model(pid: u16) -> &'static Model {
        Model::find(catalog::CORSAIR, pid).unwrap()
    }

    #[test]
    fn original_k55_uses_three_rgb_zones_without_a_polling_rate_query() {
        let board = model(0x1b3d).device(&usb(0x1b3d));
        assert!(board.connection.is_none());
        let shape = board.lights.unwrap().shape;
        assert_eq!(shape.spots().len(), 3);
        for (hid, zone) in [(4, 0), (15, 1), (98, 2)] {
            let key = ngine_core::keys::KEYS
                .iter()
                .find(|k| k.hid == hid)
                .unwrap();
            assert_eq!(shape.spots_of(key), [zone]);
        }
    }

    #[test]
    #[ignore = "temporary RGB hardware test on one original K55, restores device control"]
    fn k55_hardware_three_colours() {
        use ngine_core::{config::Rgb, live::Frame};
        let devices = ngine_core::adapters::usb_instances();
        let k55 = devices
            .iter()
            .filter(|d| d.vid == catalog::CORSAIR && d.pid == 0x1b3d)
            .collect::<Vec<_>>();
        let [usb] = k55.as_slice() else {
            panic!("connect a single K55 RGB")
        };
        let mut output = model(0x1b3d).output(usb).unwrap();
        let frame = Frame {
            keys: vec![],
            zones: vec![Rgb(255, 0, 0), Rgb(0, 255, 0), Rgb(0, 0, 255)],
        };
        output.send(&frame).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(5));
        output.release().unwrap();
    }

    #[test]
    fn another_vendor_with_the_same_number_is_not_corsair() {
        assert!(Model::find(0x046d, 0x1b5e).is_none());
        assert!(Model::find(catalog::CORSAIR, 0x1b06).is_none());
    }

    #[test]
    fn wireless_variants_have_no_implicit_lighting() {
        for pid in [0x1b62, 0x2b07, 0x1b50, 0x0a45, 0x0a6a] {
            let device = model(pid).device(&usb(pid));
            assert!(device.connection.is_some(), "{}", device.name);
            assert!(device.lights.is_none(), "{}", device.name);
        }
    }

    #[test]
    fn everything_else_has_settings_or_lights() {
        for model in catalog::MODELS {
            let device = model.device(&usb(model.pid));
            let useful = device.connection.is_some() || device.lights.is_some();
            assert!(useful, "{}", device.name);
        }
    }

    #[test]
    fn shared_rgb_never_takes_buttons_away_by_itself() {
        let found: Vec<_> = catalog::MODELS
            .iter()
            .filter(|model| model.shared_rgb(&usb(model.pid)))
            .map(|model| model.title())
            .collect();
        assert_eq!(
            found,
            [
                "Corsair MM700 RGB",
                "Corsair MM700 RGB 3XL",
                "Corsair HS80 RGB USB",
                "Corsair K65 LUX RGB",
                "Corsair K65 RGB RAPIDFIRE",
                "Corsair K70 LUX RGB",
                "Corsair STRAFE RGB",
                "Corsair MM800 RGB POLARIS",
                "Corsair ST100 RGB",
                "Corsair Lighting Node CORE",
                "Corsair Lighting Node PRO",
                "Corsair Commander PRO",
                "Corsair Obsidian 1000D",
                "Corsair LS100",
                "Corsair SPEC OMEGA RGB",
                "Corsair LT100",
            ]
        );
        // Pozostałe światła mają opisany skutek uboczny.
        let harpoon = model(0x1b5e).device(&usb(0x1b5e));
        assert!(!model(link::HUB).shared_rgb(&usb(link::HUB)));
        assert!(harpoon.lights.is_some());
        assert_eq!(harpoon.note, t!("corsair.lights.mouse"));
    }

    #[test]
    fn a_receiver_knows_only_mice() {
        assert_eq!(paired(0x1b5e).unwrap().0, "HARPOON RGB Wireless");
        // Klawiatura, starsza mysz i model o spornym protokole.
        for pid in [0x1b6e, 0x1b5d, 0x1b4b] {
            assert!(paired(pid).is_none());
        }
    }
}
