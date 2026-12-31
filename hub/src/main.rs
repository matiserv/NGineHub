#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod registry;

use registry::INTEGRATIONS;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    if let Some(result) = ngine_platform::lightsync::command() {
        return result;
    }
    // `--check-effect plik.txt` sprawdza własny efekt RGB bez otwierania okna.
    if let [command, file] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice()
        && command == "--check-effect"
    {
        return ngine_core::desk::script::check(file.as_ref());
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--remove-bundled-lighting") {
        ngine_ui::clean_cached_installers();
        return if ngine_core::openrgb::remove_bundled_lighting().is_ok() {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        };
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--remove-chroma-trust") {
        return match ngine_core::game::chroma::trust::forget() {
            Ok(true) => std::process::ExitCode::SUCCESS,
            _ => std::process::ExitCode::FAILURE,
        };
    }
    if let Some(commit) = option_env!("NGINE_COMMIT") {
        ngine_ui::set_commit(commit);
    }
    // `--report` zapisuje raport o problemie, gdy okno się nie otwiera.
    if std::env::args().nth(1).as_deref() == Some("--report") {
        return ngine_ui::write_report(INTEGRATIONS);
    }
    // `--only wooting` otwiera samą markę. Tak robią programy z `launchers`.
    #[cfg(windows)]
    ngine_ui::mix_input::buttons(&[ngine_ui::mix_input::ButtonProvider {
        id: "lifengine",
        sources: lifengine::game_keys::sources,
        open: |instance| {
            let mut keys = lifengine::game_keys::Keys::open(instance)?;
            Some(Box::new(move || keys.poll()))
        },
    }]);
    #[cfg(windows)]
    ngine_ui::mix_input::register(&[
        ngine_ui::mix_input::Provider {
            id: "hyperngine",
            sources: hyperngine::chatmix_sources,
            open: hyperngine::chatmix_reader,
        },
        ngine_ui::mix_input::Provider {
            id: "asus",
            sources: asus::chatmix_sources,
            open: asus::chatmix_reader,
        },
        ngine_ui::mix_input::Provider {
            id: "lifengine",
            sources: lifengine::chatmix_sources,
            open: lifengine::chatmix_reader,
        },
        ngine_ui::mix_input::Provider {
            id: "razer",
            sources: razer::chatmix_sources,
            open: razer::chatmix_reader,
        },
    ]);
    let mut arguments = std::env::args().skip(1);
    #[cfg(windows)]
    ngine_ui::screens::sources(&[steelngine::OLED]);
    if arguments.next().as_deref() == Some("--only") {
        let id = arguments.next().unwrap_or_default();
        #[cfg(windows)]
        if id == "audiongine" {
            return ngine_ui::standalone(&steelngine::AUDIO);
        }
        // Identyfikator profili i wcześniejszych skrótów zostaje bez zmian.
        let id = match id.as_str() {
            "logingine" => "lifengine",
            other => other,
        };
        #[cfg(windows)]
        match id {
            "steelngine" => ngine_ui::screens::drivers(&[(
                steelngine::INTEGRATION.id,
                steelngine::screens_start,
                steelngine::screens_stop,
            )]),
            "razer" => ngine_ui::screens::drivers(&[(
                razer::INTEGRATION.id,
                razer::screens_start,
                razer::screens_stop,
            )]),
            "lifengine" => ngine_ui::screens::drivers(&[(
                lifengine::INTEGRATION.id,
                lifengine::screens_start,
                lifengine::screens_stop,
            )]),
            "corsair" => ngine_ui::screens::drivers(&[(
                corsair::INTEGRATION.id,
                corsair::screens_start,
                corsair::screens_stop,
            )]),
            _ => {}
        }
        return match INTEGRATIONS.iter().find(|entry| entry.id == id) {
            Some(entry) => ngine_ui::standalone(entry),
            None => std::process::ExitCode::FAILURE,
        };
    }
    #[cfg(windows)]
    ngine_ui::screens::drivers(&[
        (
            razer::INTEGRATION.id,
            razer::screens_start,
            razer::screens_stop,
        ),
        (
            steelngine::INTEGRATION.id,
            steelngine::screens_start,
            steelngine::screens_stop,
        ),
        (
            corsair::INTEGRATION.id,
            corsair::screens_start,
            corsair::screens_stop,
        ),
        (
            lifengine::INTEGRATION.id,
            lifengine::screens_start,
            lifengine::screens_stop,
        ),
    ]);
    #[cfg(windows)]
    ngine_ui::integration_settings::register_idle(&[steelngine::IDLE]);
    #[cfg(windows)]
    ngine_ui::macro_page::register(&[lifengine::MACROS, steelngine::MACROS]);
    #[cfg(windows)]
    ngine_ui::register_audio(
        &steelngine::AUDIO,
        steelngine::guard_audio,
        steelngine::start_saved_audio,
    );
    #[cfg(windows)]
    ngine_ui::game_profiles::register(&[
        steelngine::GAME_PROFILES,
        steelngine::AUDIO_PROFILES,
        lifengine::GAME_PROFILES,
    ]);
    ngine_ui::run(INTEGRATIONS, Some(ngine_ui::home::mount))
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
            "hub-game-profiles",
            "hub-settings",
            "hub-layout",
            "hub-more",
        ]);
        for kind in ngine_ui::DeviceKind::ALL {
            assert!(ids.insert(kind.id()));
            #[cfg(windows)]
            assert!(INTEGRATIONS.iter().any(|e| e.devices.contains(&kind)));
        }
        for entry in INTEGRATIONS {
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

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_registry_only_offers_available_services() {
        assert!(INTEGRATIONS.iter().any(|entry| entry.rgb.is_some()));
        for entry in INTEGRATIONS {
            assert!(entry.sound.is_none(), "{}", entry.id);
            assert!(!entry.input_profiles, "{}", entry.id);
            assert!(entry.startup.is_none(), "{}", entry.id);
            assert_ne!(entry.id, ngine_ui::extensions::ID);
        }
    }

    #[cfg(windows)]
    #[test]
    fn logingine_preserves_profiles_and_ships_the_renamed_engine() {
        let entry = &lifengine::INTEGRATION;
        assert_eq!(entry.id, "lifengine");
        assert_eq!(entry.name, "LogiNGine");
        assert_eq!(entry.startup.unwrap().name, entry.name);
        let installer = include_str!("../../installer/setup.nsi");
        let portable = include_str!("../../scripts/build-windows.ps1");
        assert!(
            installer
                .contains(r#"!insertmacro ${Action} "lifengine-engine" "logingine-engine.exe""#)
        );
        assert!(installer.contains(r#"!insertmacro ${Action} "logingine-engine.exe""#));
        assert!(portable.contains("'logingine-engine.exe'"));
        assert!(!portable.contains("'lifengine-engine.exe'"));
    }

    #[cfg(windows)]
    #[test]
    fn every_brand_has_its_own_small_program_in_the_installer() {
        use ngine_core::badge::Badge;
        let table = include_str!("../../launchers/build.rs");
        let installer = include_str!("../../installer/setup.nsi");
        let portable = include_str!("../../scripts/build-windows.ps1");
        let shortcuts: Vec<_> = installer
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("CreateShortcut "))
            .collect();
        assert_eq!(shortcuts.len(), 2);
        assert!(
            shortcuts
                .iter()
                .all(|l| l.ends_with(r#"\${APP}.lnk" "$INSTDIR\nginehub.exe""#))
        );
        let mut files = std::collections::HashSet::new();
        // Te integracje działają tylko w hubie i nie mają własnego programu.
        let in_hub = [
            ngine_ui::extensions::ID,
            ngine_ui::WINDOWS_LIGHTING.id,
            ngine_core::openrgb::usb::ID,
        ];
        let brands = INTEGRATIONS.iter().filter(|e| !in_hub.contains(&e.id));
        for entry in brands {
            assert!(entry.name.ends_with("NGine"), "{}", entry.name);
            let row = format!("(\"{}\", \"{}\")", entry.id, entry.name);
            assert!(table.contains(&row), "{row}");
            assert_ne!(Badge::of_brand(entry.id), Badge::Hub, "{}", entry.id);
            let stem = entry.name.to_ascii_lowercase();
            let file = format!("{stem}.exe");
            assert!(files.insert(file.clone()), "{file}");
            let launcher = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../launchers/src/bin")
                .join(format!("{stem}.rs"));
            let source = std::fs::read_to_string(&launcher).unwrap();
            assert!(
                source.contains(&format!("launchers::open(\"{}\")", entry.id)),
                "{file}"
            );
            assert!(portable.contains(&format!("'{file}'")), "{file}");
            let payload = format!(r#"!insertmacro ${{Action}} "{file}""#);
            assert!(installer.contains(&payload), "{file}");
            assert!(installer.contains(&format!(r#"\{}.lnk""#, entry.name)));
            if stem != entry.id {
                let migration = format!(r#"!insertmacro ${{Action}} "{}" "{file}""#, entry.id);
                assert!(installer.contains(&migration), "{file}");
                assert!(!portable.contains(&format!("'{}.exe'", entry.id)));
            }
        }
    }
}
