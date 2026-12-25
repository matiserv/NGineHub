//! RazeNGine rozpoznaje sprzęt w Windows niezależnie od sesji OpenRGB.
mod catalog;
mod detect;
mod settings;
mod strip;

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    openrgb::Family,
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    catalogue::Listed,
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
    accent: ngine_core::badge::Badge::Raze.accent(),
    description: || t!("razer.summary"),
    mount: |tab, _, cx| {
        let kind = tab.and_then(DeviceKind::from_id);
        let instance = ngine_ui::selected_device(cx).map(str::to_owned);
        let strip = strip::mount(cx, kind, instance.as_deref());
        let settings = settings::mount(tab, cx);
        let settings = strip::combine(cx, strip, settings);
        let profiles = ngine_ui::bindings::mount(
            &INTEGRATION,
            kind,
            ngine_ui::selected_device(cx).map(str::to_owned),
            cx,
        );
        let settings = strip::combine(cx, profiles, settings);
        hardware::mount_with_settings(&INTEGRATION, DEVICES, tab, settings, cx)
    },
    startup: Some(ngine_core::startup::Startup::new(
        "RazeNGine",
        "razer.exe",
        " --tray",
    )),
    rgb: Some(RgbSupport::Controller(DEVICES)),
    input_profiles: true,
    game_events: false,
    features: &[],
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Headset,
        DeviceKind::Microphone,
        DeviceKind::Speakers,
        DeviceKind::Strip,
    ],
    detect: |scan| connected(scan.usb()),
    background: Some(|nav, cx| {
        if !ngine_ui::in_hub(cx) {
            ngine_ui::bindings::background(&INTEGRATION, ngine_core::badge::Badge::Raze, nav, cx);
        }
    }),
    isolated: || false,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let listed = |model: &catalog::Model| {
        let supported = model.shared_rgb || settings::exist_for(model.pid);
        Listed::unchecked(model.kind, format!("Razer {}", model.name), supported)
    };
    catalog::MODELS.iter().map(listed).collect()
}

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
                shared_rgb: found.shared_rgb,
                name: found.name,
                detail: format!("USB {:04X}:{:04X} · {support}", usb.vid, usb.pid),
                instance: found.instance,
                alias: None,
            })
        })
        .collect())
}
