//! RazeNGine rozpoznaje sprzęt w Windows niezależnie od sesji OpenRGB.
mod art;
mod catalog;
mod detect;
mod settings;
mod switchblade;
pub use switchblade::{screens_start, screens_stop};

pub fn chatmix_sources() -> Vec<(String, String)> {
    settings::audio::modern::chatmix_sources()
}

/// Odczyt balansu sprzętowego, od gry (−100) do rozmowy (100).
pub fn chatmix_reader(instance: &str) -> Option<ngine_core::device::balance::Reader> {
    settings::audio::modern::reader(instance)
}
pub fn chatmix(instance: &str) -> Option<i16> {
    settings::audio::modern::chatmix(instance)
}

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
    catalogue,
    id: "razer",
    name: "RazeNGine",
    vendor: "Razer",
    icon: Icon::Mouse,
    accent: ngine_core::badge::Badge::Raze.accent(),
    description: || t!("razer.summary"),
    controls: Some(|cx| hardware::controls(&INTEGRATION, DEVICES, settings::connected, cx)),
    mount: |tab, _, cx| {
        hardware::mount(
            &INTEGRATION,
            DEVICES,
            settings::connected,
            tab,
            Vec::new(),
            cx,
        )
    },
    #[cfg(not(windows))]
    startup: None,
    #[cfg(windows)]
    startup: Some(ngine_core::startup::Startup::new(
        "RazeNGine",
        "razengine.exe",
        " --tray",
    )),
    rgb: Some(RgbSupport::Controller(DEVICES)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: Some(|_| Box::new(|| ngine_ui::ask_batteries(settings::connected()))),
    artwork: art::ALL,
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
    #[cfg(not(windows))]
    background: None,
    #[cfg(windows)]
    background: Some(|nav, cx| {
        if !ngine_ui::in_hub(cx) {
            ngine_ui::bindings::background(&INTEGRATION, ngine_core::badge::Badge::Raze, nav, cx);
        }
    }),
    isolated: || false,
};

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    catalog::MODELS
        .iter()
        .filter(|m| m.shared_rgb || settings::live::supports(m.pid) || settings::hidraw_for(m.pid))
        .map(|m| UsbModel::new(catalog::VID, m.pid))
}

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let listed = |model: &catalog::Model| {
        let supported = model.shared_rgb
            || settings::live::supports(model.pid)
            || (cfg!(windows) && switchblade::supports(model.pid))
            || (cfg!(windows) && model.pid == 0x053e)
            || settings::exist_for(model.pid);
        Listed::unchecked(model.kind, format!("Razer {}", model.name), supported)
            .usb(0x1532, model.pid)
    };
    catalog::MODELS.iter().map(listed).collect()
}

fn device(usb: &UsbInstance) -> Option<DetectedDevice> {
    let model = detect::model(usb)?;
    switchblade::register(usb, model.name);
    settings::live::register(usb);
    Some(DetectedDevice {
        kind: model.kind,
        name: format!("Razer {}", model.name),
        instance: Some(usb.id.clone()),
        shared_rgb: model.shared_rgb || settings::live::supports(model.pid),
    })
}

fn connected(devices: &[UsbInstance]) -> Vec<DetectedDevice> {
    ngine_core::analog::register(
        INTEGRATION.id,
        devices
            .iter()
            .filter_map(|usb| settings::axes::source(usb).map(|src| (usb.id.clone(), src))),
    );
    #[cfg(windows)]
    switchblade::retain_connected(devices);
    settings::register_shifts(devices);
    devices.iter().filter_map(device).collect()
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let scan = HardwareSnapshot::default();
    Ok(scan
        .usb()
        .iter()
        .filter_map(|usb| {
            let found = device(usb)?;
            let support = if cfg!(windows) && switchblade::supports(usb.pid) {
                "ScreenNGine · WinUSB MI_03"
            } else if settings::live::supports(usb.pid) {
                t!("razer.direct")
            } else if found.shared_rgb {
                t!("razer.openrgb")
            } else if settings::exist_for(usb.pid) {
                t!("razer.native")
            } else {
                t!("razer.unknown")
            };
            let ports = settings::live::probe(usb)
                .map(|[a, b, c]| format!(" · ARGB {a}/{b}/{c}"))
                .unwrap_or_default();
            Some(Reading {
                kind: found.kind,
                name: found.name,
                detail: format!("USB {:04X}:{:04X} · {support}{ports}", usb.vid, usb.pid),
                instance: found.instance,
            })
        })
        .collect())
}
