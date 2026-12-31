//! MystNGine: płyty główne, karty graficzne i akcesoria MSI z Mystic Light.
//! Natywne 761, pozostałe urządzenia przez OpenRGB.

mod art;
mod battery;
mod detect;
mod light;
mod link;
mod mouse;
mod native;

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
        DeviceKind::Mouse,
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
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(peripherals()))),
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
    let mut peripherals = peripherals();
    // Mystic Light działa w tle także wtedy, gdy nic nie zmienia, więc sama
    // jego obecność nie odbiera nam świateł.
    if peripherals.iter().any(|device| device.lights.is_some())
        && let Ok(Some(name)) = native::rival()
    {
        for device in &mut peripherals {
            if device.lights.is_some() {
                device.note = t!("msi.rival", name);
            }
        }
    }
    let mut devices = native::devices();
    devices.extend(peripherals);
    devices
}

fn peripherals() -> Vec<Device> {
    detect::own(HardwareSnapshot::default().usb())
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let scan = HardwareSnapshot::default();
    let found: Vec<DetectedDevice> = detect::connected(&scan);
    let readings = found.into_iter().map(|device| Reading {
        detail: String::new(),
        kind: device.kind,
        instance: device.instance,
        name: device.name,
    });
    Ok(readings.collect())
}
