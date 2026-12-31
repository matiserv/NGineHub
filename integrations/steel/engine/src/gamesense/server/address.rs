//! GameSense discovery is shared by all sessions on the computer. Only the
//! instance holding the lease may publish a port or restore its predecessor.
use super::*;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

const BACKUP: &str = "coreProps.przed-steelngine.json";

pub(super) struct AddressFile {
    path: PathBuf,
    original: Option<Vec<u8>>,
    ours: Vec<u8>,
    _lease: File,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        value => value?,
    };
    let mut bytes = Vec::new();
    file.take(BODY_LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= BODY_LIMIT as usize,
        "za duży plik coreProps.json"
    );
    Ok(Some(bytes))
}

fn save(path: &Path, bytes: &[u8], expected: Option<&[u8]>) -> Result<()> {
    let mut next =
        tempfile::NamedTempFile::new_in(path.parent().context("brak folderu GameSense")?)?;
    next.write_all(bytes)?;
    next.as_file().sync_all()?;
    if let Some(expected) = expected {
        ensure!(
            read(path)?.as_deref() == Some(expected),
            "zmieniono plik coreProps.json"
        );
        next.persist(path)?;
    } else {
        next.persist_noclobber(path)?;
    }
    Ok(())
}

fn document(port: u16) -> Vec<u8> {
    json!({ "address": format!("127.0.0.1:{port}"), "steelngine": true })
        .to_string()
        .into_bytes()
}

fn stale(bytes: &[u8]) -> bool {
    // Match the exact file emitted by this and previous versions. A vendor
    // entry containing our name or an unrelated flag must round-trip intact.
    let Ok(data) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    data["address"]
        .as_str()
        .and_then(|s| s.strip_prefix("127.0.0.1:"))
        .and_then(|s| s.parse::<u16>().ok())
        .is_some_and(|port| port != 0 && bytes == document(port))
}

impl AddressFile {
    pub(super) fn replace(path: &Path, port: u16) -> Result<Self> {
        fs::create_dir_all(path.parent().context("brak folderu GameSense")?)?;
        // Windows closes and deletes the private lock even after a crash.
        let lease = File::options()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(path.with_file_name("coreProps.steelngine.lock"))
            .context("plik adresu GameSense jest zajęty lub niedostępny")?;
        let backup = path.with_file_name(BACKUP);
        let current = read(path)?;
        let saved = read(&backup)?;
        let original = if current.as_deref().is_some_and(stale) {
            saved
        } else {
            // A crash between saving the backup and publishing the address
            // can leave two identical files. Never overwrite another backup.
            if saved.is_some() {
                ensure!(current == saved, "istnieje inna kopia coreProps.json");
            } else if let Some(bytes) = &current {
                save(&backup, bytes, None).context("nie mogę zapisać kopii coreProps.json")?;
            }
            current.clone()
        };
        let ours = document(port);
        save(path, &ours, current.as_deref()).context("nie mogę zapisać coreProps.json")?;
        Ok(Self {
            path: path.into(),
            original,
            ours,
            _lease: lease,
        })
    }

    pub(super) fn owns(&self) -> Result<bool> {
        Ok(read(&self.path)?.as_ref() == Some(&self.ours))
    }

    pub(super) fn restore(&self) -> Result<()> {
        // A newer GG entry takes precedence. A failed restore leaves the
        // original backup intact for recovery on the next launch.
        if self.owns()? {
            if let Some(bytes) = &self.original {
                save(&self.path, bytes, Some(&self.ours))?;
            } else {
                fs::remove_file(&self.path)?;
            }
        }
        let backup = self.path.with_file_name(BACKUP);
        if self.original.is_some() && read(&backup)? == self.original {
            fs::remove_file(backup)?;
        }
        Ok(())
    }
}
