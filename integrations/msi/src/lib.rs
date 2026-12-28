//! MystNGine: płyty główne, karty graficzne i akcesoria MSI z Mystic Light.
//! Natywne 761, pozostałe urządzenia przez OpenRGB.

mod art;
mod native;

mod detect;

pub use detect::usb_models;

use ngine_core::{adapters::HardwareSnapshot, openrgb::Family, t};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    catalogue::Listed,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: Family::Msi,
    read,
    matches: detect::matches,
    position: detect::position,
    instance: detect::instance,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "msi",
    name: "MystNGine",
    vendor: "MSI",
    icon: Icon::Bars,
    accent: 0xff4b4b,
    description: || t!("msi.summary"),
    devices: &[
        DeviceKind::Motherboard,
        DeviceKind::Gpu,
        DeviceKind::Keyboard,
        DeviceKind::Strip,
    ],
    detect: detect::connected,
    mount: |tab, _, cx| {
        hardware::mount(&INTEGRATION, DEVICES, native::devices, tab, Vec::new(), cx)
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
