//! LifeNgine – ten sam widok dla programu samodzielnego i NGineHub.
mod capture;
mod detect;
mod link;
mod pages;
mod panel;
mod widgets;

use icons::Icon;
use ngine_ui::{Integration, field, icons};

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
    features: &[],
    background: None,
    isolated: lifengine_core::ipc::is_apart,
};
