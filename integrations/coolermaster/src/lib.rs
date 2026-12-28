//! CoolNGine: klawiatury, myszy, podkładki i kontrolery świateł Cooler Master.
//! MK850, SK620, CK720 i przewodowy CK721 mają osobne ścieżki HID.

mod art;
mod detect;
mod keyboard;

pub use detect::usb_models;

use ngine_core::{adapters::HardwareSnapshot, openrgb::Family, t};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    catalogue::Listed,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: Family::CoolerMaster,
    read,
    matches: detect::matches,
    position: detect::position,
    instance: detect::instance,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "coolermaster",
    name: "CoolNGine",
    vendor: "Cooler Master",
    icon: Icon::Dial,
    accent: 0xa678f0,
    description: || t!("coolermaster.summary"),
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Gpu,
        DeviceKind::Strip,
    ],
    detect: detect::connected,
    mount: |tab, _, cx| {
        hardware::mount(
            &INTEGRATION,
            DEVICES,
            keyboard::connected,
            tab,
            Vec::new(),
            cx,
        )
    },
    startup: None,
    rgb: Some(RgbSupport::Controller(DEVICES)),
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
    detect::catalogue().collect()
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let found: Vec<DetectedDevice> = detect::connected(&HardwareSnapshot::default());
    let readings = found.into_iter().map(|device| Reading {
        kind: device.kind,
        instance: device.instance,
        name: device.name,
        detail: String::new(),
    });
    Ok(readings.collect())
}
