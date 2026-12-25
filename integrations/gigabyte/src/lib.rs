mod detect;
use ngine_core::t;
use ngine_ui::{
    Integration,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: ngine_core::openrgb::Family::Gigabyte,
    read,
    matches: detect::matches,
    instance: |_| None,
    position: |device| match device.kind {
        1 => ngine_core::layout::Element::Ram,
        2 => ngine_core::layout::Element::Gpu,
        _ => ngine_core::layout::Element::Motherboard,
    },
};

pub const INTEGRATION: Integration = Integration {
    id: "gigabyte",
    name: "GigaNgine",
    vendor: "GIGABYTE · AORUS",
    icon: Icon::Screen,
    accent: ngine_core::badge::Badge::Giga.accent(),
    description: || t!("hub.giga.summary"),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, DEVICES, tab, cx),
    startup: None,
    rgb: Some(ngine_ui::RgbSupport::Controller(DEVICES)),
    input_profiles: false,
    game_events: false,
    features: &[],
    devices: &[ngine_ui::DeviceKind::Motherboard, ngine_ui::DeviceKind::Gpu],
    detect: connected,
    background: None,
    isolated: || false,
};

fn read() -> Result<Vec<Reading>, &'static str> {
    Ok(
        detect::telemetry(&ngine_core::adapters::HardwareSnapshot::default())
            .into_iter()
            .map(|(kind, name, detail)| Reading {
                kind,
                shared_rgb: true,
                instance: None,
                name,
                detail,
                alias: None,
            })
            .collect(),
    )
}

fn connected(scan: &ngine_core::adapters::HardwareSnapshot) -> Vec<ngine_ui::DetectedDevice> {
    detect::telemetry(scan)
        .into_iter()
        .map(|(kind, name, _)| ngine_ui::DetectedDevice {
            kind,
            name,
            instance: None,
            shared_rgb: true,
        })
        .collect()
}
