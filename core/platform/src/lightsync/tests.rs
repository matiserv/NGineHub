use super::*;
use registry::{PREVIOUS, value};
use windows::core::PCWSTR;

const DEFAULT: PCWSTR = PCWSTR::null();
const UNRELATED: PCWSTR = w!("Unrelated");

// Only private, randomly named HKCU test keys, with no relation to SDK
// discovery. No administrator privileges and no system folder writes.
fn fixture() -> (tempfile::TempDir, Provider) {
    let dir = tempfile::tempdir().unwrap();
    let id = dir.path().file_name().unwrap().to_string_lossy();
    let provider = Provider {
        dir: dir.path().join("test"),
        registry: ["x86", "x64"]
            .map(|arch| Entry::test(format!(r"Software\NGineHub.LED.Test.{id}.{arch}"))),
    };
    (dir, provider)
}

#[test]
fn embedded_providers_match_the_requested_machine_and_are_dlls() {
    for ((_, bytes), machine) in FILES.iter().zip([0x014c, 0x8664]) {
        assert_eq!(&bytes[..2], b"MZ");
        let p = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
        assert_eq!(&bytes[p..p + 4], b"PE\0\0");
        assert_eq!(u16::from_le_bytes([bytes[p + 4], bytes[p + 5]]), machine);
        assert!(bytes[p + 23] & 0x20 != 0);
        for export in [
            "LogiLedInit",
            "LogiLedSetLightingForTargetZone",
            "LogiLedShutdown",
        ] {
            assert!(bytes.windows(export.len()).any(|w| w == export.as_bytes()));
        }
    }
}

#[test]
fn refuses_a_preexisting_foreign_directory_without_touching_its_files() {
    let (_temp, p) = fixture();
    fs::create_dir(&p.dir).unwrap();
    let foreign = p.dir.join(FILES[0].0);
    fs::write(&foreign, b"not ours").unwrap();
    assert_eq!(p.status().unwrap(), Status::Conflict);
    assert_eq!(p.enable().unwrap_err().kind(), ErrorKind::AlreadyExists);
    p.disable().unwrap();
    assert_eq!(fs::read(foreign).unwrap(), b"not ours");
}

#[test]
fn both_views_toggle_together_and_locked_files_can_be_retried() {
    let (_temp, p) = fixture();
    assert_eq!(p.status().unwrap(), Status::Off);
    p.enable().unwrap();
    assert_eq!(p.status().unwrap(), Status::On);
    assert!(p.enable().is_err());
    let file = p.dir.join(FILES[0].0);
    let held = File::options()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    assert!(p.disable().is_err());
    drop(held);
    assert_eq!(p.status().unwrap(), Status::On);
    fs::write(&file, b"old version").unwrap();
    assert_eq!(p.status().unwrap(), Status::Update);
    fs::remove_file(file).unwrap();
    assert_eq!(p.status().unwrap(), Status::Partial);
    p.disable().unwrap();
    assert!(!p.dir.exists());
    assert_eq!(p.status().unwrap(), Status::Off);
    p.enable().unwrap();
    p.disable().unwrap();
    assert_eq!(p.status().unwrap(), Status::Off);
}

#[test]
fn a_new_owner_is_never_removed_and_a_conflict_rolls_back_both_views() {
    let (_temp, p) = fixture();
    let other = p.dir.with_file_name("other-provider");
    let ours = p.dir.join(FILES[1].0);
    p.enable().unwrap();
    p.registry[1].test_write(DEFAULT, Some(&value(&other)));
    assert_eq!(p.status().unwrap(), Status::Partial);
    p.disable().unwrap();
    assert_eq!(p.status().unwrap(), Status::Conflict);
    assert!(p.enable().is_err());
    assert!(!p.dir.exists());
    // Simulate another writer registering between the preflight and commit.
    {
        let tx = Transaction::new().unwrap();
        p.registry[0].create(&tx, &p.dir.join(FILES[0].0)).unwrap();
        assert_eq!(
            p.registry[1].create(&tx, &ours).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
    }
    assert_eq!(p.registry[0].test_read(DEFAULT), None);
    assert_eq!(p.registry[1].test_read(DEFAULT), Some(value(&other)));
}

fn register_ghub(p: &Provider, mask: usize) -> [PathBuf; 2] {
    let paths = GHUB.map(|file| {
        p.dir
            .with_file_name("LGHUB")
            .join("sdks")
            .join(file.to_ascii_uppercase())
    });
    let tx = Transaction::new().unwrap();
    for (i, path) in paths.iter().enumerate() {
        if mask & (1 << i) != 0 {
            p.registry[i].create(&tx, path).unwrap();
        }
    }
    tx.commit().unwrap();
    paths
}

#[test]
fn ghub_defaults_round_trip_in_each_view_including_original_case_and_unrelated_values() {
    for mask in 1..=3 {
        let (_temp, p) = fixture();
        let originals = register_ghub(&p, mask);
        for (i, entry) in p.registry.iter().enumerate() {
            if mask & (1 << i) != 0 {
                entry.test_write(UNRELATED, Some(&[65, 0]));
            }
        }
        assert_eq!(p.status().unwrap(), Status::GHub);
        p.enable().unwrap();
        assert_eq!(p.status().unwrap(), Status::OnWithBackup);
        assert!(p.enable().is_err());
        for (i, (entry, file, _)) in p.slots().enumerate() {
            assert_eq!(entry.test_read(DEFAULT), Some(value(&file)));
            let original = (mask & (1 << i) != 0).then(|| value(&originals[i]));
            assert_eq!(entry.test_read(PREVIOUS), original);
        }
        // The only state available to the next invocation is the installation
        // folder and the two registry locations.
        let reopened = Provider {
            dir: p.dir,
            registry: p.registry,
        };
        reopened.disable().unwrap();
        assert_eq!(reopened.status().unwrap(), Status::GHub);
        for (i, entry) in reopened.registry.iter().enumerate() {
            assert_eq!(entry.test_read(PREVIOUS), None);
            if mask & (1 << i) != 0 {
                assert_eq!(entry.test_read(DEFAULT), Some(value(&originals[i])));
                assert_eq!(entry.test_read(UNRELATED), Some(vec![65, 0]));
            } else {
                assert!(entry.test_read(DEFAULT).is_none());
            }
        }
        reopened.enable().unwrap();
        reopened.disable().unwrap();
        assert!(!reopened.dir.exists());
        assert_eq!(reopened.status().unwrap(), Status::GHub);
    }
}

#[test]
fn changed_default_wins_over_the_backup_and_other_view_still_restores() {
    let (_temp, p) = fixture();
    let originals = register_ghub(&p, 3);
    p.enable().unwrap();
    let newer = value(&p.dir.with_file_name("updated-provider"));
    p.registry[0].test_write(DEFAULT, Some(&newer));
    assert_eq!(p.status().unwrap(), Status::Partial);
    p.disable().unwrap();
    assert_eq!(p.registry[0].test_read(DEFAULT), Some(newer));
    assert_eq!(p.registry[1].test_read(DEFAULT), Some(value(&originals[1])));
    assert!(p.registry.iter().all(|e| e.test_read(PREVIOUS).is_none()));
    assert_eq!(p.status().unwrap(), Status::Conflict);
}

#[test]
fn missing_or_corrupt_backup_and_locked_files_do_not_partly_restore_ghub() {
    let (_temp, p) = fixture();
    let originals = register_ghub(&p, 3);
    p.enable().unwrap();
    let held = File::open(p.dir.join(FILES[1].0)).unwrap();
    assert!(p.disable().is_err());
    drop(held);
    for invalid in [
        None,
        Some(value(&originals[0])),
        Some(value(&p.dir.join("unknown.dll"))),
    ] {
        p.registry[1].test_write(PREVIOUS, invalid.as_deref());
        assert_eq!(p.status().unwrap(), Status::RecoveryRequired);
        assert_eq!(p.disable().unwrap_err().kind(), ErrorKind::InvalidData);
        // The backup can also change after the status check, in which
        // case failure in the second view must roll back the first.
        {
            let tx = Transaction::new().unwrap();
            let mut slots = p.slots();
            let (entry, path, ghub) = slots.next().unwrap();
            entry.disable(&tx, &path, &ghub, Some(true)).unwrap();
            let (entry, path, ghub) = slots.next().unwrap();
            assert!(entry.disable(&tx, &path, &ghub, Some(true)).is_err());
        }
        for (entry, file, _) in p.slots() {
            assert_eq!(entry.test_read(DEFAULT), Some(value(&file)));
            assert!(file.exists());
        }
        assert_eq!(
            p.registry[0].test_read(PREVIOUS),
            Some(value(&originals[0]))
        );
    }
    p.registry[1].test_write(PREVIOUS, Some(&value(&originals[1])));
    p.disable().unwrap();
    assert_eq!(p.status().unwrap(), Status::GHub);
}

#[test]
fn orphaned_entries_can_recover_but_an_unrecognized_folder_is_never_cleaned() {
    let (_temp, p) = fixture();
    let originals = register_ghub(&p, 3);
    p.enable().unwrap();
    let owner = p.dir.join("owner");
    for invalid in [MARKERS[0], MARKERS[1], b"unknown"] {
        fs::write(&owner, invalid).unwrap();
        assert_eq!(p.status().unwrap(), Status::RecoveryRequired);
        assert!(p.disable().is_err());
        assert_eq!(fs::read(&owner).unwrap(), invalid);
    }
    fs::remove_file(owner).unwrap();
    assert_eq!(p.status().unwrap(), Status::RecoveryRequired);
    assert!(p.disable().is_err());
    for (name, _) in FILES {
        fs::remove_file(p.dir.join(name)).unwrap();
    }
    fs::remove_dir(&p.dir).unwrap();
    assert_eq!(p.status().unwrap(), Status::Partial);
    p.disable().unwrap();
    assert_eq!(p.status().unwrap(), Status::GHub);
    for (entry, original) in p.registry.iter().zip(originals) {
        assert_eq!(entry.test_read(DEFAULT), Some(value(&original)));
        assert!(entry.test_read(PREVIOUS).is_none());
    }
}

/// Windows can shut down registry transactions until the next restart.
#[test]
fn the_same_rules_hold_without_registry_transactions() {
    registry::NO_TRANSACTIONS.set(true);
    both_views_toggle_together_and_locked_files_can_be_retried();
    a_new_owner_is_never_removed_and_a_conflict_rolls_back_both_views();
    ghub_defaults_round_trip_in_each_view_including_original_case_and_unrelated_values();
    changed_default_wins_over_the_backup_and_other_view_still_restores();
    missing_or_corrupt_backup_and_locked_files_do_not_partly_restore_ghub();
    orphaned_entries_can_recover_but_an_unrecognized_folder_is_never_cleaned();
    backup_collision_or_wrong_sdk_path_rolls_back_a_staged_ghub_switch();

    // A value written by someone else in the meantime survives the undo.
    let (_temp, p) = fixture();
    let newer = value(&p.dir.with_file_name("updated-provider"));
    let tx = Transaction::new().unwrap();
    let file = p.dir.join(FILES[0].0);
    p.registry[0].create(&tx, &file).unwrap();
    p.registry[1].create(&tx, &file).unwrap();
    p.registry[0].test_write(DEFAULT, Some(&newer));
    drop(tx);
    assert_eq!(p.registry[0].test_read(DEFAULT), Some(newer));
    assert_eq!(p.registry[1].test_read(DEFAULT), None);
}

#[test]
fn backup_collision_or_wrong_sdk_path_rolls_back_a_staged_ghub_switch() {
    let (_temp, p) = fixture();
    let originals = register_ghub(&p, 3);
    let mut extra = value(&originals[1]);
    extra.extend([65, 0]);
    for bad in [extra, value(&originals[0]), value(&p.dir.join(GHUB[1]))] {
        p.registry[1].test_write(DEFAULT, Some(&bad));
        assert_eq!(p.status().unwrap(), Status::Conflict);
        assert!(p.enable().is_err());
    }
    p.registry[1].test_write(DEFAULT, Some(&value(&originals[1])));
    assert_eq!(p.status().unwrap(), Status::GHub);
    p.registry[1].test_write(PREVIOUS, Some(&[65, 0]));
    assert_eq!(p.status().unwrap(), Status::Conflict);
    {
        let tx = Transaction::new().unwrap();
        let mut slots = p.slots();
        let (entry, path, ghub) = slots.next().unwrap();
        assert!(entry.enable(&tx, &path, &ghub).unwrap());
        let (entry, path, ghub) = slots.next().unwrap();
        assert!(entry.enable(&tx, &path, &ghub).is_err());
    }
    assert_eq!(p.registry[0].test_read(PREVIOUS), None);
    assert_eq!(p.registry[1].test_read(PREVIOUS), Some(vec![65, 0]));
    for (entry, original) in p.registry.iter().zip(originals) {
        assert_eq!(entry.test_read(DEFAULT), Some(value(&original)));
    }
}
