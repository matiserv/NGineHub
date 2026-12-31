use super::*;
use ngine_core::moments::Clip;
use std::{
    fs::File,
    os::windows::io::{AsRawHandle, FromRawHandle},
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{GENERIC_READ, HANDLE},
    Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, ReOpenFile},
};

// ReOpenFile creates an independent seek cursor on the same verified file.
// Keep FILE_SHARE_READ while cached so the content cannot be replaced between ranges.
fn cursor(file: &File) -> Option<File> {
    let handle = unsafe {
        ReOpenFile(
            HANDLE(file.as_raw_handle()),
            GENERIC_READ.0,
            FILE_SHARE_READ,
            FILE_FLAGS_AND_ATTRIBUTES(0),
        )
    }
    .ok()?;
    Some(unsafe { File::from_raw_handle(handle.0) })
}
struct Entry {
    owner: String,
    id: String,
    last: Instant,
    file: File,
}
#[derive(Clone, Default)]
pub(super) struct Cache(Arc<Mutex<Vec<Entry>>>);
impl Cache {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear()
    }
    pub fn expire(&self) {
        self.0
            .lock()
            .unwrap()
            .retain(|e| e.last.elapsed() < Duration::from_secs(5));
    }
    pub fn open(&self, req: &Request, clip: Clip) -> Option<File> {
        self.expire();
        if let Some(e) = self
            .0
            .lock()
            .unwrap()
            .iter_mut()
            .find(|e| e.id == clip.id && e.owner == req.phone_id)
        {
            e.last = Instant::now();
            return cursor(&e.file);
        }
        let id = clip.id.clone();
        let file = media::open(clip)?;
        if !req.active() {
            return None;
        }
        let Some(copy) = cursor(&file) else {
            return Some(file);
        };
        let mut entries = self.0.lock().unwrap();
        entries.retain(|e| e.owner != req.phone_id);
        if entries.len() >= 4 {
            entries.remove(0);
        }
        entries.push(Entry {
            owner: req.phone_id.clone(),
            id,
            last: Instant::now(),
            file,
        });
        Some(copy)
    }
}
