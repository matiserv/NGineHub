//! The companion has no audio or HID owner. Its only trigger is EOF on a
//! private pipe, including abrupt termination of the engine that owns it.
use crate::{sessions, wasapi};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};
use steelngine_core::ipc;

fn path(name: &str) -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!("audiongine-{name}.state")))
}

fn lock() -> io::Result<File> {
    let f = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path("owner")?)?;
    f.try_lock().map_err(io::Error::from)?;
    Ok(f)
}

pub struct Guard {
    _lock: File,
    child: Child,
}
impl Guard {
    pub fn begin() -> io::Result<Self> {
        let lock = wait_for_owner(lock, || {
            std::thread::sleep(std::time::Duration::from_millis(100))
        })
        .ok_or(io::ErrorKind::WouldBlock)?;
        let child = Command::new(std::env::current_exe()?)
            .arg("--audio-recovery-pipe")
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { _lock: lock, child })
    }
    pub fn finish(mut self) {
        if let Some(mut pipe) = self.child.stdin.take() {
            let _ = pipe.write_all(b"Q");
        }
        let _ = self.child.wait();
    }
}

pub fn watch() {
    if io::stdin().read_exact(&mut [0u8]).is_err() {
        // The OS may close the pipe before the other handles. A restarted
        // engine takes recovery responsibility itself if it wins the lock.
        for _ in 0..20 {
            if recover_if_idle() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

pub fn recover_if_idle() -> bool {
    if ipc::is_apart() {
        return true;
    }
    let Ok(_lock) = lock() else { return false };
    wasapi::init_thread();
    restore();
    true
}

/// Wait for the retiring owner and its companion to release the file lock.
/// The application may disappear after this check, so a failed read, a busy
/// owner or unconfirmed restoration must be visible to the uninstaller.
pub fn before_removal() -> bool {
    if ipc::is_apart() {
        return true;
    }
    let Some(_owner) = wait_for_owner(lock, || {
        std::thread::sleep(std::time::Duration::from_millis(100))
    }) else {
        return false;
    };
    wasapi::init_thread();
    let settled = sessions::recover();
    crate::app::restore_roles();
    settled && !["output", "input", "mute"].into_iter().any(pending)
}

fn wait_for_owner<T>(
    mut acquire: impl FnMut() -> io::Result<T>,
    mut pause: impl FnMut(),
) -> Option<T> {
    for attempt in 0..=20 {
        if let Ok(guard) = acquire() {
            return Some(guard);
        }
        if attempt != 20 {
            pause();
        }
    }
    None
}

pub fn pending(name: &str) -> bool {
    !ipc::is_apart() && path(name).and_then(|p| p.try_exists()).unwrap_or(true)
}

pub fn restore() {
    if !crate::audio() || ipc::is_apart() {
        return;
    }
    sessions::recover();
    crate::app::restore_roles();
}

pub fn save(name: &str, record: &impl serde::Serialize) -> io::Result<()> {
    if ipc::is_apart() {
        return Ok(());
    }
    let file = path(name)?;
    let temp = file.with_extension("state.tmp");
    let mut writer = File::create(&temp)?;
    writer.write_all(&serde_json::to_vec(record)?)?;
    writer.sync_all()?;
    drop(writer);
    ngine_core::atomic_file::replace(temp, file)
}
pub fn load<T: serde::de::DeserializeOwned>(name: &str) -> io::Result<Option<T>> {
    if ipc::is_apart() {
        return Ok(None);
    }
    match fs::read(path(name)?) {
        Ok(data) => serde_json::from_slice::<T>(&data)
            .map(Some)
            .map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
pub fn clear(name: &str) {
    if !ipc::is_apart()
        && let Ok(file) = path(name)
    {
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_check_waits_for_the_companion_but_can_report_a_busy_owner() {
        let mut pauses = 0;
        let mut tries = 0;
        let acquire = || {
            tries += 1;
            if tries < 3 {
                Err(io::Error::other("busy"))
            } else {
                Ok(42)
            }
        };
        assert_eq!(wait_for_owner(acquire, || pauses += 1), Some(42));
        assert_eq!(pauses, 2);
        pauses = 0;
        let busy = || Err::<(), _>(io::Error::other("busy"));
        assert!(wait_for_owner(busy, || pauses += 1).is_none());
        assert_eq!(pauses, 20);
    }
}
