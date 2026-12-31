//! AsuNGine: sprzęt ASUS, ROG i TUF Gaming. Płytę, kartę i akcesoria podświetla
//! prywatna sesja OpenRGB, a peryferia mają własne ustawienia.

mod art;
mod catalog;
mod parts;
mod peripherals;
mod protocols;
use protocols::headset::delta_s;

pub use peripherals::catalogue;

use ngine_core::{adapters::HardwareSnapshot, badge::Badge, openrgb::Family, t};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration, RgbSupport,
    device_panel::Device,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::UsbModel;

    catalog::all().flat_map(|m| {
        m.cable
            .iter()
            .chain(m.radio)
            .filter(|pid| m.family.is_some() || m.openrgb.contains(pid) || **pid == delta_s::PID)
            .map(|&pid| UsbModel::new(parts::VID, pid))
    })
}

const DEVICES: Hardware = Hardware {
    family: Family::Asus,
    read,
    matches: parts::matches,
    position: parts::position,
    instance: parts::instance,
};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "asus",
    name: "AsuNGine",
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
    controls: Some(|cx| hardware::controls(&INTEGRATION, DEVICES, peripherals, cx)),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, DEVICES, peripherals, tab, Vec::new(), cx),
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
        .map(|device| {
            let direct = device.usb.pid == delta_s::PID;
            if direct {
                hardware::register_direct(&device.usb.id, delta_s::open);
            }
            DetectedDevice {
                kind: device.kind,
                name: device.name.into(),
                instance: Some(device.usb.id),
                shared_rgb: device.openrgb || direct,
            }
        });
    parts.chain(peripherals).collect()
}

fn read() -> Result<Vec<Reading>, &'static str> {
    let readings = connected(&HardwareSnapshot::default())
        .into_iter()
        .map(|device| Reading {
            kind: device.kind,
            instance: device.instance,
            name: device.name,
            detail: String::new(),
        });
    Ok(readings.collect())
}

pub fn chatmix_sources() -> Vec<(String, String)> {
    peripherals::connected(HardwareSnapshot::default().usb())
        .into_iter()
        .filter(|device| device.usb.pid == 0x1de5)
        .map(|device| (device.usb.id, device.name.into()))
        .collect()
}
pub fn chatmix_reader(instance: &str) -> Option<ngine_core::device::balance::Reader> {
    peripherals::connected(HardwareSnapshot::default().usb())
        .into_iter()
        .find(|device| device.usb.pid == 0x1de5 && device.usb.id == instance)?
        .chatmix_reader()
}
pub fn chatmix(instance: &str) -> Option<i16> {
    peripherals::connected(HardwareSnapshot::default().usb())
        .into_iter()
        .find(|device| device.usb.pid == 0x1de5 && device.usb.id == instance)?
        .chatmix()
}
