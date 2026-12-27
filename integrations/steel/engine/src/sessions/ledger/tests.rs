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
    // Nowa pozycja w czasie zmiany balansu jest bazą bez dzielenia przez gain.
    assert_eq!(step(&mut ledger, &key(), 0.6, Some(0.25)), 0.15);
    assert_eq!(step(&mut ledger, &key(), 0.15, Some(0.5)), 0.3);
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
