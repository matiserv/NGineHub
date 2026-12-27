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
    lights::{Output, Shape},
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
    nxp, open,
    void::Void,
};

pub const INTEGRATION: Integration = Integration {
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
        present(scan.usb())
            .map(|(model, usb)| DetectedDevice {
                kind: model.kind(),
                name: model.title(),
                instance: Some(usb.id.clone()),
                // Wspólne RGB włącza się samo dla nowych urządzeń, więc nie
                // może nikomu zabrać przycisków.
                shared_rgb: model.shape().is_some() && model.side_effect().is_none(),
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
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    catalog::MODELS
        .iter()
        .map(|model| {
            let recognised = matches!(model.driver, Driver::RecognisedOnly(_));
            Listed::unchecked(model.kind(), model.title(), !recognised)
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
    fn title(&self) -> String {
        format!("Corsair {}", self.name)
    }

    fn shape(&self) -> Option<Shape> {
        match self.driver {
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
            Driver::BragiMouse(_, Some(_)) | Driver::NxpMouse(_, Some(_)) => {
                Some(|| t!("corsair.lights.mouse"))
            }
            Driver::BragiKeyboard(Some(_)) | Driver::NxpLights(_, nxp::lights::Leds::K55) => {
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
            return Some(device(family, usb));
        }
        Some(match self.driver {
            Driver::Slipstream => device(Receiver { known: paired }, usb),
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
            Driver::BragiMouse(_, Some((leds, only)))
            | Driver::BragiKeyboard(Some((leds, only)))
            | Driver::BragiMousepad((leds, only)) => {
                let port = open(usb, bragi::PLACE, None)?;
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
            lights: self.shape().map(Into::into),
            note: self.side_effect().map_or("", |text| text()).into(),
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
    Some(DirectLights {
        element: model.kind().art(),
        shape: model.shape()?,
        output: model.output(usb).ok()?,
    })
}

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
    fn disputed_models_are_shown_but_nothing_talks_to_them() {
        for pid in [0x1b4b, 0x1bc6, 0x2b1b, 0x2b28, 0x0c10] {
            let device = model(pid).device(&usb(pid));
            assert!(device.connection.is_none(), "{}", device.name);
            assert!(device.lights.is_none(), "{}", device.name);
        }
    }

    #[test]
    fn everything_else_has_settings_or_lights() {
        for model in catalog::MODELS {
            let device = model.device(&usb(model.pid));
            let recognised = matches!(model.driver, Driver::RecognisedOnly(_));
            let useful = device.connection.is_some() || device.lights.is_some();
            assert_eq!(useful, !recognised, "{}", device.name);
        }
    }

    #[test]
    fn shared_rgb_never_takes_buttons_away_by_itself() {
        let found: Vec<_> = catalog::MODELS
            .iter()
            .map(|model| (model.title(), model.shape(), model.side_effect()))
            .filter(|(_, shape, effect)| shape.is_some() && effect.is_none())
            .map(|(name, ..)| name)
            .collect();
        assert_eq!(
            found,
            [
                "Corsair MM700 RGB",
                "Corsair MM700 RGB 3XL",
                "Corsair K65 LUX RGB",
                "Corsair K65 RGB RAPIDFIRE",
                "Corsair K70 LUX RGB",
                "Corsair STRAFE RGB",
                "Corsair MM800 RGB POLARIS",
                "Corsair ST100 RGB",
            ]
        );
        // Pozostałe światła mają opisany skutek uboczny.
        let harpoon = model(0x1b5e).device(&usb(0x1b5e));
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
