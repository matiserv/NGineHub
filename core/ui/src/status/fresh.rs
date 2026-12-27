//! Only fresh observations enter notifications and the tray. Retain the last
//! successful reading for the settings page, explicitly marked as historical.
use super::{Battery, DeviceKind, Duration, Instant, Integration, Reading, Report, key, t};
use std::collections::{BTreeMap, HashSet};

const MAX_AGE: Duration = Duration::from_secs(75);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Origin {
    Driver,
    Windows,
    Ble,
}

pub(crate) struct Observation {
    entry: Option<&'static Integration>,
    instance: String,
    name: String,
    kind: DeviceKind,
    origin: Origin,
    level: Option<Battery>,
    at: Instant,
}

impl Observation {
    pub fn native(entry: &'static Integration, r: Reading, at: Instant) -> Self {
        Self {
            entry: Some(entry),
            instance: r.instance,
            name: r.name,
            kind: r.kind,
            origin: Origin::Driver,
            level: Some(r.battery),
            at,
        }
    }
    #[cfg(windows)]
    pub fn system(instance: String, name: String, origin: Origin, level: Option<Battery>) -> Self {
        Self {
            entry: None,
            instance,
            name,
            kind: DeviceKind::Strip,
            origin,
            level,
            at: Instant::now(),
        }
    }
}
#[derive(Default)]
pub(super) struct History {
    entries: BTreeMap<String, Record>,
}
struct Record {
    name: String,
    last: Option<(Origin, Battery, Instant)>,
    fresh: bool,
}

impl History {
    pub(super) fn choose(
        &mut self,
        mut items: Vec<Observation>,
        reports: &[Report],
        now: Instant,
    ) -> Vec<(&'static Integration, Reading)> {
        for record in self.entries.values_mut() {
            record.fresh = false;
        }
        let mut current = Vec::new();
        let mut chosen = HashSet::new();
        items.sort_by_key(|r| (r.origin, std::cmp::Reverse(r.at)));
        let mut system_counts = BTreeMap::new();
        for r in &items {
            if r.entry.is_none() {
                *system_counts.entry(r.instance.clone()).or_insert(0usize) += 1;
            }
        }
        for r in items {
            let mut name = r.name;
            let mut kind = r.kind;
            let entry = if let Some(entry) = r.entry {
                entry
            } else {
                if system_counts[&r.instance] != 1 {
                    continue;
                }
                let mut possible = reports
                    .iter()
                    .filter(|report| report.device.instance.as_deref() == Some(&r.instance));
                if let Some(report) = possible.next() {
                    if possible.next().is_some() {
                        continue;
                    }
                    name = report.device.name.clone();
                    kind = report.device.kind;
                    report.entry
                } else {
                    #[cfg(windows)]
                    {
                        &crate::extensions::INTEGRATION
                    }
                    #[cfg(not(windows))]
                    {
                        continue;
                    }
                }
            };
            let id = if r.instance.is_empty() {
                format!("{}-{}", entry.id, name)
            } else {
                r.instance.clone()
            };
            let record = self.entries.entry(id.clone()).or_insert_with(|| Record {
                name: name.clone(),
                last: None,
                fresh: false,
            });
            if !chosen.contains(&id) {
                record.name = name.clone();
            }
            let Some(battery) = r.level.filter(|b| b.percent <= 100) else {
                continue;
            };
            if now.saturating_duration_since(r.at) > MAX_AGE || !chosen.insert(id) {
                continue;
            }
            record.last = Some((r.origin, battery, r.at));
            record.fresh = true;
            current.push((
                entry,
                Reading {
                    kind,
                    name,
                    instance: r.instance,
                    battery,
                },
            ));
        }
        for report in reports
            .iter()
            .filter(|r| r.entry.batteries.is_some() && super::can_have_battery(r.device.kind))
        {
            if let Some(id) = &report.device.instance {
                self.entries.entry(id.clone()).or_insert_with(|| Record {
                    name: report.device.name.clone(),
                    last: None,
                    fresh: false,
                });
            }
        }
        current.sort_by_cached_key(|(entry, reading)| key(entry, Some(&reading.instance)));
        current
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|(id, r)| {
                let suffix = if self
                    .entries
                    .values()
                    .filter(|other| other.name == r.name)
                    .count()
                    > 1
                {
                    format!(" · {:06x}", ngine_core::chatmix::route_key(id) & 0xffffff)
                } else {
                    String::new()
                };
                let name = format!("{}{suffix}", r.name);
                let Some((origin, battery, time)) = r.last else {
                    return format!("{} · {}", name, t!("charge.missing"));
                };
                let source = match origin {
                    Origin::Driver => t!("charge.native"),
                    Origin::Windows => "Windows USB",
                    Origin::Ble => "Bluetooth LE",
                };
                let freshness = if !r.fresh || time.elapsed() > MAX_AGE {
                    format!(" · {}", t!("charge.stale", time.elapsed().as_secs() / 60))
                } else if battery.charging == Some(true) {
                    format!(" · {}", t!("charge.charging"))
                } else {
                    String::new()
                };
                format!("{name} · {}% · {source}{freshness}", battery.percent)
            })
            .collect()
    }
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    fn sample(origin: Origin, percent: u8, at: Instant) -> Observation {
        let mut s = Observation::system(
            "one".into(),
            "Pad".into(),
            origin,
            Some(Battery {
                percent,
                charging: None,
            }),
        );
        if origin == Origin::Driver {
            s.entry = Some(&crate::extensions::INTEGRATION);
        }
        s.at = at;
        s
    }
    #[test]
    fn fresh_zero_overrides_windows_then_windows_beats_stale_and_no_phantom_full() {
        let mut history = History::default();
        let now = Instant::now();
        for (age, level, wanted) in [(0, 0, 0), (0, 100, 100), (0, 255, 42), (76, 77, 42)] {
            let chosen = history.choose(
                vec![
                    sample(Origin::Windows, 42, now),
                    sample(Origin::Driver, level, now - Duration::from_secs(age)),
                ],
                &[],
                now,
            );
            assert_eq!(chosen.len(), 1);
            assert_eq!(chosen[0].1.battery.percent, wanted);
        }
        assert!(history.choose(Vec::new(), &[], now).is_empty());
        assert!(!history.entries["one"].fresh);
        assert!(history.lines()[0].contains("42%"));
        let missing = Observation::system("new".into(), "Mouse".into(), Origin::Ble, None);
        assert!(history.choose(vec![missing], &[], now).is_empty());
        assert!(history.entries["new"].last.is_none());
    }
    #[test]
    fn two_indistinguishable_receiver_slots_are_not_assigned_one_system_battery() {
        let now = Instant::now();
        let a = sample(Origin::Windows, 0, now);
        let b = sample(Origin::Windows, 100, now);
        assert!(History::default().choose(vec![a, b], &[], now).is_empty());
    }
}
