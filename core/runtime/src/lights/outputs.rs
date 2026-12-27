//! Independent of the selected look and RGB byte order. Always mask the final
//! frame in place: removing an LED would move every later channel on the wire.
use super::{Arc, BTreeMap, Instant, Path, PathBuf, Rgb, SystemTime, entries, io, lock, write};
use std::sync::{Mutex, OnceLock};

type Overrides = BTreeMap<String, bool>;

#[derive(Default)]
pub struct Settings(BTreeMap<String, Overrides>);

impl Settings {
    pub fn enabled(&self, device: &str, output: &str, default: bool) -> bool {
        self.0
            .get(device)
            .and_then(|row| row.get(output))
            .copied()
            .unwrap_or(default)
    }

    /// Native engines expose numbered positions instead of OpenRGB connectors.
    pub fn mask_native(&self, device: &str, colors: &mut [Rgb]) {
        for n in self.disabled_leds(device) {
            if let Some(color) = colors.get_mut(n) {
                *color = Rgb(0, 0, 0);
            }
        }
    }

    pub fn disabled_leds(&self, device: &str) -> impl Iterator<Item = usize> + '_ {
        self.0
            .get(device)
            .into_iter()
            .flatten()
            .filter_map(|(name, enabled)| {
                if *enabled {
                    return None;
                }
                name.strip_prefix("led/")?.parse().ok()
            })
    }

    fn read(path: &Path) -> io::Result<Self> {
        let mut data = BTreeMap::new();
        for (device, row) in entries(path)? {
            data.insert(device, serde_json::from_value(row)?);
        }
        Ok(Self(data))
    }
}

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("rgb-outputs.json"))
}

fn change(path: &Path, device: &str, update: Option<(&str, bool)>) -> io::Result<()> {
    if device.trim().is_empty() || update.is_some_and(|(output, _)| output.is_empty()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lock(path)?;
    let mut all = entries(path)?;
    if let Some((output, on)) = update {
        let mut row: Overrides = all
            .get(device)
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        row.insert(output.to_owned(), on);
        all.insert(device.to_owned(), serde_json::to_value(row)?);
    } else {
        all.remove(device);
    }
    if serde_json::to_vec_pretty(&all)?.len() as u64 > super::MAX_FILE_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    write(path, &all)
}

#[derive(Default)]
struct Cache {
    data: Arc<Settings>,
    checked: Option<Instant>,
    stamp: Option<(SystemTime, u64)>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// Check once per process, not once per LED or frame. Keep the last valid
/// snapshot during an interrupted write or a transient file access failure.
pub fn current() -> Arc<Settings> {
    let mut state = cache().lock().unwrap();
    if state
        .checked
        .is_none_or(|t| t.elapsed() >= super::LooksCache::REFRESH)
    {
        let force = state.checked.is_none();
        state.checked = Some(Instant::now());
        if let Ok(path) = file() {
            let stamp = path
                .metadata()
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())));
            if (force || stamp != state.stamp)
                && let Ok(next) = Settings::read(&path)
            {
                state.data = Arc::new(next);
                state.stamp = stamp;
            }
        }
    }
    state.data.clone()
}

/// None restores the model defaults for just this device.
pub fn save(device: &str, update: Option<(&str, bool)>) -> io::Result<()> {
    change(&file()?, device, update)?;
    cache().lock().unwrap().checked = None;
    super::watch::changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_outputs_keep_offsets_and_can_be_restored_per_device() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outputs.json");
        change(&path, "a", Some(("led/0", false))).unwrap();
        change(&path, "a", Some(("led/99", false))).unwrap();
        change(&path, "b", Some(("led/1", false))).unwrap();
        let data = Settings::read(&path).unwrap();
        let original = [Rgb(1, 2, 3), Rgb(9, 8, 7)];
        let mut colors = original;
        assert_eq!(data.disabled_leds("a").collect::<Vec<_>>(), [0, 99]);
        data.mask_native("a", &mut colors);
        assert_eq!(colors, [Rgb(0, 0, 0), original[1]]);
        change(&path, "a", None).unwrap();
        let data = Settings::read(&path).unwrap();
        assert!(data.enabled("a", "led/0", true));
        assert!(!data.enabled("b", "led/1", true));
        std::fs::write(&path, b"{").unwrap();
        assert!(change(&path, "b", None).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"{");
    }
}
