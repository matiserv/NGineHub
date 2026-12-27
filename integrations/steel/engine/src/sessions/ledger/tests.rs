use super::*;

struct FileName(PathBuf);

impl FileName {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
                "session-test-{}-{}-{}.json",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Relaxed)
            )))
    }
    fn open(&self) -> Ledger {
        Ledger::open(self.0.clone()).unwrap()
    }
}

impl Drop for FileName {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn key() -> Key {
    Key::new("headphones", "C:\\App\\game.exe", "id-1")
}

fn step(ledger: &mut Ledger, key: &Key, now: f32, gain: Option<f32>) -> f32 {
    let Some(change) = ledger.plan(key, true, now, false, gain) else {
        return now;
    };
    assert_eq!(change.observed, now);
    ledger.confirm(key, change.target);
    change.target
}

#[test]
fn many_turns_never_compound_attenuation() {
    let file = FileName::new();
    let mut ledger = file.open();
    let mut now = 0.79;
    for _ in 0..100 {
        for gain in [1.0, 0.9, 0.0, 0.8, 0.1, 0.5, 0.5] {
            now = step(&mut ledger, &key(), now, Some(gain));
            assert_eq!(now, 0.79 * gain);
        }
    }
    assert_eq!(step(&mut ledger, &key(), now, None), 0.79);
    assert!(ledger.endpoints().is_empty());
}

#[test]
fn manual_level_is_the_base_even_at_zero_gain_and_immediately_before_exit() {
    let file = FileName::new();
    let mut ledger = file.open();
    assert_eq!(step(&mut ledger, &key(), 1.0, Some(0.0)), 0.0);
    let muted = ledger.plan(&key(), true, 0.8, true, Some(0.0)).unwrap();
    assert_eq!(muted.target, 0.0);
    ledger.confirm(&key(), 0.0);
    assert_eq!(step(&mut ledger, &key(), 0.0, Some(0.5)), 0.4);
    // A simultaneous balance change uses the previous gain, bounded by 100%.
    assert_eq!(step(&mut ledger, &key(), 0.6, Some(0.25)), 0.25);
    assert_eq!(step(&mut ledger, &key(), 0.25, Some(0.5)), 0.5);
    assert_eq!(step(&mut ledger, &key(), 0.70001, None), 0.70001);
    assert!(ledger.endpoints().is_empty());
}

#[test]
fn crash_recovery_matches_the_last_sent_value_only() {
    let file = FileName::new();
    for now in [0.2, 0.4, 0.20001, 0.0] {
        let mut ledger = file.open();
        step(&mut ledger, &key(), 0.8, Some(0.5));
        step(&mut ledger, &key(), 0.4, Some(0.25));
        ledger.save().unwrap();
        assert!(!fs::read_to_string(&file.0).unwrap().contains("game.exe"));
        drop(ledger);
        let mut ledger = file.open();
        let recovered = step(&mut ledger, &key(), now, None);
        assert_eq!(recovered, if now == 0.2 { 0.8 } else { now });
        ledger.save().unwrap();
        assert!(!file.0.exists());
    }
}

#[test]
fn a_crash_on_either_side_of_the_system_call_retains_the_original_base() {
    let file = FileName::new();
    for now in [0.2, 0.4, 0.6] {
        let mut ledger = file.open();
        step(&mut ledger, &key(), 0.8, Some(0.5));
        ledger.save().unwrap();
        let change = ledger.plan(&key(), true, 0.4, false, Some(0.25)).unwrap();
        assert_eq!(change.target, 0.2);
        ledger.save().unwrap();
        drop(ledger);
        let mut ledger = file.open();
        assert_eq!(
            step(&mut ledger, &key(), now, None),
            if now == 0.6 { 0.6 } else { 0.8 }
        );
        ledger.save().unwrap();
        assert!(!file.0.exists());
    }
}

#[test]
fn disconnected_endpoint_and_restarted_program_keep_separate_bases() {
    let file = FileName::new();
    let mut ledger = file.open();
    let other = Key::new("speaker", "C:\\App\\game.exe", "id-1");
    let new = Key::new("headphones", "C:\\App\\game.exe", "id-2");
    assert_eq!(step(&mut ledger, &key(), 0.8, Some(0.5)), 0.4);
    assert_eq!(step(&mut ledger, &other, 0.5, Some(0.8)), 0.4);
    ledger.save().unwrap();
    drop(ledger);
    let mut ledger = file.open();
    assert_eq!(step(&mut ledger, &other, 0.4, None), 0.5);
    ledger.save().unwrap();
    assert_eq!(ledger.endpoints(), BTreeSet::from(["headphones".into()]));
    assert_eq!(step(&mut ledger, &new, 0.4, Some(0.25)), 0.2);
    assert_eq!(step(&mut ledger, &new, 0.2, None), 0.8);
}

#[test]
fn ambiguous_sibling_instances_are_not_exchanged() {
    let file = FileName::new();
    let mut ledger = file.open();
    let sibling = Key::new("headphones", "C:\\App\\game.exe", "id-2");
    let unknown = Key::new("headphones", "C:\\App\\game.exe", "id-3");
    for (key, initial, gain) in [(key(), 0.8, 0.5), (sibling.clone(), 0.5, 0.8)] {
        assert_eq!(
            ledger
                .plan(&key, false, initial, false, Some(gain))
                .unwrap()
                .target,
            0.4
        );
        ledger.confirm(&key, 0.4);
    }
    assert!(ledger.plan(&unknown, true, 0.4, false, None).is_none());
    assert_eq!(step(&mut ledger, &key(), 0.4, None), 0.8);
    assert_eq!(step(&mut ledger, &sibling, 0.4, None), 0.5);
}

#[test]
fn failed_write_or_restore_can_be_retried_without_lowering_the_base() {
    let file = FileName::new();
    let mut ledger = file.open();
    step(&mut ledger, &key(), 0.8, Some(0.5));
    ledger.plan(&key(), true, 0.4, false, Some(0.25));
    ledger.confirm(&key(), 0.4);
    assert_eq!(
        ledger.plan(&key(), true, 0.4, false, None).unwrap().target,
        0.8
    );
    ledger.confirm(&key(), 0.4);
    assert_eq!(step(&mut ledger, &key(), 0.4, None), 0.8);
}

#[test]
fn legacy_journal_is_preserved_and_does_not_authorise_blind_writes() {
    let file = FileName::new();
    fs::write(&file.0, r#"{"game.exe":0.9}"#).unwrap();
    let mut ledger = file.open();
    assert!(
        ledger.endpoints().is_empty(),
        "legacy records cannot be replayed"
    );
    assert!(Ledger::open(file.0.clone()).is_err());
    assert_eq!(step(&mut ledger, &key(), 0.2, None), 0.2);
    assert_eq!(step(&mut ledger, &key(), 0.2, Some(0.5)), 0.1);
    ledger.save().unwrap();
    drop(ledger);
    assert_eq!(file.open().journal.legacy.get("game.exe"), Some(&0.9));
}

#[test]
fn corrupt_journal_is_never_overwritten() {
    let file = FileName::new();
    for data in [
        r#"{"sessions":["#,
        r#"{"game.exe":1.1}"#,
        r#"{"sessions":[],"version":999}"#,
    ] {
        fs::write(&file.0, data).unwrap();
        assert!(Ledger::open(file.0.clone()).is_err());
        assert_eq!(fs::read_to_string(&file.0).unwrap(), data);
    }
}

#[test]
fn sibling_sessions_and_restarts_inherit_the_base_even_at_silence() {
    for gain in [0.0, 0.5] {
        let file = FileName::new();
        let mut ledger = file.open();
        let observed = step(&mut ledger, &key(), 0.8, Some(gain));
        ledger.save().unwrap();
        drop(ledger);
        let mut ledger = file.open();
        let mut keys = vec![key()];
        for i in 2..7 {
            let k = Key::new("headphones", "C:\\App\\game.exe", &format!("id-{i}"));
            assert!(
                ledger
                    .plan(&k, false, observed, false, Some(gain))
                    .is_none()
            );
            keys.push(k);
            ledger.save().unwrap();
        }
        drop(ledger);
        let mut ledger = file.open();
        for k in keys {
            let restore = ledger.plan(&k, false, observed, false, None).unwrap();
            assert_eq!(restore.target, 0.8);
            ledger.confirm(&k, 0.8);
        }
        assert!(ledger.endpoints().is_empty());
    }
}

#[test]
fn relative_slider_steps_change_the_effective_level_without_reapplying_gain() {
    let file = FileName::new();
    let mut ledger = file.open();
    let mut observed = step(&mut ledger, &key(), 0.8, Some(0.5));
    for delta in [0.02, 0.02, 0.02, 0.02, 0.02, -0.02, -0.02] {
        observed += delta;
        if let Some(c) = ledger.plan(&key(), true, observed, true, Some(0.5)) {
            panic!("unexpected write {} -> {}", c.observed, c.target)
        }
    }
    assert!((step(&mut ledger, &key(), observed, None) - 0.92).abs() < 1e-5);
}

#[test]
fn ramp_uses_two_checkpoints_and_recovers_exact_steps_only() {
    let file = FileName::new();
    let mut l = file.open();
    let mut now = 0.8;
    for i in 1..=50 {
        let change = l
            .plan(&key(), true, now, false, Some(1.0 - i as f32 / 100.))
            .unwrap();
        l.step().unwrap();
        now = change.target;
        l.confirm(&key(), now);
        l.step().unwrap();
    }
    assert_eq!(l.checkpoints, 1);
    drop(l);
    let mut l = file.open();
    assert_eq!(step(&mut l, &key(), now, None), 0.8);
    l.save().unwrap();
    assert_eq!(l.checkpoints, 1);
}

#[test]
fn minor_driver_rounding_does_not_compound_or_mask_zero() {
    let file = FileName::new();
    let mut l = file.open();
    let requested = l.plan(&key(), true, 0.8, false, Some(0.5)).unwrap().target;
    let actual = requested.next_up();
    l.confirm(&key(), actual);
    for _ in 0..50 {
        assert_eq!(step(&mut l, &key(), actual, Some(0.5)), actual);
    }
    assert_eq!(step(&mut l, &key(), actual, None), 0.8);
    assert!(!close(0., 0f32.next_up()));
}

#[test]
fn abandon_only_expired_absent_sessions() {
    let file = FileName::new();
    let mut l = file.open();
    step(&mut l, &key(), 0.8, Some(0.5));
    let seen = l.journal.sessions[0].seen;
    l.retire_missing(seen + EXPIRY - 1);
    assert_eq!(l.endpoints().len(), 1);
    l.retire_missing(seen + EXPIRY);
    assert!(l.endpoints().is_empty());
}

#[test]
fn legacy_levels_require_an_explicit_confirmed_choice() {
    let path = FileName::new();
    fs::write(&path.0, br#"{"old.exe":1.0}"#).unwrap();
    assert_eq!(Ledger::review(&path.0).unwrap().legacy["old.exe"], 1.);
    let mut ledger = path.open();
    assert_eq!(step(&mut ledger, &key(), 0.2, None), 0.2);
    assert!(ledger.resolve("old.exe", 0.2, |_| panic!()).is_err());
    assert!(
        ledger
            .resolve("old.exe", 1., |_| anyhow::bail!("two matches"))
            .is_err()
    );
    assert!(ledger.pending());
    ledger
        .resolve("old.exe", 1., |level| {
            assert_eq!(level, 1.);
            Ok(())
        })
        .unwrap();
    assert!(!ledger.pending());
    assert!(!path.0.exists());
}

#[test]
fn only_truncated_journals_can_be_archived_and_restarted() {
    let path = FileName::new();
    fs::write(&path.0, br#"{"version":3,"sessions":[]}"#).unwrap();
    assert!(Ledger::archive(&path.0).is_err());
    fs::write(&path.0, b"{").unwrap();
    assert!(Ledger::review(&path.0).unwrap().broken);
    Ledger::archive(&path.0).unwrap();
    assert!(!path.open().pending());
    for timestamp in now_seconds() - 2..=now_seconds() {
        let copy = path.0.with_extension(format!("json.{timestamp}.broken"));
        if let Ok(data) = fs::read(&copy) {
            assert_eq!(data, b"{");
            fs::remove_file(copy).unwrap();
            return;
        }
    }
    panic!("archive missing");
}

#[test]
fn slider_during_disk_io_uses_the_last_applied_gain_not_the_pending_one() {
    let file = FileName::new();
    let mut l = file.open();
    let k = key();
    assert_eq!(step(&mut l, &k, 0.8, Some(0.5)), 0.4);
    let change = l.plan(&k, true, 0.4, false, Some(0.25)).unwrap();
    l.step().unwrap();
    // Windows changed 40 to 41 percent before SetMasterVolume.
    l.cancel_write(&k, change);
    l.step().unwrap();
    let now = step(&mut l, &k, 0.41, Some(0.25));
    assert_eq!(now, 0.205);
    assert_eq!(step(&mut l, &k, now, None), 0.82);
    let first = l.plan(&k, true, 0.82, false, Some(0.25)).unwrap();
    l.cancel_write(&k, first);
    assert_eq!(step(&mut l, &k, 0.7, Some(0.5)), 0.35);
}
