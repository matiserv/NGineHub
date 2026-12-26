#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod home;
mod update;

use ngine_ui::Integration;

static INTEGRATIONS: [Integration; 12] = [
    steelngine::INTEGRATION,
    hyperngine::INTEGRATION,
    lifengine::INTEGRATION,
    gigabyte::INTEGRATION,
    gainward::INTEGRATION,
    razer::INTEGRATION,
    nubi::INTEGRATION,
    dark::INTEGRATION,
    genesis::INTEGRATION,
    asus::INTEGRATION,
    corsair::INTEGRATION,
    ngine_ui::extensions::INTEGRATION,
];

fn main() -> std::process::ExitCode {
    ngine_ui::run(&INTEGRATIONS, Some(home::mount))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_mice_get_distinct_targets_and_only_duplicate_interfaces_are_merged() {
        use ngine_ui::{DetectedDevice, DeviceKind, Inventory, Report};
        let mut inventory = Inventory::default();
        for (i, instance) in [(0, "a"), (0, "b"), (0, "a"), (1, "c")] {
            inventory.reports.push(Report {
                entry: &INTEGRATIONS[i],
                device: DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: "USB".into(),
                    shared_rgb: true,
                    instance: Some(instance.into()),
                },
            });
        }
        Inventory::organize(&mut inventory.reports);
        let mice: Vec<_> = inventory.devices(DeviceKind::Mouse).collect();
        assert_eq!(mice.len(), 3);
        assert!(mice.iter().all(|m| m.device.name.contains('#')));
        assert_ne!(mice[1].device.name, mice[2].device.name);
        assert_ne!(mice[1].device.instance, mice[2].device.instance);
        assert!(inventory.devices(DeviceKind::Gpu).next().is_none());
    }
    #[test]
    fn registry_has_unique_ids_and_complete_metadata() {
        let mut ids =
            std::collections::HashSet::from(["nginehub", "hub-rgb", "hub-settings", "hub-layout"]);
        for kind in ngine_ui::DeviceKind::ALL {
            assert!(ids.insert(kind.id()));
            assert!(INTEGRATIONS.iter().any(|e| e.devices.contains(&kind)));
        }
        for entry in &INTEGRATIONS {
            assert!(!entry.devices.is_empty());
            assert!(ids.insert(entry.id));
            for page in entry.features {
                assert!(ids.insert(page.id));
                assert!(!(page.title)().is_empty());
            }
            if matches!(entry.rgb, Some(ngine_ui::RgbSupport::Embedded)) {
                assert!(entry.background.is_some());
            }
            assert!(!entry.vendor.is_empty());
            assert!(!entry.name.is_empty());
            assert!(!(entry.description)().is_empty());
        }
    }
}
