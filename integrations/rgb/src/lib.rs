//! rgbNgine gets its devices from the private OpenRGB controller roster.
//! The hub merges that roster with dedicated integrations after discovery.
use ngine_core::{
    openrgb::{Family, usb},
    t,
};
use ngine_ui::{
    DeviceKind, Integration, RgbSupport,
    hardware::{self, Hardware},
    icons::Icon,
};

const HARDWARE: Hardware = Hardware {
    family: Family::RgbNgine,
    read: || Ok(Vec::new()),
    matches: |_| true,
    position: usb::position,
    instance: usb::identify,
};

pub const INTEGRATION: Integration = Integration {
    id: usb::ID,
    name: "rgbNgine",
    vendor: "OpenRGB",
    icon: Icon::Lamp,
    accent: 0x47d7bf,
    description: || t!("rgbngine.summary"),
    devices: &DeviceKind::ALL,
    catalogue: Vec::new,
    detect: |_| Vec::new(),
    controls: Some(|cx| hardware::controls(&INTEGRATION, HARDWARE, Vec::new, cx)),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, HARDWARE, Vec::new, tab, Vec::new(), cx),
    rgb: Some(RgbSupport::Controller(HARDWARE)),
    input_profiles: false,
    game_events: false,
    startup: None,
    background: None,
    settings: None,
    sound: None,
    batteries: None,
    artwork: &[],
    isolated: || false,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sdk_roster_can_supply_devices() {
        assert!((INTEGRATION.catalogue)().is_empty());
        assert!((INTEGRATION.detect)(&Default::default()).is_empty());
        assert_eq!(INTEGRATION.devices, &DeviceKind::ALL);
    }
}
