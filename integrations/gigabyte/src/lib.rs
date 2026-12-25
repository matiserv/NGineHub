mod detect;
mod k9;
use std::sync::Arc;

use gpui::{AnyView, App};
use ngine_core::{adapters::HardwareSnapshot, t};
use ngine_ui::{
    DeviceKind, Integration,
    catalogue::Listed,
    device_panel::{self, Device},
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
    id: "gigabyte",
    name: "GigaNgine",
    vendor: "GIGABYTE · AORUS",
    icon: Icon::Screen,
    accent: ngine_core::badge::Badge::Giga.accent(),
    description: || t!("hub.giga.summary"),
    mount: |tab, _, cx| {
        let keyboards = keyboards(tab, cx);
        hardware::mount_with_settings(&INTEGRATION, DEVICES, tab, keyboards, cx)
    },
    startup: None,
    rgb: Some(ngine_ui::RgbSupport::Controller(DEVICES)),
    input_profiles: false,
    game_events: false,
    features: &[],
    devices: &[
        DeviceKind::Motherboard,
        DeviceKind::Gpu,
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
    ],
    detect: connected,
    background: None,
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    detect::peripherals()
        .map(|(kind, name)| Listed::unchecked(kind, format!("GIGABYTE {name}"), true))
        .collect()
}

/// Klawiatury obsługiwane bez OpenRGB.
fn keyboards(category: Option<&str>, cx: &mut App) -> Option<AnyView> {
    let devices = detect::k9(HardwareSnapshot::default().usb())
        .map(|usb| Device {
            kind: DeviceKind::Keyboard,
            name: detect::K9_NAME.into(),
            instance: usb.id.clone(),
            connection: Some(Arc::new(k9::Keyboard::new(usb.id.clone()))),
        })
        .collect();
    device_panel::embed(devices, category, cx)
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let found = detect::telemetry(&HardwareSnapshot::default());
    let readings = found.into_iter().map(|part| Reading {
        kind: part.kind,
        shared_rgb: part.openrgb,
        instance: part.instance,
        name: part.name,
        detail: part.detail,
        alias: None,
    });
    Ok(readings.collect())
}

fn connected(scan: &HardwareSnapshot) -> Vec<ngine_ui::DetectedDevice> {
    let found = detect::telemetry(scan);
    let devices = found.into_iter().map(|part| ngine_ui::DetectedDevice {
        // Wspólne RGB steruje tylko częściami komputera. Klawiatury i mysz
        // mają kolory na własnej stronie.
        shared_rgb: part.instance.is_none(),
        kind: part.kind,
        name: part.name,
        instance: part.instance,
    });
    devices.collect()
}
