//! LifeNgine – ten sam widok dla programu samodzielnego i NGineHub.
mod capture;
mod link;
mod pages;
mod panel;
mod widgets;

use icons::Icon;
use ngine_ui::{Integration, field, icons};

pub const INTEGRATION: Integration = Integration {
    id: "lifengine",
    name: "LifeNgine",
    vendor: "Logitech G",
    icon: Icon::Wheel,
    accent: 0x48c4f4,
    description: || ngine_core::t!("life.info.subtitle"),
    mount: |tab, _, cx| panel::mount(tab, cx),
    background: None,
    isolated: lifengine_core::ipc::is_apart,
};
