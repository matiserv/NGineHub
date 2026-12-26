//! SteelNgine – ten sam widok dla programu samodzielnego i NGineHub.
mod art;
mod battery;
mod capture;
mod device;
mod link;
mod pages;
mod panel;
mod widgets;

#[cfg(debug_assertions)]
pub use panel::{preview_editors, preview_settings, preview_sound};

use icons::Icon;
use ngine_ui::catalogue::{Listed, Support};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, field, icons};
use steelngine_core::keyboards::Model;
use steelngine_core::{catalog, gadgets, headsets, keyboards, lamps, mice, nova};

pub const INTEGRATION: Integration = Integration {
    id: "steelngine",
    name: "SteelNgine",
    vendor: "SteelSeries",
    icon: Icon::Headphones,
    accent: ngine_core::badge::Badge::Steel.accent(),
    description: || ngine_core::t!("hub.steel.summary"),
    mount: |tab, _, cx| panel::mount(tab, cx),
    startup: Some(steelngine_core::STARTUP),
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Headset,
        DeviceKind::Microphone,
        DeviceKind::Speakers,
    ],
    detect: connected,
    rgb: Some(ngine_ui::RgbSupport::Engine(|| {
        ngine_ui::link::ensure_engine(steelngine_core::ipc::connect, "steelngine-engine.exe")
    })),
    input_profiles: false,
    game_events: true,
    sound: Some(panel::sound),
    settings: Some(panel::settings),
    batteries: Some(|_| Box::new(battery::read)),
    artwork: art::ALL,
    background: None,
    isolated: steelngine_core::ipc::is_apart,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let listed = |pid| {
        let model = identify(0x1038, pid, String::new())?;
        let support = if catalog::is_verified(pid) {
            Support::Checked
        } else {
            Support::Expected
        };
        let name = format!("SteelSeries {}", catalog::without_link(&model.name));
        Some(Listed::new(model.kind, name, support))
    };
    (0..=u16::MAX).filter_map(listed).collect()
}

/// Nie uruchamia silnika ani połączeń HID. Odbiornik radiowy świadczy
/// o obecności odbiornika, stan połączenia pokazuje dopiero panel.
pub fn connected(scan: &ngine_core::adapters::HardwareSnapshot) -> Vec<DetectedDevice> {
    scan.usb()
        .iter()
        .filter_map(|usb| identify(usb.vid, usb.pid, usb.id.clone()))
        .collect()
}

fn identify(vid: u16, pid: u16, id: String) -> Option<DetectedDevice> {
    if vid != 0x1038 {
        return None;
    }
    let (kind, name) = if let Some(model) = keyboards::find(pid) {
        (DeviceKind::Keyboard, model.name)
    } else if let Some(name) = mice::name(pid) {
        (DeviceKind::Mouse, name)
    } else if let Some(name) = nova::name(pid).or_else(|| headsets::find(pid).map(|m| m.name)) {
        (DeviceKind::Headset, name)
    } else if let Some(model) = gadgets::find(pid) {
        let kind = match model.kind {
            gadgets::Kind::Mouse => DeviceKind::Mouse,
            gadgets::Kind::Microphone => DeviceKind::Microphone,
            gadgets::Kind::Speakers => DeviceKind::Speakers,
        };
        (kind, model.name)
    } else {
        let model = lamps::find(pid)?;
        let kind = if model.is_headset() {
            DeviceKind::Headset
        } else {
            DeviceKind::Mousepad
        };
        (kind, model.name)
    };
    Some(DetectedDevice {
        kind,
        name: name.to_owned(),
        instance: Some(id),
        shared_rgb: match kind {
            DeviceKind::Keyboard => keyboards::find(pid).is_some_and(Model::has_lights),
            DeviceKind::Mousepad => true,
            DeviceKind::Mouse => mice::find(pid).is_some_and(|profile| !profile.zones.is_empty()),
            _ => false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_all_steel_catalogues_including_headsets_with_lighting() {
        for (pid, kind, name) in [
            (keyboards::APEX_7_TKL, DeviceKind::Keyboard, "Apex 7 TKL"),
            (mice::RIVAL_5, DeviceKind::Mouse, "Rival 5"),
            (0x150a, DeviceKind::Mousepad, "QcK Prism Cloth M"),
            (0x1250, DeviceKind::Headset, "Arctis 5"),
            (0x12ec, DeviceKind::Headset, "Arctis Nova 3"),
            (0x1b04, DeviceKind::Microphone, "Alias"),
            (0x1a00, DeviceKind::Speakers, "Arena 7"),
            (0x1890, DeviceKind::Mouse, "Aerox 3 Wireless Gen 2"),
            (
                nova::WIRELESS,
                DeviceKind::Headset,
                "Arctis Nova Pro Wireless",
            ),
        ] {
            let model = identify(0x1038, pid, "test".into()).unwrap();
            assert_eq!(model.kind, kind);
            assert_eq!(model.name, name);
            assert_eq!(model.instance.as_deref(), Some("test"));
        }
        let shared = |pid| identify(0x1038, pid, "a".into()).unwrap().shared_rgb;
        assert!(shared(keyboards::APEX_7_TKL) && !shared(0x1624) && !shared(0x1890));
        assert!(identify(0x1234, mice::RIVAL_5, "a".into()).is_none());
        assert!(identify(0x1038, 0xffff, "a".into()).is_none());
    }
}
