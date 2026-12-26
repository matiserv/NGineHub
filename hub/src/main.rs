#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod home;
mod update;

use ngine_ui::Integration;

static INTEGRATIONS: [Integration; 20] = [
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
    network::INTEGRATION,
    wooting::INTEGRATION,
    via::INTEGRATION,
    roccat::INTEGRATION,
    endorfy::INTEGRATION,
    coolermaster::INTEGRATION,
    msi::INTEGRATION,
    aim::INTEGRATION,
    ngine_ui::extensions::INTEGRATION,
];

fn main() -> std::process::ExitCode {
    // `--check-effect plik.txt` sprawdza własny efekt RGB bez otwierania okna.
    if let [command, file] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice()
        && command == "--check-effect"
    {
        return ngine_core::desk::script::check(file.as_ref());
    }
    // `--only wooting` otwiera samą markę. Tak robią programy z `launchers`.
    let mut arguments = std::env::args().skip(1);
    if arguments.next().as_deref() == Some("--only") {
        let id = arguments.next().unwrap_or_default();
        return match INTEGRATIONS.iter().find(|entry| entry.id == id) {
            Some(entry) => ngine_ui::standalone(entry),
            None => std::process::ExitCode::FAILURE,
        };
    }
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
        let mut ids = std::collections::HashSet::from([
            "nginehub",
            "audio",
            "hub-rgb",
            "hub-settings",
            "hub-layout",
            "hub-more",
        ]);
        for kind in ngine_ui::DeviceKind::ALL {
            assert!(ids.insert(kind.id()));
            assert!(INTEGRATIONS.iter().any(|e| e.devices.contains(&kind)));
        }
        for entry in &INTEGRATIONS {
            assert!(!entry.devices.is_empty());
            assert!(ids.insert(entry.id));
            if matches!(entry.rgb, Some(ngine_ui::RgbSupport::Embedded)) {
                assert!(entry.background.is_some());
            }
            assert!(!entry.vendor.is_empty());
            assert!(!entry.name.is_empty());
            assert!(!(entry.description)().is_empty());
        }
    }

    #[test]
    fn every_brand_has_its_own_small_program_in_the_installer() {
        use ngine_core::badge::Badge;
        let table = include_str!("../../launchers/build.rs");
        let packages = [
            include_str!("../../installer/setup.nsi"),
            include_str!("../../scripts/build-windows.ps1"),
        ];
        let brands = INTEGRATIONS.iter().filter(|e| e.id != "external-sdk");
        for entry in brands {
            let row = format!("(\"{}\", \"{}\")", entry.id, entry.name);
            assert!(table.contains(&row), "{row}");
            assert_ne!(Badge::of_brand(entry.id), Badge::Hub, "{}", entry.id);
            for package in packages {
                assert!(package.contains(&format!("{}.exe", entry.id)));
            }
        }
    }
}
