//! LifeNgine – ten sam widok dla programu samodzielnego i NGineHub.
mod art;
mod battery;
mod capture;
mod connection;
mod detect;
mod link;
mod pages;
mod panel;
mod widgets;

use icons::Icon;
use lifengine_core::{
    WHEELS,
    catalog::{self, Protocol},
};
use ngine_ui::catalogue::{Listed, Support};
use ngine_ui::{DeviceKind, Integration, field, icons};

pub const INTEGRATION: Integration = Integration {
    id: "lifengine",
    devices: &[
        ngine_ui::DeviceKind::Keyboard,
        ngine_ui::DeviceKind::Mouse,
        ngine_ui::DeviceKind::Headset,
        ngine_ui::DeviceKind::Wheel,
        ngine_ui::DeviceKind::Speakers,
    ],
    detect: detect::connected,
    name: "LifeNgine",
    vendor: "Logitech G",
    icon: Icon::Wheel,
    accent: ngine_core::badge::Badge::Life.accent(),
    description: || ngine_core::t!("life.info.subtitle"),
    mount: |tab, _, cx| panel::mount(tab, cx),
    startup: Some(lifengine_core::STARTUP),
    rgb: Some(ngine_ui::RgbSupport::Engine(link::ensure_lights)),
    input_profiles: false,
    game_events: false,
    sound: None,
    settings: Some(panel::settings),
    batteries: Some(|_| Box::new(battery::read)),
    artwork: art::ALL,
    background: None,
    isolated: lifengine_core::ipc::is_apart,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let wheels = WHEELS.iter().map(|wheel| {
        let support = match wheel.name {
            "Logitech G29" => Support::Checked,
            _ => Support::Expected,
        };
        Listed::new(DeviceKind::Wheel, wheel.name, support)
    });
    let products = catalog::PRODUCTS.iter().filter_map(|product| {
        let has_settings = product.protocol != Protocol::Unknown;
        let kind = detect::device_kind(product.kind)?;
        Some(Listed::unchecked(kind, product.name, has_settings))
    });
    wheels.chain(products).collect()
}
