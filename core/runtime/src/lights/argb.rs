//! Physical geometry is independent of the active range. Never compact an
//! inactive tail, even when two adjacent outputs have the same LED count.
use super::{BTreeMap, Rgb, entries, io, lock, write};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub id: String,
    pub label: String,
    pub default_leds: usize,
    pub min: usize,
    pub max: usize,
    pub max_devices: usize,
    pub budget: usize,
    pub step: usize,
}

impl Port {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        default_leds: usize,
        min: usize,
        max: usize,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            default_leds,
            min,
            max,
            max_devices: 64,
            budget: usize::MAX,
            step: 1,
        }
    }
    pub fn limits(mut self, devices: usize, budget: usize) -> Self {
        self.max_devices = devices;
        self.budget = budget;
        self
    }
    pub fn step(mut self, n: usize) -> Self {
        self.step = n.max(1);
        self
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Strip,
    Fan,
    Aio,
    #[default]
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// Only native adjustable connectors use this field. OpenRGB owns its
    /// verified resize and persistence transaction.
    pub length: Option<usize>,
    pub active: Option<usize>,
    pub kind: Kind,
    pub devices: usize,
    pub parallel: bool,
    pub reverse: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            length: None,
            active: None,
            kind: Kind::Custom,
            devices: 1,
            parallel: false,
            reverse: false,
        }
    }
}
impl Setup {
    pub fn active(&self, len: usize) -> usize {
        self.active.unwrap_or(len).min(len)
    }
    pub fn apply(&self, colors: &mut [Rgb]) {
        let (lit, dark) = colors.split_at_mut(self.active(colors.len()));
        dark.fill(Rgb(0, 0, 0));
        if self.reverse {
            lit.reverse();
        }
    }
}

pub type Config = BTreeMap<String, Setup>;
type Profiles = BTreeMap<String, Arc<Config>>;

/// Native Wireless ARGB ports predate the common output/ namespace.
pub fn is_port(id: &str) -> bool {
    id.starts_with("output/") || matches!(id, "argb/1" | "argb/2" | "argb/3")
}

pub fn validate(ports: &[Port], config: &Config) -> Option<Vec<usize>> {
    let mut total = 0usize;
    let mut budget = usize::MAX;
    let mut result = Vec::with_capacity(ports.len());
    for p in ports {
        let s = config.get(&p.id);
        let n = s
            .and_then(|s| s.length)
            .filter(|_| p.min != p.max)
            .unwrap_or(p.default_leds);
        if !(p.min..=p.max).contains(&n)
            || !(n - p.min).is_multiple_of(p.step)
            || s.is_some_and(|s| !(1..=p.max_devices).contains(&s.devices))
        {
            return None;
        }
        budget = budget.min(p.budget);
        total = total.checked_add(n)?;
        result.push(n);
    }
    (total <= budget).then_some(result)
}

#[derive(Default)]
struct State {
    native: BTreeMap<String, Arc<[Port]>>,
    profiles: Option<Profiles>,
    seen: u64,
    loading: bool,
    publication: u64,
    revisions: BTreeMap<String, u64>,
    probe: Option<(String, String, Instant)>,
}
fn state() -> &'static Mutex<State> {
    static DATA: OnceLock<Mutex<State>> = OnceLock::new();
    DATA.get_or_init(Mutex::default)
}
fn path() -> io::Result<std::path::PathBuf> {
    Ok(ngine_platform::data_dir()?.join("argb-outputs.json"))
}
fn split(
    value: serde_json::Value,
) -> io::Result<(Config, serde_json::Map<String, serde_json::Value>)> {
    let serde_json::Value::Object(mut raw) = value else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut valid = Config::new();
    raw.retain(|id, value| {
        if let Ok(setup) = serde_json::from_value::<Setup>(value.clone())
            && (1..=1024).contains(&setup.devices)
        {
            valid.insert(id.clone(), setup);
            return false;
        }
        true
    });
    Ok((valid, raw))
}

fn load_in(path: &std::path::Path) -> io::Result<Profiles> {
    Ok(entries(path)?
        .into_iter()
        .filter_map(|(key, value)| split(value).ok().map(|(valid, _)| (key, Arc::new(valid))))
        .collect())
}

/// Inventory supplies descriptors without opening a device on the UI thread.
pub fn register(instance: &str, ports: Vec<Port>) {
    if !instance.is_empty() && !ports.is_empty() {
        state()
            .lock()
            .unwrap()
            .native
            .insert(instance.to_lowercase(), ports.into());
    }
}

pub fn registered(normalized: &str) -> bool {
    state().lock().unwrap().native.contains_key(normalized)
}

pub fn ports(instance: &str) -> Option<Arc<[Port]>> {
    state()
        .lock()
        .unwrap()
        .native
        .get(&instance.to_lowercase())
        .cloned()
}

pub fn current(key: &str) -> Arc<Config> {
    static EMPTY: OnceLock<Arc<Config>> = OnceLock::new();
    let mut data = state().lock().unwrap();
    let revision = super::watch::revision();
    if data.profiles.is_none() || data.seen != revision && !data.loading {
        let publication = data.publication;
        data.loading = true;
        drop(data);
        let next = path().and_then(|path| load_in(&path));
        data = state().lock().unwrap();
        data.loading = false;
        if data.publication == publication {
            data.seen = revision;
            if let Ok(next) = next {
                let modified = data
                    .native
                    .keys()
                    .filter(|id| data.profiles.as_ref().and_then(|v| v.get(*id)) != next.get(*id))
                    .cloned()
                    .collect::<Vec<_>>();
                for id in modified {
                    *data.revisions.entry(id).or_default() += 1;
                }
                data.profiles = Some(next);
                data.publication = data.publication.wrapping_add(1);
            }
        }
    }
    let profiles = data.profiles.get_or_insert_with(Default::default);
    profiles
        .get(key)
        .unwrap_or_else(|| EMPTY.get_or_init(Default::default))
        .clone()
}

pub fn lengths(instance: &str, ports: &[Port]) -> Vec<usize> {
    validate(ports, &current(&instance.to_lowercase()))
        .unwrap_or_else(|| ports.iter().map(|p| p.default_leds).collect())
}

pub fn revision(instance: &str) -> u64 {
    state()
        .lock()
        .unwrap()
        .revisions
        .get(instance)
        .copied()
        .unwrap_or(0)
}

/// Returns false when another process has edited this output profile. Keep
/// unrelated profiles from the latest file and never replace unreadable data.
pub fn save_if_current(key: &str, expected: &Config, config: Config) -> io::Result<bool> {
    let result = save_in(&path()?, key, expected, config)?;
    super::watch::changed();
    Ok(result)
}

fn save_in(
    path: &std::path::Path,
    key: &str,
    expected: &Config,
    mut config: Config,
) -> io::Result<bool> {
    if key.trim().is_empty()
        || config
            .iter()
            .any(|(id, s)| id.is_empty() || !(1..=1024).contains(&s.devices))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    config.retain(|_, s| *s != Setup::default());
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lock(path)?;
    let mut all = entries(path)?;
    let (before, mut unknown) = all
        .get(key)
        .cloned()
        .map(split)
        .transpose()?
        .unwrap_or_default();
    if config.keys().any(|id| unknown.contains_key(id)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if &before != expected {
        return Ok(false);
    }
    // Keep the file lock through publication, but do not block animation
    // or the settings window on fsync or the Windows rename retry loop.
    let changed = if let Some(ports) = ports(key) {
        let lengths = validate(&ports, &config).ok_or(io::ErrorKind::InvalidInput)?;
        validate(&ports, &before).as_ref() != Some(&lengths)
    } else {
        false
    };
    for (id, setup) in &config {
        unknown.insert(id.clone(), serde_json::to_value(setup)?);
    }
    if unknown.is_empty() {
        all.remove(key);
    } else {
        all.insert(key.to_owned(), serde_json::Value::Object(unknown));
    }
    if serde_json::to_vec_pretty(&all)?.len() as u64 > super::MAX_FILE_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    write(path, &all)?;
    let mut state = state().lock().unwrap();
    state.publication = state.publication.wrapping_add(1);
    if let Some(profiles) = &mut state.profiles {
        profiles.insert(key.to_owned(), Arc::new(config));
    }
    if changed {
        *state.revisions.entry(key.to_owned()).or_default() += 1;
    }
    Ok(true)
}

/// One temporary overlay for the whole application. It expires on the normal
/// rendering clock, even if the settings window is closed during a test.
pub fn start_test(key: String, id: String) {
    state().lock().unwrap().probe = Some((key, id, Instant::now() + Duration::from_secs(4)));
    super::watch::changed();
}
pub fn testing(key: &str) -> Option<String> {
    let mut state = state().lock().unwrap();
    let (device, port, end) = state.probe.as_ref()?;
    if *end <= Instant::now() {
        state.probe = None;
        return None;
    }
    (device == key).then(|| port.clone())
}
/// Every active LED lights up, so a dark one means a wrong length or wiring.
/// The middle stays dim: hundreds of LEDs share one connector.
pub fn mark(colors: &mut [Rgb]) {
    colors.fill(Rgb(32, 32, 32));
    if let Some(last) = colors.last_mut() {
        *last = Rgb(0, 128, 0);
    }
    if let Some(first) = colors.first_mut() {
        *first = Rgb(128, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_compare_and_swap_preserves_other_devices_and_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outputs.json");
        let setup = |n| {
            Config::from([(
                "port".into(),
                Setup {
                    length: Some(n),
                    ..Default::default()
                },
            )])
        };
        let unit = "test-led-unit";
        assert!(save_in(&path, unit, &Config::new(), setup(60)).unwrap());
        assert!(save_in(&path, "test-led-other", &Config::new(), setup(40)).unwrap());
        assert!(save_in(&path, unit, &setup(60), setup(66)).unwrap());
        assert!(!save_in(&path, unit, &setup(60), setup(72)).unwrap());
        let all = entries(&path).unwrap();
        assert_eq!(all[unit], serde_json::to_value(setup(66)).unwrap());
        assert_eq!(
            all["test-led-other"],
            serde_json::to_value(setup(40)).unwrap()
        );
        std::fs::write(&path, "{").unwrap();
        assert!(save_in(&path, unit, &setup(66), setup(72)).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
    }
    #[test]
    fn a_future_type_affects_only_its_own_port_and_survives_sibling_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ports.json");
        let raw =
            serde_json::json!({"bad":"future","ok":{"one":{"active":7},"two":{"kind":"Unknown"}}});
        std::fs::write(&path, raw.to_string()).unwrap();
        let saved = load_in(&path).unwrap();
        assert_eq!(saved["ok"]["one"].active, Some(7));
        assert_eq!(saved["ok"].len(), 1);
        assert!(save_in(&path, "ok", &saved["ok"], Config::new()).unwrap());
        let next = entries(&path).unwrap();
        assert_eq!(next["bad"], raw["bad"]);
        assert_eq!(next["ok"]["two"], raw["ok"]["two"]);
    }
    #[test]
    fn budgets_steps_and_stale_topology() {
        let ports = [
            Port::new("a", "A", 27, 0, 108).limits(4, 108).step(27),
            Port::new("b", "B", 54, 54, 54),
        ];
        let mut c = Config::new();
        for (n, pass) in [
            (0, true),
            (53, false),
            (54, true),
            (81, false),
            (135, false),
        ] {
            c.insert(
                "a".into(),
                Setup {
                    length: Some(n),
                    ..Default::default()
                },
            );
            assert_eq!(validate(&ports, &c).is_some(), pass);
        }
        c.insert(
            "b".into(),
            Setup {
                length: Some(2),
                ..Default::default()
            },
        );
        c.remove("a");
        assert_eq!(validate(&ports, &c).unwrap(), [27, 54]);
    }
    #[test]
    fn reversal_masks_tail_without_changing_next_connector() {
        let mut colors = [Rgb(1, 0, 0), Rgb(2, 0, 0), Rgb(3, 0, 0), Rgb(4, 0, 0)];
        let s = Setup {
            active: Some(2),
            reverse: true,
            devices: 3,
            parallel: true,
            kind: Kind::Fan,
            ..Default::default()
        };
        s.apply(&mut colors[..3]);
        assert_eq!(
            colors,
            [Rgb(2, 0, 0), Rgb(1, 0, 0), Rgb(0, 0, 0), Rgb(4, 0, 0)]
        );
        assert_eq!(
            serde_json::from_str::<Setup>(&serde_json::to_string(&s).unwrap()).unwrap(),
            s
        );
    }
    #[test]
    fn the_test_lights_every_active_led_and_marks_both_ends() {
        let mut colors = [Rgb(9, 9, 9); 6];
        let s = Setup {
            active: Some(4),
            ..Default::default()
        };
        let active = s.active(5);
        mark(&mut colors[..active]);
        s.apply(&mut colors[..5]);
        let (first, last) = (Rgb(128, 0, 0), Rgb(0, 128, 0));
        let middle = Rgb(32, 32, 32);
        assert_eq!(
            colors,
            [first, middle, middle, last, Rgb(0, 0, 0), Rgb(9, 9, 9)]
        );
        let mut one = [Rgb::default()];
        mark(&mut one);
        assert_eq!(one, [first]);
        mark(&mut []);
    }
}
