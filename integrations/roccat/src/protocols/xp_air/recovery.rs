//! Raw journal for the four-part wired profile transfer. Never treat arbitrary
//! damage as our own interrupted write, even on the same USB port.
use super::{Error, SIZE, checked};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

fn path(instance: &str, index: u8) -> io::Result<PathBuf> {
    if instance.trim().is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(not(test))]
    let dir = ngine_core::device::history::pending_reports_dir()?;
    #[cfg(test)]
    let dir = std::env::temp_dir().join(format!("ngine-xp-test-{}", std::process::id()));
    let id = instance.bytes().fold(0xcbf29ce484222325u64, |sum, b| {
        (sum ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    Ok(dir.join(format!("xp-air-{id:016x}-{index}.json")))
}

pub(super) fn save(
    instance: &str,
    index: u8,
    original: &[u8; SIZE],
    next: &[u8; SIZE],
) -> Result<(), Error> {
    let write = || -> io::Result<()> {
        let path = path(instance, index)?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp)?;
        let result = (|| -> io::Result<()> {
            serde_json::to_writer(&mut file, &(instance, original.as_slice(), next.as_slice()))?;
            file.flush()?;
            file.sync_all()?;
            drop(file);
            ngine_core::atomic_file::replace(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    };
    write().map_err(|_| Error::Unavailable)
}

pub(super) fn clear(instance: &str, index: u8) {
    if let Ok(path) = path(instance, index) {
        let _ = fs::remove_file(path);
    }
}

pub(super) fn matches_update(
    current: &[u8; SIZE],
    original: &[u8; SIZE],
    next: &[u8; SIZE],
) -> bool {
    current
        .chunks(25)
        .zip(original.chunks(25))
        .zip(next.chunks(25))
        .all(|((actual, before), after)| actual == before || actual == after)
}

pub(super) fn previous(instance: &str, index: u8, current: &[u8; SIZE]) -> Option<[u8; SIZE]> {
    use std::io::Read;
    let file = fs::File::open(path(instance, index).ok()?).ok()?;
    if file.metadata().ok()?.len() > 8192 {
        return None;
    }
    let (owner, before, after): (String, Vec<u8>, Vec<u8>) =
        serde_json::from_reader(file.take(8192)).ok()?;
    if owner != instance {
        return None;
    }
    let before = checked(before.try_into().ok()?, index).ok()?;
    let after = checked(after.try_into().ok()?, index).ok()?;
    matches_update(current, &before, &after).then_some(before)
}
