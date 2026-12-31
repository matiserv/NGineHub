//! Powiadomienia o urządzeniach. Regułę układa użytkownik, a program daje
//! tylko gotowe przykłady. Tu nie ma okien ani zegara, więc całość da się
//! sprawdzić bez sprzętu.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::device::Battery;

const MAX_BYTES: u64 = 256 * 1024;
/// O tyle procent bateria musi odbić, żeby ta sama reguła zadziałała znowu.
const MARGIN: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Bateria ma tyle procent albo mniej i się nie ładuje.
    BatteryBelow(u8),
    /// W czasie ładowania bateria doszła do tylu procent.
    BatteryAbove(u8),
    ChargingStarted,
    ChargingStopped,
    Connected,
    Disconnected,
    /// Zdarzenie zgłoszone przez inny program. Nazwę trzyma `Rule::event`.
    Program,
}

/// Co reguła robi ze wspólnym RGB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Light {
    #[default]
    Keep,
    Off,
    /// Numer zapisanego wyglądu.
    Scene(u32),
}

impl Trigger {
    pub fn percent(self) -> Option<u8> {
        match self {
            Self::BatteryBelow(percent) | Self::BatteryAbove(percent) => Some(percent),
            _ => None,
        }
    }

    /// Ten sam rodzaj wyzwalacza z innym progiem.
    pub fn with_percent(self, percent: u8) -> Self {
        let percent = percent.clamp(1, 100);
        match self {
            Self::BatteryBelow(_) => Self::BatteryBelow(percent),
            Self::BatteryAbove(_) => Self::BatteryAbove(percent),
            other => other,
        }
    }
}

/// Wskazany egzemplarz. Nazwa zostaje, żeby pokazać go też po odłączeniu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: u32,
    pub on: bool,
    pub trigger: Trigger,
    /// `None`: każde urządzenie.
    pub device: Option<Target>,
    /// Co ile minut przypominać, dopóki stan trwa. Zero: tylko raz.
    pub repeat_minutes: u16,
    pub sound: bool,
    /// Własna treść. Pusta oznacza zwykły opis zdarzenia.
    #[serde(default)]
    pub text: String,
    /// Nazwa zdarzenia od programu, np. `render_done`.
    #[serde(default)]
    pub event: String,
    /// Tylko od tego programu. Puste: od każdego.
    #[serde(default)]
    pub program: String,
    #[serde(default = "yes")]
    pub notify: bool,
    #[serde(default)]
    pub light: Light,
    /// Po tylu sekundach wraca poprzedni wygląd RGB. Zero: zostaje.
    #[serde(default)]
    pub light_seconds: u16,
}

fn yes() -> bool {
    true
}

impl Rule {
    pub fn new(trigger: Trigger) -> Self {
        Self {
            id: 0,
            on: true,
            trigger,
            device: None,
            repeat_minutes: 0,
            sound: true,
            text: String::new(),
            event: String::new(),
            program: String::new(),
            notify: true,
            light: Light::Keep,
            light_seconds: 0,
        }
    }

    /// Czy reguła czeka na to zdarzenie. Wielkość liter nie ma znaczenia.
    pub fn hears(&self, program: &str, event: &str) -> bool {
        let same =
            |one: &str, other: &str| one.trim().to_lowercase() == other.trim().to_lowercase();
        self.on
            && self.trigger == Trigger::Program
            && !self.event.trim().is_empty()
            && same(&self.event, event)
            && (self.program.trim().is_empty() || same(&self.program, program))
    }

    fn covers(&self, key: &str) -> bool {
        self.on && self.device.as_ref().is_none_or(|device| device.key == key)
    }
}

/// Gotowe reguły do dodania jednym kliknięciem.
pub fn presets() -> [Rule; 6] {
    use Trigger::*;
    [
        Rule {
            repeat_minutes: 30,
            ..Rule::new(BatteryBelow(10))
        },
        Rule {
            repeat_minutes: 10,
            ..Rule::new(BatteryBelow(5))
        },
        Rule::new(BatteryAbove(80)),
        Rule::new(BatteryAbove(100)),
        Rule {
            sound: false,
            ..Rule::new(ChargingStarted)
        },
        Rule::new(Disconnected),
    ]
}

/// Ikony akumulatorów obok zegara.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayStyle {
    #[default]
    Off,
    Level,
    Percent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Zamknięcie okna zostawia program w zasobniku.
    pub background: bool,
    /// Only explicit selections may start. A missing list on upgrade means none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_integrations: Option<std::collections::BTreeSet<String>>,
    pub bluetooth_battery: bool,
    /// Opt-in to the catalogued USB detectors in the private OpenRGB package.
    pub rgbngine: bool,
    pub title_bar: bool,
    pub tray: TrayStyle,
    pub rules: Vec<Rule>,
}

impl Default for Preferences {
    fn default() -> Self {
        let mut preferences = Self {
            background: false,
            login_integrations: None,
            bluetooth_battery: false,
            rgbngine: false,
            title_bar: true,
            tray: TrayStyle::Off,
            rules: Vec::new(),
        };
        let [low, ..] = presets();
        preferences.add(low);
        preferences
    }
}

impl Preferences {
    pub fn add(&mut self, rule: Rule) {
        let id = self.rules.iter().map(|rule| rule.id).max().unwrap_or(0) + 1;
        self.rules.push(Rule { id, ..rule });
    }

    pub fn path() -> io::Result<PathBuf> {
        Ok(ngine_platform::data_dir()?.join("alerts.json"))
    }

    pub fn load() -> io::Result<Self> {
        Self::read(&Self::path()?)
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(&Self::path()?)
    }

    fn read(path: &Path) -> io::Result<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(MAX_BYTES).read_to_string(&mut text)?;
        serde_json::from_str(&text).map_err(io::Error::other)
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        // Never publish settings that the bounded reader cannot reopen.
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        let mut temp = tempfile::NamedTempFile::new_in(folder)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

/// Podłączone urządzenie. Uśpione zostaje na liście, ale bez baterii.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub key: String,
    pub name: String,
    pub battery: Option<Battery>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub rule: Rule,
    pub key: String,
    pub name: String,
    pub battery: Option<Battery>,
    /// Treść od programu, który zgłosił zdarzenie.
    pub text: String,
}

/// Pamięta poprzedni stan, więc zgłasza zmiany, a nie samo trwanie.
#[derive(Default)]
pub struct Watcher {
    /// `None` przed pierwszym odczytem: start programu nie jest podłączeniem.
    last: Option<BTreeMap<String, Seen>>,
    fired: HashMap<(u32, Trigger, String), Instant>,
}

impl Watcher {
    pub fn step(&mut self, rules: &[Rule], now: Instant, seen: &[Seen]) -> Vec<Notice> {
        let first = self.last.is_none();
        let before = self.last.take().unwrap_or_default();
        let mut current: BTreeMap<String, Seen> = seen
            .iter()
            .map(|device| (device.key.clone(), device.clone()))
            .collect();
        for (key, device) in &mut current {
            // Uśpienie nie kasuje ostatniego znanego poziomu.
            if device.battery.is_none() {
                device.battery = before.get(key).and_then(|old| old.battery);
            }
        }
        let mut notices = Vec::new();
        for device in seen {
            let old = before.get(&device.key);
            let mut due: Vec<&Rule> = rules
                .iter()
                .filter(|rule| rule.covers(&device.key))
                .filter(|rule| self.is_due(rule, now, device, old, first))
                .collect();
            // Przy 4 % wystarczy ostrzeżenie o pięciu, bez drugiego o dziesięciu.
            let lowest = due.iter().filter_map(|rule| match rule.trigger {
                Trigger::BatteryBelow(percent) => Some(percent),
                _ => None,
            });
            if let Some(lowest) = lowest.min() {
                due.retain(|rule| match rule.trigger {
                    Trigger::BatteryBelow(percent) => percent == lowest,
                    _ => true,
                });
            }
            notices.extend(due.into_iter().map(|rule| Notice {
                rule: rule.clone(),
                key: device.key.clone(),
                name: device.name.clone(),
                battery: device.battery,
                text: String::new(),
            }));
        }
        for (key, device) in &before {
            if current.contains_key(key) {
                continue;
            }
            let gone = rules
                .iter()
                .filter(|rule| rule.trigger == Trigger::Disconnected && rule.covers(key));
            notices.extend(gone.map(|rule| Notice {
                rule: rule.clone(),
                key: key.clone(),
                name: device.name.clone(),
                battery: None,
                text: String::new(),
            }));
        }
        self.last = Some(current);
        notices
    }

    fn is_due(
        &mut self,
        rule: &Rule,
        now: Instant,
        device: &Seen,
        old: Option<&Seen>,
        first: bool,
    ) -> bool {
        let was = old.and_then(|old| old.battery);
        let Some(battery) = device.battery else {
            return rule.trigger == Trigger::Connected && old.is_none() && !first;
        };
        let charging = battery.charging == Some(true);
        let was_charging = was.and_then(|was| was.charging);
        match rule.trigger {
            Trigger::Connected => old.is_none() && !first,
            Trigger::Disconnected | Trigger::Program => false,
            Trigger::ChargingStarted => charging && was_charging == Some(false),
            Trigger::ChargingStopped => {
                battery.charging == Some(false) && was_charging == Some(true)
            }
            Trigger::BatteryBelow(limit) => {
                let recovered = battery.percent > limit.saturating_add(MARGIN);
                self.lasting(rule, now, device, battery.percent <= limit && !charging, {
                    charging || recovered
                })
            }
            Trigger::BatteryAbove(limit) => {
                // Bez wiadomości o ładowaniu wystarcza wzrost od ostatniego odczytu.
                let rising = match battery.charging {
                    Some(charging) => charging,
                    None => was.is_some_and(|was| was.percent < battery.percent),
                };
                let reached = battery.percent >= limit && rising;
                let recovered = battery.percent < limit.saturating_sub(MARGIN);
                self.lasting(rule, now, device, reached, recovered)
            }
        }
    }

    /// Stan, który trwa: zgłoszenie raz albo co ustalony czas.
    fn lasting(
        &mut self,
        rule: &Rule,
        now: Instant,
        device: &Seen,
        holds: bool,
        recovered: bool,
    ) -> bool {
        let id = (rule.id, rule.trigger, device.key.clone());
        if recovered {
            self.fired.remove(&id);
        }
        if !holds {
            return false;
        }
        let pause = Duration::from_secs(u64::from(rule.repeat_minutes) * 60);
        let due = match self.fired.get(&id) {
            None => true,
            Some(at) => rule.repeat_minutes > 0 && now.duration_since(*at) >= pause,
        };
        if due {
            self.fired.insert(id, now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(percent: u8, charging: Option<bool>) -> Seen {
        Seen {
            key: "mouse".into(),
            name: "Mysz".into(),
            battery: Some(Battery { percent, charging }),
        }
    }

    fn rules(all: &[Rule]) -> Vec<Rule> {
        let mut preferences = Preferences {
            rules: Vec::new(),
            ..Default::default()
        };
        all.iter().for_each(|rule| preferences.add(rule.clone()));
        preferences.rules
    }

    fn fired(watcher: &mut Watcher, rules: &[Rule], at: Instant, seen: &[Seen]) -> Vec<Trigger> {
        let notices = watcher.step(rules, at, seen);
        notices.iter().map(|notice| notice.rule.trigger).collect()
    }

    #[test]
    fn low_battery_repeats_on_schedule_and_stops_when_charging() {
        let rules = rules(&[presets()[0].clone()]);
        let mut watcher = Watcher::default();
        let start = Instant::now();
        let minute = |n: u64| start + Duration::from_secs(n * 60);
        let mut at = |n, percent, charging| {
            fired(&mut watcher, &rules, minute(n), &[mouse(percent, charging)]).len()
        };
        assert_eq!(at(0, 11, None), 0);
        assert_eq!(at(1, 10, None), 1);
        assert_eq!(at(2, 9, None), 0);
        assert_eq!(at(31, 9, None), 1);
        assert_eq!(at(70, 9, Some(true)), 0);
        // Ładowanie skasowało pamięć, więc kolejny spadek zgłasza się od nowa.
        assert_eq!(at(71, 9, Some(false)), 1);
    }

    #[test]
    fn a_level_hovering_around_the_limit_is_reported_once() {
        let rules = rules(&[Rule::new(Trigger::BatteryBelow(10))]);
        let mut watcher = Watcher::default();
        let now = Instant::now();
        let levels = [10, 11, 10, 12, 9, 13, 10];
        let count: usize = levels
            .iter()
            .map(|level| fired(&mut watcher, &rules, now, &[mouse(*level, None)]).len())
            .sum();
        assert_eq!(count, 1);
        fired(&mut watcher, &rules, now, &[mouse(40, None)]);
        assert_eq!(fired(&mut watcher, &rules, now, &[mouse(8, None)]).len(), 1);
    }

    #[test]
    fn only_the_most_urgent_low_battery_rule_speaks() {
        let [ten, five, ..] = presets();
        let rules = rules(&[ten, five]);
        let mut watcher = Watcher::default();
        let shown = fired(&mut watcher, &rules, Instant::now(), &[mouse(4, None)]);
        assert_eq!(shown, [Trigger::BatteryBelow(5)]);
    }

    #[test]
    fn full_battery_needs_charging_and_sleep_changes_nothing() {
        let rules = rules(&[
            Rule::new(Trigger::BatteryAbove(80)),
            Rule::new(Trigger::ChargingStopped),
        ]);
        let mut watcher = Watcher::default();
        let now = Instant::now();
        let mut at = |seen: Seen| fired(&mut watcher, &rules, now, &[seen]);
        assert_eq!(at(mouse(95, Some(false))), []);
        assert_eq!(at(mouse(60, Some(true))), []);
        assert_eq!(at(mouse(80, Some(true))), [Trigger::BatteryAbove(80)]);
        assert_eq!(at(mouse(90, Some(true))), []);
        let asleep = Seen {
            battery: None,
            ..mouse(0, None)
        };
        assert_eq!(at(asleep), []);
        assert_eq!(at(mouse(91, Some(false))), [Trigger::ChargingStopped]);
    }

    #[test]
    fn plugging_is_reported_only_for_the_chosen_device_and_not_at_start() {
        let mut only = Rule::new(Trigger::Disconnected);
        only.device = Some(Target {
            key: "mouse".into(),
            name: "Mysz".into(),
        });
        let rules = rules(&[only, Rule::new(Trigger::Connected)]);
        let mut watcher = Watcher::default();
        let now = Instant::now();
        let other = Seen {
            key: "keyboard".into(),
            name: "Klawiatura".into(),
            battery: None,
        };
        let both = [mouse(50, None), other.clone()];
        assert_eq!(fired(&mut watcher, &rules, now, &both), []);
        assert_eq!(
            fired(&mut watcher, &rules, now, &both[..1]),
            [] as [Trigger; 0]
        );
        assert_eq!(
            fired(&mut watcher, &rules, now, &both),
            [Trigger::Connected]
        );
        assert_eq!(
            fired(&mut watcher, &rules, now, &[other]),
            [Trigger::Disconnected]
        );
    }

    #[test]
    fn preferences_survive_a_round_trip_and_start_with_one_rule() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("NGineHub").join("alerts.json");
        let mut saved = Preferences::read(&path).unwrap();
        assert!(!saved.rgbngine);
        assert!(
            !serde_json::from_str::<Preferences>(r#"{"background":true}"#)
                .unwrap()
                .rgbngine
        );
        saved.rgbngine = true;
        assert_eq!(saved.rules.len(), 1);
        assert!(!saved.background && saved.tray == TrayStyle::Off);
        presets().into_iter().for_each(|rule| saved.add(rule));
        saved.tray = TrayStyle::Percent;
        saved.write(&path).unwrap();
        assert_eq!(Preferences::read(&path).unwrap(), saved);
        let mut ids: Vec<_> = saved.rules.iter().map(|rule| rule.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), 7);
        // Uszkodzony plik jest błędem, a nie powodem do nadpisania reguł.
        std::fs::write(&path, "{").unwrap();
        assert!(Preferences::read(&path).is_err());
    }

    #[test]
    fn oversized_alerts_preserve_the_last_readable_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("alerts.json");
        let saved = Preferences::default();
        saved.write(&path).unwrap();
        let mut too_large = saved.clone();
        too_large.rules[0].text = "a".repeat(MAX_BYTES as usize);
        assert_eq!(
            too_large.write(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(Preferences::read(&path).unwrap(), saved);
    }

    #[test]
    fn a_program_event_wakes_only_its_rule() {
        let rule = Rule {
            event: "Render_done ".into(),
            program: "OBS".into(),
            ..Rule::new(Trigger::Program)
        };
        assert!(rule.hears("obs", "render_done"));
        assert!(!rule.hears("Blender", "render_done"));
        assert!(!rule.hears("OBS", "render"));
        let any = Rule {
            program: String::new(),
            ..rule.clone()
        };
        assert!(any.hears("Blender", "render_done"));
        let off = Rule { on: false, ..any };
        assert!(!off.hears("Blender", "render_done"));
        assert!(!Rule::new(Trigger::Program).hears("OBS", ""));
        let battery = Rule {
            trigger: Trigger::Connected,
            ..rule
        };
        assert!(!battery.hears("OBS", "render_done"));
    }

    #[test]
    fn rules_saved_before_actions_existed_still_notify() {
        let old = r#"{"id":1,"on":true,"trigger":"connected","device":null,
            "repeat_minutes":0,"sound":true}"#;
        let rule: Rule = serde_json::from_str(old).unwrap();
        assert!(rule.notify);
        assert_eq!(rule.light, Light::Keep);
    }
}
