//! Mapowanie v2 w prywatnym katalogu czasu działania użytkownika.
//! Blokada znika razem z procesem, nawet po awarii silnika.
use super::WORDS;
use memmap2::{MmapOptions, MmapRaw};
use rustix::fs::OFlags;
use sha2::{Digest, Sha256};
use std::fs::{File, TryLockError};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;

pub(super) struct Section {
    view: MmapRaw,
    // Tylko nadawca trzyma blokadę do końca życia sekcji.
    owner: Option<(File, PathBuf)>,
}

impl Section {
    pub(super) fn create(key: &str) -> Option<Self> {
        Self::map(key, true)
    }

    pub(super) fn open(key: &str) -> Option<Self> {
        Self::map(key, false)
    }

    fn map(key: &str, write: bool) -> Option<Self> {
        let digest = Sha256::digest(key.as_bytes());
        let id = u128::from_be_bytes(digest[..16].try_into().ok()?);
        let path = ngine_platform::runtime_dir()
            .ok()?
            .join(format!("live-v2-{id:032x}"));
        let file = File::options()
            .read(true)
            .write(true)
            .mode(0o600)
            .create(write)
            .truncate(false)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(&path)
            .ok()?;
        let info = file.metadata().ok()?;
        if !info.is_file()
            || info.nlink() != 1
            || info.mode() & 0o077 != 0
            || info.uid() != rustix::process::geteuid().as_raw()
        {
            return None;
        }
        let bytes = WORDS * size_of::<AtomicU32>();
        if write {
            file.try_lock().ok()?;
            // Poprzedni właściciel mógł usunąć nazwę między open a try_lock.
            let named = path.symlink_metadata().ok()?;
            if named.ino() != info.ino() || named.dev() != info.dev() {
                return None;
            }
            if info.len() == 0 {
                file.set_len(bytes as u64).ok()?;
            }
        } else if !matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)) {
            return None;
        }
        if file.metadata().ok()?.len() != bytes as u64 {
            return None;
        }
        let view = MmapOptions::new().len(bytes).map_raw(&file).ok()?;
        let section = Self {
            view,
            owner: write.then_some((file, path)),
        };
        Some(section)
    }

    pub(super) fn words(&self) -> &[AtomicU32] {
        // SAFETY: mapujemy od początku strony dokładnie WORDS słów. Żaden
        // uczestnik nigdy nie skraca pliku i każdy używa wyłącznie atomików.
        unsafe { std::slice::from_raw_parts(self.view.as_ptr().cast(), WORDS) }
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        if let Some((_, path)) = &self.owner {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        config::Rgb,
        live::{Frame, Publisher, latest},
    };

    #[test]
    fn child_reads_the_parent_frame_and_stale_frames_die_with_the_writer() {
        const CHILD_KEY: &str = "NGINE_TEST_PARENT_FRAME";
        let frame = Frame {
            keys: vec![(3, Rgb(1, 2, 3))],
            zones: vec![Rgb(2, 3, 4)],
        };
        if let Ok(key) = std::env::var(CHILD_KEY) {
            assert_eq!(latest(&key), Some(frame.clone()));
            let orphan = format!("{key}/orphan");
            let mut writer = Publisher::new(&orphan);
            writer.publish(&frame);
            assert_eq!(latest(&orphan), Some(frame));
            // Symulacja utraty procesu bez wykonania destruktorów.
            std::mem::forget(writer);
            return;
        }

        let key = format!("test/{}/shared", std::process::id());
        let mut writer = Publisher::new(&key);
        writer.publish(&frame);
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "live::linux::tests::child_reads_the_parent_frame_and_stale_frames_die_with_the_writer"])
            .env(CHILD_KEY, &key).output().unwrap();
        assert!(result.status.success(), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        let orphan = format!("{key}/orphan");
        assert_eq!(latest(&orphan), None);
        let mut replacement = Publisher::new(&orphan);
        assert_eq!(latest(&orphan), None);
        replacement.publish(&frame);
        assert_eq!(latest(&orphan), Some(frame));
    }
}
