//! RazeNGine rozpoznaje sprzęt w Windows niezależnie od sesji OpenRGB.
mod catalog;
mod detect;

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    openrgb::Family,
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: Family::Razer,
    read,
    matches: detect::matches,
    position: detect::position,
    instance: detect::instance,
};

pub const INTEGRATION: Integration = Integration {
    id: "razer",
    name: "RazeNGine",
    vendor: "Razer",
    icon: Icon::Mouse,
    accent: 0x62d84e,
    description: || t!("razer.summary"),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, DEVICES, tab, cx),
    startup: None,
    rgb: Some(RgbSupport::Controller(DEVICES)),
    game_events: false,
    features: &[],
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Headset,
        DeviceKind::Microphone,
        DeviceKind::Speakers,
    ],
    detect: |scan| connected(scan.usb()),
    background: None,
    isolated: || false,
};

fn device(usb: &UsbInstance) -> Option<DetectedDevice> {
    let model = detect::model(usb)?;
    Some(DetectedDevice {
        kind: model.kind,
        name: format!("Razer {}", model.name),
        instance: Some(usb.id.clone()),
        shared_rgb: model.shared_rgb,
    })
}

fn connected(devices: &[UsbInstance]) -> Vec<DetectedDevice> {
    devices.iter().filter_map(device).collect()
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let scan = HardwareSnapshot::default();
    Ok(scan
        .usb()
        .iter()
        .filter_map(|usb| {
            let found = device(usb)?;
            let support = if found.shared_rgb {
                t!("razer.openrgb")
            } else {
                t!("razer.usb_only")
            };
            Some(Reading {
                kind: found.kind,
                name: found.name,
                detail: format!("USB {:04X}:{:04X} · {support}", usb.vid, usb.pid),
                instance: found.instance,
                alias: None,
            })
        })
        .collect())
}
