//! WootNGine: kolory, profile i ustawienia przełączników Wooting.

mod analog;
mod art;
mod keyboard;
mod models;
mod port;
mod protocol;
mod wootility;

use std::sync::Arc;

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    device::Connection,
    layout::Element,
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::{self, Device},
    icons::Icon,
};

use keyboard::Keyboard;
use models::{Lights, MODELS, Model};

/// Memory-only keyboard for the isolated preview executable.
#[doc(hidden)]
pub fn simulated_keyboard() -> Device {
    use ngine_core::device::{Error, Setting, Settings};
    struct Sample(std::sync::Mutex<Settings>);
    impl Connection for Sample {
        fn keyboard_shape(&self) -> Option<ngine_core::lights::Shape> {
            Model::find(0x31e3, 0x1320)?.shape()
        }
        fn read(&self) -> Result<Settings, Error> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&self, _: &Settings, after: &Settings) -> Result<Settings, Error> {
            *self.0.lock().unwrap() = after.clone();
            self.read()
        }
        fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
            analog::reshape(stored, changed, draft)
        }
    }
    Device {
        kind: DeviceKind::Keyboard,
        name: "Wooting 60HE+ · Demo".into(),
        instance: "preview-wooting".into(),
        connection: Some(Arc::new(Sample(std::sync::Mutex::new(analog::demo())))),
        lights: None,
        note: String::new(),
    }
}

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "wooting",
    name: "WootNGine",
    vendor: "Wooting",
    icon: Icon::Keyboard,
    accent: 0xffd23f,
    description: || t!("wooting.summary"),
    devices: &[DeviceKind::Keyboard],
    detect: |scan| {
        let usb = scan.usb();
        ngine_core::analog::register(
            "wooting",
            present(usb).filter_map(|(_, unit)| Some((unit.id.clone(), analog::source(unit)?))),
        );
        present(usb)
            .map(|(model, usb)| DetectedDevice {
                kind: DeviceKind::Keyboard,
                name: model.title(),
                instance: Some(usb.id.clone()),
                shared_rgb: model.shape().is_some(),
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
    batteries: None,
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    MODELS
        .iter()
        .map(|model| {
            Listed::unchecked(
                DeviceKind::Keyboard,
                model.title(),
                model.shape().is_some() || !model.legacy(),
            )
            .usb(model.vid, model.pid)
        })
        .collect()
}

impl Model {
    fn note(&self) -> &'static str {
        match self.legacy() {
            _ if wootility::is_running() => t!("wooting.note.wootility"),
            true => t!("wooting.note.old_firmware"),
            false => t!("wooting.note.settings"),
        }
    }

    fn device(&self, usb: &UsbInstance) -> Device {
        let connection = Some(Arc::new(Keyboard(usb.clone())) as Arc<dyn Connection>);
        Device {
            lights: self.shape().map(Into::into),
            note: self.note().into(),
            kind: DeviceKind::Keyboard,
            name: self.title(),
            instance: usb.id.clone(),
            connection,
        }
    }
}

fn present(devices: &[UsbInstance]) -> impl Iterator<Item = (&'static Model, &UsbInstance)> {
    devices
        .iter()
        .filter_map(|usb| Some((Model::find(usb.vid, usb.pid)?, usb)))
}

fn connected() -> Vec<Device> {
    present(HardwareSnapshot::default().usb())
        .map(|(model, usb)| model.device(usb))
        .collect()
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let (model, usb) = present(scan.usb()).find(|(_, usb)| usb.id == instance)?;
    let Lights::Board(plan) = model.lights else {
        return None;
    };
    Some(DirectLights {
        element: Element::Keyboard,
        shape: model.shape()?,
        output: Keyboard(usb.clone()).live(plan.lamps()).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_boards_offer_profile_selection_and_lighting() {
        for model in &MODELS {
            let usb = UsbInstance {
                vid: 0,
                pid: 0,
                id: model.title(),
            };
            let device = model.device(&usb);
            assert!(device.connection.is_some());
            assert_eq!(device.lights.is_some(), model.shape().is_some());
            assert!(!device.note.is_empty());
        }
        let without_lights = MODELS.iter().filter(|model| model.shape().is_none());
        assert_eq!(without_lights.count(), 1);
    }
}
