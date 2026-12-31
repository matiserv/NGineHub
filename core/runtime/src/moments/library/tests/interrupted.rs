//! Launch a second copy of this test binary against an isolated library.
//! process::exit bypasses destructors, including RAII-based temporary cleanup.
use super::*;

const CHILD: &str = "NGINE_TEST_INTERRUPTED_JOB";
const CODE: i32 = 89;

pub(in super::super) fn interrupt(phase: &str) {
    if std::env::var(CHILD).as_deref() == Ok(phase) {
        std::process::exit(CODE);
    }
}

fn launch(root: &Path, phase: &str) {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "moments::library::tests::interrupted::writer",
            "--nocapture",
        ])
        .current_dir(root)
        .env(CHILD, phase)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(CODE),
        "{phase}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn writer() {
    let Ok(phase) = std::env::var(CHILD) else {
        return;
    };
    let root = std::env::current_dir().unwrap();
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("test-moments-interrupt-")
    );
    let game = sample(&root);
    let clip = list(&root).unwrap().remove(0);
    match phase.as_str() {
        "export" => {
            export(&root, &clip.id, &Edit::new(&clip), |_, mp4, _| {
                fs::write(mp4, b"unfinished render").unwrap();
                std::process::exit(CODE);
            })
            .unwrap();
        }
        "erase" => delete(&root, &clip.id).unwrap(),
        _ => {
            publish(&root, &game, draft(), |mp4, jpg| {
                fs::write(mp4, b"unfinished capture").unwrap();
                interrupt("encode");
                fake_files(mp4, jpg)
            })
            .unwrap();
        }
    }
    panic!("writer did not reach crash point {phase}");
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("test-moments-interrupt-")
        .tempdir()
        .unwrap();
    let root = dir.path();
    publish(root, &sample(root), draft(), fake_files).unwrap();
    dir
}

#[test]
fn abort_before_journal_publication_leaves_no_files() {
    let dir = fixture();
    let root = dir.path();
    let before = list(root).unwrap();
    launch(root, "reserve");
    assert_eq!(fs::read_dir(sample(root).folder).unwrap().count(), 2);
    assert_eq!(list(root).unwrap(), before);
}

#[test]
fn abort_before_index_commit_keeps_the_existing_pair_and_cleans_only_ours() {
    for phase in ["persist", "encode", "export", "movie", "poster"] {
        let dir = fixture();
        let root = dir.path();
        let before = list(root).unwrap();
        let folder = sample(root).folder;
        let foreign = folder.join(".moments-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.mp4");
        fs::write(&foreign, b"foreign").unwrap();
        launch(root, phase);
        assert!(fs::read_dir(&folder).unwrap().count() > 3);
        recover(root).unwrap();
        recover(root).unwrap();
        assert_eq!(list(root).unwrap(), before);
        assert_eq!(fs::read(&before[0].movie).unwrap(), b"test video bytes");
        assert_eq!(fs::read(&foreign).unwrap(), b"foreign");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
    }
}

#[test]
fn committed_save_survives_crash_and_pending_retirement_finishes() {
    let dir = fixture();
    let root = dir.path();
    let mut entries = index(root).unwrap();
    entries[0].clip.bytes = 1 << 30;
    commit(root, &entries).unwrap();
    configure(
        root,
        &Config {
            auto_delete: true,
            limit_gb: 1,
            ..Default::default()
        },
    )
    .unwrap();
    launch(root, "committed");
    let clips = list(root).unwrap();
    assert_eq!(clips.len(), 1);
    assert_ne!(clips[0].id, entries[0].clip.id);
    assert!(entries[0].clip.movie.exists());
    recover(root).unwrap();
    assert!(clips[0].movie.exists() && clips[0].poster.exists());
    assert!(!entries[0].clip.movie.exists() && !entries[0].clip.poster.exists());
    launch(root, "erase");
    recover(root).unwrap();
    assert!(list(root).unwrap().is_empty());
    assert_eq!(fs::read_dir(sample(root).folder).unwrap().count(), 0);
}

#[test]
fn concurrent_recovery_skips_live_writer_and_protects_replacements() {
    let dir = fixture();
    let root = dir.path();
    let game = sample(root);
    publish(root, &game, draft(), |mp4, jpg| {
        fake_files(mp4, jpg)?;
        recover(root)?;
        assert!(mp4.is_file() && jpg.is_file());
        Ok(())
    })
    .unwrap();
    launch(root, "movie");
    let entries = list(root).unwrap();
    let orphan = fs::read_dir(&game.folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.extension().is_some_and(|s| s == "mp4") && !entries.iter().any(|e| e.movie == *p)
        })
        .unwrap();
    fs::rename(&orphan, game.folder.join("moved.mp4")).unwrap();
    fs::write(&orphan, b"test video bytes").unwrap();
    recover(root).unwrap();
    assert!(orphan.exists(), "same contents but a different file ID");
    assert_eq!(list(root).unwrap(), entries);
}
