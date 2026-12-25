#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod home;
mod update;

use ngine_ui::Integration;

static INTEGRATIONS: [Integration; 5] = [
    steelngine::INTEGRATION,
    hyperngine::INTEGRATION,
    lifengine::INTEGRATION,
    gigabyte::INTEGRATION,
    gainward::INTEGRATION,
];

fn main() -> std::process::ExitCode {
    ngine_ui::run(&INTEGRATIONS, Some(home::mount))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_has_unique_ids_and_complete_metadata() {
        let mut ids = std::collections::HashSet::new();
        for entry in &INTEGRATIONS {
            assert!(ids.insert(entry.id));
            assert!(!entry.vendor.is_empty());
            assert!(!entry.name.is_empty());
            assert!(!(entry.description)().is_empty());
        }
    }
}
