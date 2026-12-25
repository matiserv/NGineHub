//! SteelNgine – ten sam widok dla programu samodzielnego i NGineHub.
mod capture;
mod link;
mod pages;
mod panel;
mod widgets;

use icons::Icon;
use ngine_ui::{Integration, field, icons};

pub const INTEGRATION: Integration = Integration {
    id: "steelngine",
    name: "SteelNgine",
    vendor: "SteelSeries",
    icon: Icon::Headphones,
    accent: 0xff783e,
    description: || ngine_core::t!("hub.steel.summary"),
    mount: |tab, _, cx| panel::mount(tab, cx),
    background: None,
    isolated: steelngine_core::ipc::is_apart,
};
