use super::*;

fn live_sensor() -> Virtual {
    Virtual {
        volatile_dpi: true,
        ..Virtual::default()
    }
}

#[test]
fn dpi_shift_round_trips_both_axes_without_touching_profiles_or_levels() {
    for pid in [0x0060, 0x0064, 0x00cb, 0x00ea] {
        let mut mouse = live_sensor();
        let table = mouse.stages;
        let held = Shift::press(&mut mouse, model(pid), 420, || true)
            .unwrap()
            .unwrap();
        assert_eq!(mouse.dpi, [400, 400]);
        held.release(&mut mouse).unwrap();
        assert_eq!(mouse.dpi, [800, 1600]);
        assert_eq!(mouse.stages, table);
        assert_eq!(mouse.writes.len(), 2);
        for packet in mouse.writes {
            assert_eq!(packet[1], 0x1f);
            assert_eq!(packet[5..9], [7, 4, 5, 0]);
        }
    }
}

#[test]
fn dpi_shift_drops_a_stale_restore_on_stage_profile_or_axis_change() {
    for change in 0..3 {
        let mut mouse = live_sensor();
        let held = Shift::press(&mut mouse, model(0x00ea), 400, || true)
            .unwrap()
            .unwrap();
        match change {
            0 => mouse.stages[1] = 4,
            1 => mouse.active_profile = 3,
            _ => mouse.dpi[1] = 1200,
        }
        held.release(&mut mouse).unwrap();
        assert_eq!(mouse.writes.len(), 1);
    }
}

#[test]
fn dpi_shift_never_falls_back_to_saved_dpi() {
    for pid in [0x00eb, 0x00b3, 0x00b9, 0x0043] {
        assert!(Shift::range(model(pid)).is_none());
    }
    let mut mouse = live_sensor();
    let down = std::cell::Cell::new(true);
    assert!(
        Shift::press(&mut mouse, model(0x0064), 400, || down.replace(false))
            .unwrap()
            .is_none()
    );
    assert!(mouse.writes.is_empty());
    mouse.refused = Some((4, 0x05, status::UNSUPPORTED));
    assert!(Shift::press(&mut mouse, model(0x0064), 400, || true).is_err());
    assert_eq!(mouse.writes.len(), 1);
    assert_eq!(mouse.writes[0][8], 0);
}

#[test]
fn both_axes_reach_the_mouse_with_the_transaction_of_its_family() {
    for (pid, transaction) in [
        (0x0043, 0xff),
        (0x006e, 0xff),
        (0x0050, 0x3f),
        (0x0084, 0x3f),
        (0x0085, 0x1f),
    ] {
        let mut device = Virtual {
            // Bez tabeli poziomów zostaje bieżąca czułość.
            refused: Some((4, 0x86, status::FAILED)),
            ..Virtual::default()
        };
        let before = open(&mut device, pid);
        assert_eq!(before.number(Setting::DpiStage(1)), Some(800));
        assert_eq!(before.number(Setting::DpiStageVertical(1)), Some(1600));
        let changes = [
            (Setting::DpiStage(1), Value::Number(400)),
            (Setting::DpiStageVertical(1), Value::Number(3200)),
        ];
        save(&mut device, pid, &before, &changes).unwrap();
        assert_eq!(device.writes.len(), 1);
        assert_eq!(
            device.writes[0][..15],
            [0, transaction, 0, 0, 0, 7, 4, 5, 1, 1, 0x90, 12, 0x80, 0, 0]
        );
        assert_eq!(device.writes[0][88], 0x1a);
    }
}

#[test]
fn standard_polling_can_use_different_transactions_for_read_and_write() {
    for (pid, transaction) in [(0x0044, 0x3f), (0x006c, 0xff), (0x0086, 0x1f)] {
        let mut device = Virtual::default();
        let before = open(&mut device, pid);
        let faster = [(Setting::PollingRate, Value::Number(500))];
        save(&mut device, pid, &before, &faster).unwrap();
        assert_eq!(device.writes[0][1], transaction);
        assert_eq!(body(&device.writes[0]), [1, 0, 5, 2]);
        assert_eq!(before.maybe_forgotten, [Setting::PollingRate]);
    }
}

#[test]
fn standard_receivers_cannot_advertise_hyperpolling_even_with_extended_encoding() {
    for pid in [0x00a6, 0x00b7, 0x00c3, 0x00b8, 0x00b4, 0x00a7, 0x00a8] {
        let polling = model(pid).polling.unwrap();
        assert_eq!(polling.rates().last(), Some(&1000));
    }
}
#[test]
fn fast_polling_is_verified_before_it_is_stored() {
    for (pid, transaction) in [(0x0091, 0xff), (0x00b2, 0x1f)] {
        let mut device = Virtual::default();
        let before = open(&mut device, pid);
        assert_eq!(before.number(Setting::PollingRate), Some(1000));
        assert!(before.maybe_forgotten.is_empty());
        let faster = [(Setting::PollingRate, Value::Number(4000))];
        let saved = save(&mut device, pid, &before, &faster).unwrap();
        assert_eq!(device.writes[0][1], 0x1f);
        assert_eq!(body(&device.writes[0]), [2, 0, 0x40, 0, 2]);
        assert_eq!(device.writes[1][1], transaction);
        assert_eq!(body(&device.writes[1]), [2, 0, 0x40, 1, 2]);
        device.ignore_changes = true;
        let slower = [(Setting::PollingRate, Value::Number(125))];
        assert_eq!(
            save(&mut device, pid, &saved, &slower),
            Err(Error::NotConfirmed)
        );
        assert_eq!(device.writes.len(), 3);
    }
}

#[test]
fn stage_table_keeps_its_own_numbers_and_the_untouched_axis() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x00ab);
    assert_eq!(before.number(Setting::ActiveDpiStage), Some(3));
    let change = [(Setting::DpiStage(1), Value::Number(1200))];
    let saved = save(&mut device, 0x00ab, &before, &change).unwrap();
    assert_eq!(device.writes.len(), 1);
    assert_eq!(
        body(&device.writes[0])[..13],
        [38, 4, 6, 1, 7, 5, 2, 4, 176, 6, 64, 0, 0]
    );
    let restored = write(&mut device, model(0x00ab), &saved, &before);
    assert_eq!(restored, Ok(before));
}

#[test]
fn choosing_a_stage_also_changes_the_current_sensitivity() {
    let mut device = Virtual::default();
    device.stages[4..8].copy_from_slice(&[1, 144, 1, 144]);
    let before = open(&mut device, 0x0099);
    let first = [(Setting::ActiveDpiStage, Value::Number(1))];
    save(&mut device, 0x0099, &before, &first).unwrap();
    assert_eq!(device.stages[1], 2);
    assert_eq!(device.dpi, [400, 400]);
    assert_eq!(device.writes[0][1], 0xff);
    assert_eq!(device.writes[1][1], 0x1f);
}

#[test]
fn incomplete_or_unknown_stage_tables_are_not_edited() {
    let broken: [fn(&mut Virtual); 4] = [
        |device| device.stages[1] = 3,
        |device| device.stages[8] = 1,
        |device| device.stages[2] = 4,
        |device| device.stages[2] = 0,
    ];
    for damage in broken {
        let mut device = Virtual::default();
        damage(&mut device);
        let settings = open(&mut device, 0x0099);
        assert_eq!(settings.number(Setting::ActiveDpiStage), None);
        // Zostaje sama bieżąca czułość.
        assert_eq!(settings.number(Setting::DpiStage(1)), Some(800));
        assert_eq!(settings.number(Setting::DpiStage(2)), None);
    }
}

#[test]
fn shorter_tables_are_edited_only_where_this_is_documented() {
    let mut device = Virtual::default();
    device.stages[1..3].copy_from_slice(&[2, 2]);
    device.stages[17..].fill(0);
    assert_eq!(
        open(&mut device, 0x0099).number(Setting::DpiStage(2)),
        Some(800)
    );
    for pid in [0x00aa, 0x00ea] {
        let settings = open(&mut device, pid);
        assert_eq!(settings.number(Setting::DpiStage(1)), None);
    }
}

/// OpenRazer zapisuje wiersze od zera, a aktywny poziom od jedynki.
#[test]
fn rows_counted_from_zero_still_count_the_active_stage_from_one() {
    let mut device = Virtual::default();
    for (number, row) in (0..).zip(device.stages[3..].as_chunks_mut::<7>().0) {
        row[0] = number;
    }
    for (active, stage) in [(1, 1), (5, 5)] {
        device.stages[1] = active;
        let before = open(&mut device, 0x0099);
        assert_eq!(before.number(Setting::ActiveDpiStage), Some(stage));
    }
    let before = open(&mut device, 0x0099);
    let second = [(Setting::ActiveDpiStage, Value::Number(2))];
    save(&mut device, 0x0099, &before, &second).unwrap();
    assert_eq!(body(&device.writes[0])[..7], [38, 4, 6, 1, 2, 5, 0]);
}

#[test]
fn changing_between_table_and_live_dpi_never_writes_the_wrong_register() {
    for missing_first in [false, true] {
        let pid = 0x0084;
        let mut device = Virtual::for_model(pid);
        device.stages[1] = 1;
        let no_table = Some((4, 0x86, status::FAILED));
        if missing_first {
            device.refused = no_table;
        }
        let before = open(&mut device, pid);
        assert_eq!(before.number(Setting::DpiStage(1)), Some(800));
        device.refused = if missing_first { None } else { no_table };
        let change = [(Setting::DpiStage(1), Value::Number(1200))];
        assert_eq!(
            save(&mut device, pid, &before, &change),
            Err(Error::ChangedMeanwhile)
        );
        assert!(device.writes.is_empty());
    }
}

#[test]
fn a_bank_switch_before_or_after_the_first_write_has_distinct_results() {
    for pid in [0x00aa, 0x00ab] {
        let mut device = Virtual {
            assigned: vec![1, 2],
            ..Default::default()
        };
        let before = open(&mut device, pid);
        let change = [(Setting::DpiStage(1), Value::Number(1200))];
        device.profile_replies = [1, 2, 2].into();
        assert_eq!(
            save(&mut device, pid, &before, &change),
            Err(Error::ChangedMeanwhile)
        );
        assert!(device.writes.is_empty());
        device.profile_replies = [1, 1, 1, 2].into();
        assert_eq!(
            save(&mut device, pid, &before, &change),
            Err(Error::NotConfirmed)
        );
        assert_eq!(device.writes.len(), 1);
        assert_eq!(device.writes[0][8], 1);
    }
}

#[test]
fn listed_tables_are_sent_without_unused_rows() {
    for (first, pid, transaction) in [(0, 0x0084, 0), (1, 0x0084, 0), (1, 0x00ef, 0x1f)] {
        let mut device = Virtual::for_model(pid);
        device.stages[1..3].copy_from_slice(&[2, 2]);
        device.stages[17..].fill(0);
        device.stages[3] = first;
        device.stages[10] = first + 1;
        let before = open(&mut device, pid);
        assert_eq!(before.number(Setting::ActiveDpiStage), Some(2));
        let change = [(Setting::DpiStage(1), Value::Number(1200))];
        save(&mut device, pid, &before, &change).unwrap();
        assert_eq!(device.writes[0][1], transaction);
        assert_eq!(
            body(&device.writes[0]),
            [
                17, 4, 6, 1, 2, 2, 0, 4, 176, 6, 64, 0, 0, 1, 3, 32, 6, 64, 0, 0
            ]
        );
    }
}

/// Bez tej tabeli DeathAdder V2 zachowuje dotychczasowe ustawienia.
#[test]
fn a_mouse_that_ignores_the_stage_table_keeps_the_rest_of_its_panel() {
    for code in [status::BUSY, status::FAILED, 0] {
        let mut device = Virtual::for_model(0x0084);
        device.refused = Some((4, 0x86, code));
        let settings = open(&mut device, 0x0084);
        assert_eq!(settings.number(Setting::ActiveDpiStage), None);
        assert_eq!(settings.number(Setting::DpiStage(1)), Some(800));
        assert_eq!(settings.number(Setting::PollingRate), Some(125));
    }
}
