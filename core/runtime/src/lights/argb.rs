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
fn load() -> io::Result<Profiles> {
    entries(&path()?)?
        .into_iter()
        .map(|(key, value)| Ok((key, Arc::new(serde_json::from_value(value)?))))
        .collect()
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
    let mut state = state().lock().unwrap();
    let revision = super::watch::revision();
    if state.seen != revision {
        state.seen = revision;
        if let Ok(next) = load() {
            let modified = state
                .native
                .keys()
                .filter(|id| state.profiles.as_ref().and_then(|v| v.get(*id)) != next.get(*id))
                .cloned()
                .collect::<Vec<_>>();
            for id in modified {
                *state.revisions.entry(id).or_default() += 1;
            }
            state.profiles = Some(next);
        }
    }
    let profiles = state
        .profiles
        .get_or_insert_with(|| load().unwrap_or_default());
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

pub fn save(key: &str, mut config: Config) -> io::Result<()> {
    if key.trim().is_empty()
        || config
            .iter()
            .any(|(id, s)| id.is_empty() || !(1..=1024).contains(&s.devices))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    config.retain(|_, s| *s != Setup::default());
    let path = path()?;
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lock(&path)?;
    let mut all = entries(&path)?;
    let mut state = state().lock().unwrap();
    let mut changed = false;
    if let Some(ports) = state.native.get(key) {
        let before = all
            .get(key)
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        let lengths = validate(ports, &config).ok_or(io::ErrorKind::InvalidInput)?;
        changed = validate(ports, &before).as_ref() != Some(&lengths);
    }
    if config.is_empty() {
        all.remove(key);
    } else {
        all.insert(key.to_owned(), serde_json::to_value(&config)?);
    }
    if serde_json::to_vec_pretty(&all)?.len() as u64 > super::MAX_FILE_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    write(&path, &all)?;
    if let Some(profiles) = &mut state.profiles {
        profiles.insert(key.to_owned(), Arc::new(config));
    }
    if changed {
        *state.revisions.entry(key.to_owned()).or_default() += 1;
    }
    drop(state);
    super::watch::changed();
    Ok(())
}

/// One temporary overlay for the whole application. It expires on the normal
/// rendering clock, even if the settings window is closed during a test.
pub fn test_ends(key: String, id: String) {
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
pub fn mark(colors: &mut [Rgb]) {
    colors.fill(Rgb(0, 0, 0));
    if let Some(last) = colors.last_mut() {
        *last = Rgb(0, 48, 0);
    }
    if let Some(first) = colors.first_mut() {
        *first = Rgb(48, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        mark(&mut colors[..2]);
        assert_eq!(
            colors,
            [Rgb(48, 0, 0), Rgb(0, 48, 0), Rgb(0, 0, 0), Rgb(4, 0, 0)]
        );
    }
}
