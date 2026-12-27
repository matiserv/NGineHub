//! Największa częstotliwość klatek wybrana dla jednego egzemplarza. To górna
//! granica: urządzenie nigdy nie dostaje klatek częściej, niż znosi.
use super::{Arc, Duration, Instant, Path, PathBuf, SystemTime, entries, io, lock, write};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock, PoisonError},
};

const FIELD: &str = "rate";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rate {
    /// Tyle, ile zaleca sterownik urządzenia.
    #[default]
    Auto,
    Hz30,
    Hz60,
    Hz120,
}

impl Rate {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Hz30, Self::Hz60, Self::Hz120];

    pub const fn hz(self) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Hz30 => Some(30),
            Self::Hz60 => Some(60),
            Self::Hz120 => Some(120),
        }
    }

    fn wanted(self) -> Option<Duration> {
        self.hz().map(|hz| Duration::from_secs(1) / hz)
    }

    /// Przerwa między klatkami urządzenia, które znosi najwyżej `shortest`,
    /// a bez wyboru użytkownika dostaje je co `usual`.
    pub fn interval(self, shortest: Duration, usual: Duration) -> Duration {
        self.wanted().unwrap_or(usual).max(shortest)
    }

    /// Wybory, które coś zmieniają. Sam `Auto` oznacza, że nie ma czego
    /// pokazywać. `shortest` podaje `pacing::stats`.
    pub fn choices(shortest: Duration) -> impl Iterator<Item = Self> {
        // 1/120 s zaokrąglona do mikrosekund nadal pozwala na 120 Hz.
        let limit = shortest.saturating_sub(Duration::from_micros(1));
        let mut all = Self::ALL.into_iter();
        std::iter::from_fn(move || {
            all.by_ref()
                .find(|rate| rate.wanted().is_none_or(|wanted| wanted >= limit))
        })
    }
}

#[derive(Default)]
pub struct Settings(BTreeMap<String, Rate>);

impl Settings {
    /// `device` to klucz z `lights::key`.
    pub fn rate(&self, device: &str) -> Rate {
        self.0.get(device).copied().unwrap_or_default()
    }

    /// Nieznana wartość, np. z nowszej wersji, znaczy tyle co jej brak.
    fn read(path: &Path) -> io::Result<Self> {
        let known = entries(path)?.into_iter().filter_map(|(device, row)| {
            let hz = row.get(FIELD)?.as_u64()?;
            let rate = Rate::ALL.into_iter().find(|rate| {
                let own = rate.hz();
                own.is_some_and(|own| u64::from(own) == hz)
            })?;
            Some((device, rate))
        });
        Ok(Self(known.collect()))
    }
}

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("rgb-rates.json"))
}

/// Pól, których nie znamy, nie ruszamy.
fn change(path: &Path, device: &str, rate: Rate) -> io::Result<()> {
    if device.trim().is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lock(path)?;
    let mut all = entries(path)?;
    let mut row = match all.remove(device) {
        Some(Value::Object(row)) => row,
        _ => Map::new(),
    };
    match rate.hz() {
        Some(hz) => row.insert(FIELD.to_owned(), hz.into()),
        None => row.remove(FIELD),
    };
    if !row.is_empty() {
        all.insert(device.to_owned(), Value::Object(row));
    }
    write(path, &all)
}

#[derive(Default)]
struct Cache {
    data: Arc<Settings>,
    checked: Option<Instant>,
    stamp: Option<(SystemTime, u64)>,
}

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    cache.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Jeden odczyt na proces, a nie na urządzenie. Po błędzie zostaje ostatni
/// poprawny wybór.
pub fn current() -> Arc<Settings> {
    let mut state = cache();
    let is_old = |at: Instant| at.elapsed() >= super::LooksCache::REFRESH;
    if state.checked.is_none_or(is_old) {
        let force = state.checked.is_none();
        state.checked = Some(Instant::now());
        if let Ok(path) = file() {
            let stamp = super::watch::stamp(&path);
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

/// `Auto` usuwa wybór. Działa od następnej klatki.
pub fn save(device: &str, rate: Rate) -> io::Result<()> {
    change(&file()?, device, rate)?;
    cache().checked = None;
    super::watch::changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pacing;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_choice_never_exceeds_what_the_device_can_take() {
        let interval = |rate: Rate| rate.interval(pacing::FASTEST, 24 * MS);
        assert_eq!(interval(Rate::Auto), 24 * MS);
        assert_eq!(interval(Rate::Hz30), Duration::from_secs(1) / 30);
        assert_eq!(interval(Rate::Hz120), pacing::FASTEST);
        for rate in Rate::ALL {
            assert_eq!(rate.interval(60 * MS, 60 * MS), 60 * MS);
        }
    }

    #[test]
    fn only_choices_that_change_something_are_offered() {
        let choices = |shortest| Rate::choices(shortest).collect::<Vec<_>>();
        assert_eq!(choices(pacing::FASTEST), Rate::ALL);
        // Tak podaje je `Stats`, w pełnych mikrosekundach.
        assert_eq!(choices(Duration::from_micros(8333)), Rate::ALL);
        assert_eq!(choices(25 * MS), [Rate::Auto, Rate::Hz30]);
        assert_eq!(choices(40 * MS), [Rate::Auto]);
    }

    #[test]
    fn each_device_keeps_its_rate_and_unknown_fields_survive() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("NGineHub").join("rates.json");
        assert!(Settings::read(&path).unwrap().0.is_empty());
        change(&path, "strip/a", Rate::Hz120).unwrap();
        change(&path, "strip/b", Rate::Hz30).unwrap();
        let saved = Settings::read(&path).unwrap();
        assert_eq!(saved.rate("strip/a"), Rate::Hz120);
        assert_eq!(saved.rate("strip/b"), Rate::Hz30);
        assert_eq!(saved.rate("strip/c"), Rate::Auto);

        let newer = r#"{"a":{"rate":240,"curve":"x"},"b":{"curve":"y"},"c":7,"d":{"rate":60}}"#;
        std::fs::write(&path, newer).unwrap();
        let saved = Settings::read(&path).unwrap();
        for device in ["a", "b", "c"] {
            assert_eq!(saved.rate(device), Rate::Auto);
        }
        assert_eq!(saved.rate("d"), Rate::Hz60);
        change(&path, "a", Rate::Hz60).unwrap();
        change(&path, "d", Rate::Auto).unwrap();
        let left = entries(&path).unwrap();
        assert_eq!(left["a"], serde_json::json!({"rate": 60, "curve": "x"}));
        assert_eq!(left["b"], serde_json::json!({"curve": "y"}));
        assert!(!left.contains_key("d"));

        // Uszkodzonego pliku nie zastępujemy pustym.
        std::fs::write(&path, "{").unwrap();
        assert!(change(&path, "a", Rate::Auto).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
    }
}
