//! CoolNGine: klawiatury, myszy, podkładki i kontrolery świateł Cooler Master.
//! MK850, SK620, CK720 i przewodowy CK721 mają osobne ścieżki HID, tak samo
//! jak odpytywanie myszy MM710, MM711 i MM712.

mod art;
mod detect;
mod keyboard;
mod mouse;

pub use detect::usb_models;

use ngine_core::{adapters::HardwareSnapshot, openrgb::Family, t};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    catalogue::Listed,
    device_panel::Device,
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
    controls: Some(|cx| hardware::controls(&INTEGRATION, DEVICES, own, cx)),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, DEVICES, own, tab, Vec::new(), cx),
    startup: None,
    rgb: Some(RgbSupport::Controller(DEVICES)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(mouse::connected()))),
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    detect::catalogue().collect()
}

/// Urządzenia, z którymi program rozmawia bez OpenRGB.
fn own() -> Vec<Device> {
    let mut devices = keyboard::connected();
    devices.extend(mouse::connected());
    devices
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
