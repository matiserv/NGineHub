mod detect;
use ngine_core::t;
use ngine_ui::{
    Integration,
    hardware::{self, Hardware, Reading},
    icons::Icon,
};

pub const INTEGRATION: Integration = Integration {
    id: "gainward",
    name: "GainNgnie",
    vendor: "Gainward",
    icon: Icon::Bars,
    accent: 0x6fd59c,
    description: || t!("hub.gain.summary"),
    mount: |_, _, cx| {
        hardware::mount(
            &INTEGRATION,
            Hardware {
                family: ngine_core::openrgb::Family::Gainward,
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
    detect::detect()
        .map_err(|_| t!("hub.hardware.error"))
        .map(|cards| cards.into_iter().map(reading).collect())
}

fn reading(card: detect::Gpu) -> Reading {
    let mut details = vec![format!(
        "VBIOS · {}    PCI · {}",
        card.vendor, card.pci_bus_id
    )];
    if let Some(temp) = card.temperature_c {
        details.push(format!("{temp} °C"));
    }
    if let Some(load) = card.utilization_percent {
        details.push(format!("{} {load}%", t!("hub.gpu.load")));
    }
    if let Some(fan) = card.fan_percent {
        details.push(format!("{} {fan}%", t!("hub.gpu.fan")));
    }
    if let Some(power) = card.power_w {
        details.push(format!(
            "{} {} W",
            t!("hub.gpu.power"),
            ngine_core::i18n::decimal(power, 1)
        ));
    }
    if let (Some(used), Some(total)) = (card.memory_used_mib, card.memory_total_mib) {
        details.push(format!("VRAM {used} / {total} MiB"));
    }
    Reading {
        name: card.name.clone(),
        detail: details.join("   ·   "),
        alias: (card.vendor == "Palit").then(|| hardware::Alias {
            id: format!("{}-{}-{}", card.pci_bus_id, card.vendor, card.name),
            name: "Gainward",
            label: t!("hub.gpu.alias"),
            explanation: t!("hub.gpu.help"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bios_vendor_and_display_label_are_independent() {
        let card = detect::Gpu {
            vendor: "Palit",
            name: "RTX 5070 Ti".into(),
            pci_bus_id: "0000:01:00.0".into(),
            temperature_c: None,
            utilization_percent: None,
            fan_percent: None,
            power_w: None,
            memory_used_mib: None,
            memory_total_mib: None,
        };
        let result = reading(card);
        assert!(result.detail.contains("Palit"));
        assert_eq!(result.alias.unwrap().name, "Gainward");
        assert!(!result.detail.contains("0 °C"));
    }
}
