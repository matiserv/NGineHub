mod art;
mod detect;
mod k9;

pub use detect::usb_models;

use std::sync::Arc;

use ngine_core::{adapters::HardwareSnapshot, t};
use ngine_ui::{
    DeviceKind, Integration,
    catalogue::{Listed, Support},
    device_panel::Device,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: ngine_core::openrgb::Family::Gigabyte,
    read,
    matches: detect::matches,
    instance: detect::instance,
    position: detect::position,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "gigabyte",
    name: "GigaNGine",
    vendor: "GIGABYTE · AORUS",
    icon: Icon::Screen,
    accent: ngine_core::badge::Badge::Giga.accent(),
    description: || t!("hub.giga.summary"),
    controls: Some(|cx| hardware::controls(&INTEGRATION, DEVICES, keyboards, cx)),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, DEVICES, keyboards, tab, Vec::new(), cx),
    startup: None,
    rgb: Some(ngine_ui::RgbSupport::Controller(DEVICES)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: art::ALL,
    devices: &[
        DeviceKind::Motherboard,
        DeviceKind::Gpu,
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Strip,
    ],
    detect: connected,
    background: None,
    isolated: || false,
};

/// Płyty i karty rozpoznajemy po marce, więc na liście są tylko sprawdzone.
const CHECKED: [(DeviceKind, &str); 2] = [
    (DeviceKind::Motherboard, "B550 AORUS ELITE V2"),
    (DeviceKind::Gpu, "GeForce RTX 3060 Ti"),
];

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let named = |name| format!("GIGABYTE {name}");
    let checked = CHECKED.map(|(kind, name)| Listed::new(kind, named(name), Support::Checked));
    detect::peripherals()
        .map(|(kind, name)| Listed::unchecked(kind, named(name), true))
        .chain(checked)
        .collect()
}

/// Klawiatury obsługiwane bez OpenRGB.
fn keyboards() -> Vec<Device> {
    detect::k9(HardwareSnapshot::default().usb())
        .map(|usb| Device {
            lights: None,
            note: String::new(),
            kind: DeviceKind::Keyboard,
            name: detect::K9_NAME.into(),
            instance: usb.id.clone(),
            connection: Some(Arc::new(k9::Keyboard::new(usb.id.clone()))),
        })
        .collect()
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let found = detect::telemetry(&HardwareSnapshot::default());
    let readings = found.into_iter().map(|part| Reading {
        kind: part.kind,
        instance: part.instance,
        name: part.name,
        detail: part.detail,
    });
    Ok(readings.collect())
}

fn connected(scan: &HardwareSnapshot) -> Vec<ngine_ui::DetectedDevice> {
    let found = detect::telemetry(scan);
    let devices = found.into_iter().map(|part| ngine_ui::DetectedDevice {
        shared_rgb: part.openrgb,
        kind: part.kind,
        name: part.name,
        instance: part.instance,
    });
    devices.collect()
}
