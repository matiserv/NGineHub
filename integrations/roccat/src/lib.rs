//! RocNGine: urządzenia ROCCAT i Turtle Beach. Rozmawia z nimi bez Swarma.

mod art;
mod catalog;
mod protocols;

use std::sync::Arc;

use catalog::{Driver, Model};
use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    device::Connection,
    lights::Shape,
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};
use protocols::{Family, air::KoneProAir, kain_200::Kain200, stealth_600::Stealth600};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "roccat",
    name: "RocNGine",
    vendor: "ROCCAT, Turtle Beach",
    icon: Icon::Mouse,
    accent: 0x4fc3dc,
    description: || t!("roccat.summary"),
    devices: &[
        DeviceKind::Mouse,
        DeviceKind::Keyboard,
        DeviceKind::Mousepad,
        DeviceKind::Headset,
        DeviceKind::Microphone,
    ],
    detect: |scan| {
        present(scan.usb())
            .map(|(model, usb)| DetectedDevice {
                kind: model.kind,
                name: model.title(),
                instance: Some(usb.id.clone()),
                shared_rgb: {
                    if model.shape().is_some() {
                        ngine_ui::hardware::register_direct(&usb.id, open_lights);
                    }
                    model.leds().is_some()
                },
            })
            .collect()
    },
    controls: Some(|_| connected()),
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
            let recognised = matches!(model.driver, Driver::RecognisedOnly);
            Listed::unchecked(model.kind, model.title(), !recognised).usb(model.vid, model.pid)
        })
        .collect()
}

fn present(devices: &[UsbInstance]) -> impl Iterator<Item = (&'static Model, &UsbInstance)> {
    devices
        .iter()
        .filter_map(|usb| Some((Model::find(usb.vid, usb.pid)?, usb)))
}

impl Model {
    fn shape(&self) -> Option<Shape> {
        match self.driver {
            Driver::Extra(product) => Some(product.shape()),
            _ => self.leds().map(|leds| leds.shape()),
        }
    }

    fn connect(&self, usb: &UsbInstance) -> Option<Arc<dyn Connection>> {
        Some(match self.driver {
            Driver::Mouse(layout, _) => talk_to(layout, usb),
            Driver::KoneProAir(place) => talk_to(KoneProAir(place), usb),
            Driver::Kiro => talk_to(protocols::legacy::Kiro, usb),
            Driver::SynMax => talk_to(protocols::legacy::SynMax, usb),
            Driver::Kain200 => talk_to(Kain200, usb),
            Driver::Stealth600 => talk_to(Stealth600, usb),
            Driver::Savu => talk_to(protocols::savu::Savu, usb),
            Driver::Ryos(_) => talk_to(protocols::ryos::Profile, usb),
            Driver::Extra(product) => product.connection(usb)?,
            Driver::Lights(_) | Driver::RecognisedOnly => return None,
        })
    }

    fn device(&self, usb: &UsbInstance) -> Device {
        Device {
            kind: self.kind,
            name: self.title(),
            instance: usb.id.clone(),
            connection: self.connect(usb),
            lights: self.shape().map(Into::into),
            note: match self.driver {
                Driver::Extra(product) => product.note().into(),
                Driver::SynMax => t!("roccat.syn_estimate").into(),
                Driver::Ryos(Some(_)) => ngine_core::t!("roccat.ryos_mono").into(),
                _ => String::new(),
            },
        }
    }
}

fn talk_to<F: Family>(family: F, usb: &UsbInstance) -> Arc<dyn Connection> {
    let usb = usb.clone();
    Arc::new(protocols::Device { family, usb })
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let (model, usb) = present(scan.usb()).find(|(_, usb)| usb.id == instance)?;
    Some(DirectLights {
        element: model.kind.art(),
        shape: model.shape()?,
        output: match model.driver {
            Driver::Extra(product) => product.output(usb).ok()?,
            _ => Box::new(model.leds()?.open(usb).ok()?),
        },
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

    #[test]
    fn supported_models_have_settings_or_lights_and_the_rest_stay_silent() {
        for model in catalog::MODELS {
            let usb = UsbInstance {
                vid: model.vid,
                pid: model.pid,
                id: format!("{:04x}", model.pid),
            };
            let device = model.device(&usb);
            let useful = device.connection.is_some() || device.lights.is_some();
            let recognised = matches!(model.driver, Driver::RecognisedOnly);
            assert_eq!(useful, !recognised, "{}", device.name);
        }
    }

    #[test]
    fn titles_carry_the_brand_printed_on_the_box() {
        let title = |vid, pid| Model::find(vid, pid).unwrap().title();
        assert_eq!(title(catalog::ROCCAT, 0x2f4e), "ROCCAT Vulcan II");
        assert_eq!(
            title(catalog::TURTLE_BEACH, 0x501b),
            "Turtle Beach Vulcan II"
        );
    }
}
