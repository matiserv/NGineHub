//! AsuNgine: sprzęt ASUS, ROG i TUF Gaming. Płytę, kartę i akcesoria podświetla
//! prywatna sesja OpenRGB, a peryferia mają własne ustawienia.

mod catalog;
mod parts;
mod peripherals;
mod protocols;

pub use peripherals::catalogue;

use ngine_core::{adapters::HardwareSnapshot, badge::Badge, openrgb::Family, t};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    device_panel::{self, Device},
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: Family::Asus,
    read,
    matches: parts::matches,
    position: parts::position,
    instance: parts::instance,
};

pub const INTEGRATION: Integration = Integration {
    id: "asus",
    name: "AsuNgine",
    vendor: "ASUS · ROG · TUF Gaming",
    icon: Icon::Mouse,
    accent: Badge::Asus.accent(),
    description: || t!("asus.summary"),
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Headset,
        DeviceKind::Speakers,
        DeviceKind::Motherboard,
        DeviceKind::Gpu,
        DeviceKind::Strip,
    ],
    detect: connected,
    mount: |tab, _, cx| {
        let settings = device_panel::embed(peripherals(), tab, cx);
        hardware::mount_with_settings(&INTEGRATION, DEVICES, tab, settings, cx)
    },
    startup: None,
    rgb: Some(RgbSupport::Controller(DEVICES)),
    input_profiles: false,
    game_events: false,
    features: &[],
    background: None,
    isolated: || false,
};

/// Myszy, klawiatury i słuchawki z ustawieniami zapisywanymi w urządzeniu.
fn peripherals() -> Vec<Device> {
    peripherals::connected(HardwareSnapshot::default().usb())
        .iter()
        .filter_map(peripherals::Peripheral::panel)
        .collect()
}

fn connected(scan: &HardwareSnapshot) -> Vec<DetectedDevice> {
    let parts = parts::connected(scan)
        .into_iter()
        .map(|part| DetectedDevice {
            kind: part.kind,
            name: part.name,
            instance: part.instance,
            shared_rgb: part.shared_rgb,
        });
    let peripherals = peripherals::connected(scan.usb())
        .into_iter()
        .map(|device| DetectedDevice {
            kind: device.kind,
            name: device.name.into(),
            instance: Some(device.usb.id),
            shared_rgb: device.openrgb,
        });
    parts.chain(peripherals).collect()
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let readings = connected(&HardwareSnapshot::default())
        .into_iter()
        .map(|device| Reading {
            kind: device.kind,
            shared_rgb: device.shared_rgb,
            instance: device.instance,
            name: device.name,
            detail: String::new(),
            alias: None,
        });
    Ok(readings.collect())
}
