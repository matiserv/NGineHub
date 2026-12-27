//! A device-side write and a physical dial can change the same register.
//! Samples straddling a local write cannot be interpreted as dial motion.
use super::{Setting, Settings};
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};

pub type Reader = Box<dyn FnMut() -> Option<i16>>;

static WRITES: LazyLock<Mutex<BTreeMap<String, (u64, u32)>>> = LazyLock::new(Mutex::default);

#[must_use]
pub struct Edit(String);

pub fn writing(instance: &str, before: &Settings, after: &Settings) -> Option<Edit> {
    if before.value(Setting::GameChatBalance) == after.value(Setting::GameChatBalance) {
        return None;
    }
    let mut records = WRITES.lock().unwrap();
    let record = records.entry(instance.into()).or_default();
    record.1 += 1;
    Some(Edit(instance.into()))
}

impl Drop for Edit {
    fn drop(&mut self) {
        let mut records = WRITES.lock().unwrap();
        let record = records.get_mut(&self.0).unwrap();
        record.0 = record.0.wrapping_add(1);
        record.1 -= 1;
    }
}

pub fn revision(instance: &str) -> Option<u64> {
    let (version, busy) = WRITES
        .lock()
        .unwrap()
        .get(instance)
        .copied()
        .unwrap_or_default();
    (busy == 0).then_some(version)
}

#[test]
fn local_edits_invalidate_only_the_selected_dial() {
    use super::{Input, Origin, Storage, Unit, Value};
    let key = Setting::GameChatBalance;
    let a = Settings::new(Storage::Device, Origin::Device)
        .with(key, Input::range(0, 0..=10, 1, Unit::Level));
    let mut b = a.clone();
    assert!(b.set(key, Value::Number(10)));
    let previous = revision("mix-a");
    let pending = writing("mix-a", &a, &b);
    assert_eq!(revision("mix-a"), None);
    assert_eq!(revision("mix-b"), Some(0));
    drop(pending);
    assert_ne!(previous, revision("mix-a"));
    assert!(writing("mix-a", &a, &a).is_none());
}
