use super::super::sensitivity::Polling;
use super::*;

#[test]
fn every_model_with_settings_is_in_the_catalogue() {
    for (pid, _) in all_models() {
        assert!(crate::catalog::find(pid).is_some(), "{pid:04X}");
    }
}

/// Liczby są powtórzone w docs/razer-settings.md.
#[test]
fn documented_model_counts_match_the_tables() {
    let count = |has: fn(&Model) -> bool| all_models().filter(|(_, model)| has(model)).count();
    let counts = [
        ("all", count(|_| true)),
        ("dpi", count(|model| model.current_dpi.is_some())),
        ("stages", count(|model| model.stages.is_some())),
        ("polling", count(|model| model.polling.is_some())),
        (
            "stored polling",
            count(|model| model.polling.is_some_and(Polling::is_stored)),
        ),
        ("lighting", count(|model| model.lighting.is_some())),
        (
            "lighting readback",
            count(|model| model.lighting.is_some_and(|light| light.reports_effect())),
        ),
        ("game mode", count(|model| model.game_mode.is_some())),
        ("battery", count(|model| model.battery.is_some())),
        ("sleep", count(|model| model.sleep.is_some())),
        ("low battery", count(|model| model.low_battery.is_some())),
        ("wheel", count(|model| model.has_wheel_controls)),
        ("buttons", count(|model| model.buttons.is_some())),
    ];
    let documented = [
        ("all", 280),
        ("dpi", 125),
        ("stages", 99),
        ("polling", 161),
        ("stored polling", 16),
        ("lighting", 138),
        ("lighting readback", 15),
        ("game mode", 75),
        ("battery", 113),
        ("sleep", 87),
        ("low battery", 87),
        ("wheel", 12),
        ("buttons", 9),
    ];
    assert_eq!(counts, documented);
}

#[test]
fn mice_and_keyboards_only_accept_their_own_collection() {
    for pid in [0x0084, 0x007c, 0x00aa, 0x00cd] {
        assert!(model(pid).accepts(0, 1, 2));
        assert!(!model(pid).accepts(3, 0x0c, 1));
    }
    for pid in [0x0099, 0x00cb, 0x026b, 0x02d4] {
        assert!(!model(pid).accepts(0, 1, 2));
        assert!(model(pid).accepts(3, 0x0c, 1));
    }
    for pid in [0x0243, 0x0257, 0x025d, 0x02a1, 0x0226] {
        assert!(model(pid).accepts(2, 1, 2));
        assert!(!model(pid).accepts(1, 1, 2));
    }
    for pid in [0x0287, 0x028d] {
        assert!(model(pid).accepts(3, 0x0c, 1) && model(pid).accepts(3, 1, 0));
    }
    assert!(!model(0x02a5).accepts(3, 0x0c, 1));
}

#[test]
fn game_mode_of_huntsman_v2_is_not_stored() {
    for (pid, transaction, bank) in [(0x026b, 0x1f, 0), (0x0243, 0xff, 1), (0x02cd, 0xff, 1)] {
        let mut device = Virtual::default();
        let before = open(&mut device, pid);
        let on = [(Setting::GameMode, Value::Toggle(true))];
        save(&mut device, pid, &before, &on).unwrap();
        assert_eq!(device.writes[0][1], transaction);
        assert_eq!(body(&device.writes[0]), [3, 3, 0, bank, 8, 1]);
        let is_temporary = before.maybe_forgotten.contains(&Setting::GameMode);
        assert_eq!(is_temporary, bank == 0);
    }
}

#[test]
fn a_mouse_with_nothing_but_polling_is_described_as_temporary() {
    let settings = open(&mut Virtual::default(), 0x0037);
    assert_eq!(settings.storage, Storage::UntilReconnected);
    assert!(settings.maybe_forgotten.is_empty());
}
