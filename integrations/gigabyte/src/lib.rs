mod detect;
use ngine_core::t;
use ngine_ui::{
    Integration,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

pub const INTEGRATION: Integration = Integration {
    id: "gigabyte",
    name: "GigaNgine",
    vendor: "GIGABYTE · AORUS",
    icon: Icon::Screen,
    accent: 0x9b94ff,
    description: || t!("hub.giga.summary"),
    mount: |_, _, cx| {
        hardware::mount(
            &INTEGRATION,
            Hardware {
                family: ngine_core::openrgb::Family::Gigabyte,
                read,
                matches: detect::matches,
            },
            cx,
        )
    },
    background: None,
    isolated: || false,
};

fn read() -> Result<Vec<Reading>, &'static str> {
    Ok(detect::telemetry()
        .into_iter()
        .map(|name| Reading {
            name,
            detail: String::new(),
            alias: None,
        })
        .collect())
}
