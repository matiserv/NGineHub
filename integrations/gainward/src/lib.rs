mod detect;
use ngine_core::t;
use ngine_ui::{
    Integration,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

const DEVICES: Hardware = Hardware {
    family: ngine_core::openrgb::Family::Gainward,
    read,
    matches: detect::matches,
    instance: |_| None,
    position: |_| ngine_core::layout::Element::Gpu,
};

pub const INTEGRATION: Integration = Integration {
    id: "gainward",
    name: "GainNgnie",
    vendor: "Gainward",
    icon: Icon::Bars,
    accent: ngine_core::badge::Badge::Gain.accent(),
    description: || t!("hub.gain.summary"),
    mount: |tab, _, cx| hardware::mount(&INTEGRATION, DEVICES, tab, cx),
    startup: None,
    rgb: Some(ngine_ui::RgbSupport::Controller(DEVICES)),
    input_profiles: false,
    game_events: false,
    features: &[],
    devices: &[ngine_ui::DeviceKind::Gpu],
    detect: connected,
    background: None,
    isolated: || false,
};

fn read() -> Result<Vec<Reading>, &'static str> {
    detect::detect()
        .map_err(|_| t!("hub.hardware.error"))
        .map(|cards| cards.into_iter().map(reading).collect())
}

fn reading(card: detect::Gpu) -> Reading {
    let adapter = &card.adapter;
    let name = if card.palit_5070_ti() {
        format!("Gainward / Palit · {}", adapter.name)
    } else {
        format!("{} · {}", card.vendor, adapter.name)
    };
    let mut details = vec![format!(
        "VBIOS · {}    PCI · {:04X}:{:04X} / {:04X}:{:04X}",
        card.bios_profile(),
        adapter.vendor,
        adapter.device,
        adapter.subsystem_vendor(),
        adapter.subsystem >> 16
    )];
    if let Some(bus) = &card.pci_bus_id {
        details.push(bus.clone());
    } else {
        details.push(t!("hub.gpu.dxgi").to_owned());
    }
    if let Some(temp) = card.temperature_c {
        details.push(format!("{temp} °C"));
    }
    if let Some(temp) = card.memory_temperature_c {
        details.push(format!("{} {temp} °C", t!("hub.gpu.memory_temperature")));
    }
    if let Some(load) = card.utilization_percent {
        details.push(format!("{} {load}%", t!("hub.gpu.load")));
    }
    if let Some(fan) = card.fan_percent {
        details.push(format!("{} {fan}%", t!("hub.gpu.fan")));
    }
    if let Some(power) = card.power_w {
        let limit = card.power_limit_w.map_or(String::new(), |limit| {
            format!(" ({} {limit:.0} W)", t!("hub.gpu.power_limit"))
        });
        details.push(format!(
            "{} {} W{limit}",
            t!("hub.gpu.power"),
            ngine_core::i18n::decimal(power, 1)
        ));
    }
    if let (Some(core), Some(memory)) = (card.core_clock_mhz, card.memory_clock_mhz) {
        details.push(format!("{} {core} / {memory} MHz", t!("hub.gpu.clocks")));
    }
    if !card.limited_by.is_empty() {
        let reasons: Vec<_> = card.limited_by.iter().copied().map(limit_label).collect();
        details.push(format!(
            "{}: {}",
            t!("hub.gpu.throttled"),
            reasons.join(", ")
        ));
    }
    if let (Some(used), Some(total)) = (card.memory_used_mib, card.memory_total_mib) {
        details.push(format!("VRAM {used} / {total} MiB"));
    }
    // DXGI nie podaje adresu magistrali. Bez niego dwie jednakowe karty
    // mogłyby odziedziczyć tę samą etykietę.
    let alias = card
        .pci_bus_id
        .as_deref()
        .filter(|_| card.vendor == "Palit")
        .map(|bus| hardware::Alias {
            id: format!("{bus}-{}-{}", card.vendor, adapter.name),
            name: "Gainward",
            original_name: adapter.name.clone(),
            label: t!("hub.gpu.alias"),
            explanation: t!("hub.gpu.help"),
        });
    Reading {
        kind: ngine_ui::DeviceKind::Gpu,
        shared_rgb: true,
        instance: None,
        name,
        detail: details.join("   ·   "),
        alias,
    }
}

fn limit_label(limit: detect::Limit) -> &'static str {
    match limit {
        detect::Limit::Power => t!("hub.gpu.limit.power"),
        detect::Limit::Heat => t!("hub.gpu.limit.heat"),
        detect::Limit::PowerSupply => t!("hub.gpu.limit.supply"),
    }
}

fn connected(scan: &ngine_core::adapters::HardwareSnapshot) -> Vec<ngine_ui::DetectedDevice> {
    scan.gpus()
        .iter()
        .cloned()
        .filter_map(detect::Gpu::from_adapter)
        .map(|card| {
            let reading = reading(card);
            ngine_ui::DetectedDevice {
                kind: reading.kind,
                name: reading.name,
                shared_rgb: true,
                instance: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bios_vendor_and_display_label_are_independent() {
        let mut card = detect::Gpu::from_adapter(ngine_core::adapters::Adapter {
            name: "RTX 5070 Ti".into(),
            vendor: 0x10de,
            device: 0x2c05,
            subsystem: 0xf320_1569,
        })
        .unwrap();
        card.pci_bus_id = Some("0000:01:00.0".into());
        let result = reading(card.clone());
        assert_eq!(result.name, "Gainward / Palit · RTX 5070 Ti");
        assert!(result.detail.contains("Palit GameRock"));
        assert!(result.detail.contains("10DE:2C05 / 1569:F320"));
        let alias = result.alias.unwrap();
        assert_eq!(alias.name, "Gainward");
        assert_eq!(alias.original_name, "RTX 5070 Ti");
        assert_eq!(alias.id, "0000:01:00.0-Palit-RTX 5070 Ti");
        assert!(!result.detail.contains("0 °C"));
        let mut other = card;
        other.adapter.device = 0x2c02;
        other.adapter.name = "RTX 5080".into();
        other.pci_bus_id = None;
        let result = reading(other);
        assert_eq!(result.name, "Palit · RTX 5080");
        assert!(result.alias.is_none());
        assert!(result.detail.contains("DXGI"));
    }
}
