//! Only fresh observations enter notifications and the tray. Retain the last
//! successful reading for the settings page, explicitly marked as historical.
use super::{Battery, DeviceKind, Duration, Instant, Integration, Reading, Report, key, t};
use std::collections::{BTreeMap, HashSet};

type Summary = (String, String, Option<(Origin, Battery)>, bool);
const MAX_AGE: Duration = Duration::from_secs(75);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Origin {
    Driver,
    Windows,
    Ble,
}

#[derive(Clone)]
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
    #[cfg(windows)]
    pub(super) fn bluetooth(&self) -> bool {
        self.origin == Origin::Ble
    }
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
const RETAIN_ABSENT: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
struct Device {
    entry: &'static Integration,
    name: String,
    kind: DeviceKind,
}

struct Record {
    device: Device,
    last: Option<(Origin, Battery, Instant)>,
    fresh: bool,
    present: bool,
    seen: Instant,
}

fn port(id: &str) -> &str {
    id.split_once(':').map_or(id, |(base, _)| base)
}

impl History {
    #[cfg(windows)]
    pub(super) fn power(&self) -> Vec<crate::osd::Power> {
        self.entries
            .iter()
            .filter_map(|(id, r)| {
                let (_, battery, at) = r.last?;
                Some(crate::osd::Power {
                    key: key(r.device.entry, Some(id)),
                    name: r.device.name.clone(),
                    headset: r.device.kind == DeviceKind::Headset,
                    value: battery,
                    expires: if r.fresh && r.present {
                        at + MAX_AGE
                    } else {
                        at
                    },
                })
            })
            .collect()
    }

    pub(super) fn present(&self) -> impl Iterator<Item = super::Seen> + '_ {
        self.entries
            .iter()
            .filter(|(_, r)| r.present)
            .map(|(id, r)| super::Seen {
                key: key(r.device.entry, Some(id)),
                name: r.device.name.clone(),
                battery: r.last.filter(|_| r.fresh).map(|(_, b, _)| b),
            })
    }

    // Repaint on meaning changes. Formatting elapsed minutes is a view concern.
    pub(super) fn state(&self) -> Vec<Summary> {
        self.entries
            .iter()
            .map(|(id, r)| {
                (
                    id.clone(),
                    r.device.name.clone(),
                    r.last.map(|(origin, b, _)| (origin, b)),
                    r.fresh,
                )
            })
            .collect()
    }

    #[cfg(all(windows, test))]
    pub(super) fn choose(
        &mut self,
        items: Vec<Observation>,
        reports: &[Report],
        now: Instant,
    ) -> Vec<(&'static Integration, Reading)> {
        self.select(items, reports, now, &HashSet::new())
    }

    pub(super) fn select(
        &mut self,
        mut items: Vec<Observation>,
        reports: &[Report],
        now: Instant,
        waiting: &HashSet<&'static str>,
    ) -> Vec<(&'static Integration, Reading)> {
        self.entries.retain(|_, r| {
            let waiting_on = match r.last.map(|(source, _, _)| source) {
                Some(Origin::Ble) => "windows-ble",
                Some(Origin::Windows) => "windows-usb",
                _ => r.device.entry.id,
            };
            r.present &= waiting.contains(waiting_on);
            r.fresh = false;
            now.saturating_duration_since(r.seen) < RETAIN_ABSENT
        });
        let mut current = Vec::new();
        let mut known = BTreeMap::new();
        let mut ambiguous = HashSet::new();
        for r in reports {
            if let Some(id) = &r.device.instance {
                let d = Device {
                    entry: r.entry,
                    name: r.device.name.clone(),
                    kind: r.device.kind,
                };
                if known.insert(id.clone(), d.clone()).is_some() {
                    ambiguous.insert(id.clone());
                }
                if r.entry.batteries.is_some() && super::can_have_battery(r.device.kind) {
                    self.observe(id.clone(), d, now);
                }
            }
        }
        let mut anonymous = BTreeMap::new();
        let mut system_counts = BTreeMap::new();
        items.sort_by_key(|r| (r.origin, std::cmp::Reverse(r.at)));
        let mut slot_counts = BTreeMap::new();
        for r in &items {
            if r.entry.is_some() && r.instance.contains(':') {
                *slot_counts
                    .entry(port(&r.instance).to_owned())
                    .or_insert(0usize) += 1;
            }
        }
        let reported: HashSet<_> = known.keys().cloned().collect();
        for r in &mut items {
            if let Some(entry) = r.entry {
                let base = port(&r.instance);
                if !reported.contains(&r.instance)
                    && reported.contains(base)
                    && slot_counts.get(base) == Some(&1)
                    && !ambiguous.contains(base)
                    && known
                        .get(base)
                        .is_some_and(|d| d.entry.id == entry.id && d.kind == r.kind)
                {
                    // The inventory has the physical node and the same driver
                    // reports just one child of the same kind. Keep the key
                    // used for navigation and saved rules.
                    r.instance = base.to_owned();
                }
                if r.instance.is_empty() {
                    let prefix = format!(
                        "unknown-{}-{:016x}",
                        entry.id,
                        ngine_core::chatmix::route_key(&r.name)
                    );
                    let number = anonymous.entry(prefix.clone()).or_insert(0usize);
                    *number += 1;
                    r.instance = format!("{prefix}:{number}");
                }
                known.entry(r.instance.clone()).or_insert_with(|| Device {
                    entry,
                    name: r.name.clone(),
                    kind: r.kind,
                });
            } else {
                *system_counts.entry(r.instance.clone()).or_insert(0usize) += 1;
            }
        }
        // A system sample names the USB parent. Attach it only if there is
        // exactly one possible device behind that receiver, including a driver
        // which did not answer this round.
        let active_ports: HashSet<_> = known.keys().map(|k| port(k).to_owned()).collect();
        for (id, r) in &self.entries {
            if !active_ports.contains(port(id)) && r.device.entry.id != crate::extensions::ID {
                known.insert(id.clone(), r.device.clone());
            }
        }
        let mut aliases: BTreeMap<String, Option<String>> = BTreeMap::new();
        for id in known.keys() {
            aliases
                .entry(port(id).to_owned())
                .and_modify(|candidate| *candidate = None)
                .or_insert_with(|| Some(id.clone()));
        }
        for r in items {
            if now.saturating_duration_since(r.at) > MAX_AGE {
                continue;
            }
            let mut id = r.instance;
            let device = if let Some(entry) = r.entry {
                Device {
                    entry,
                    name: r.name,
                    kind: r.kind,
                }
            } else {
                if system_counts[&id] != 1 || id.is_empty() {
                    continue;
                }
                if let Some(candidate) = aliases.get(&id) {
                    let Some(candidate) = candidate else { continue };
                    id = candidate.clone();
                }
                if ambiguous.contains(&id) {
                    continue;
                }
                if let Some(device) = known.get(&id) {
                    device.clone()
                } else {
                    #[cfg(windows)]
                    {
                        Device {
                            entry: &crate::extensions::INTEGRATION,
                            name: r.name,
                            kind: r.kind,
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        continue;
                    }
                }
            };
            if let Some(Some(slot)) = aliases.get(port(&id))
                && *slot == id
                && slot != port(&id)
            {
                self.entries.remove(port(&id));
            }
            let record = self.observe(id.clone(), device, now);
            let Some(battery) = r.level.filter(|b| b.percent <= 100) else {
                continue;
            };
            if record.fresh {
                continue;
            }
            record.last = Some((r.origin, battery, r.at));
            record.fresh = true;
            current.push((
                record.device.entry,
                Reading {
                    kind: record.device.kind,
                    name: record.device.name.clone(),
                    instance: id,
                    battery,
                },
            ));
        }
        current.sort_by_cached_key(|(entry, reading)| key(entry, Some(&reading.instance)));
        current
    }

    fn observe(&mut self, id: String, device: Device, now: Instant) -> &mut Record {
        let r = self.entries.entry(id).or_insert_with(|| Record {
            device: device.clone(),
            last: None,
            fresh: false,
            present: true,
            seen: now,
        });
        if !r.fresh {
            r.device = device;
        }
        r.seen = now;
        r.present = true;
        r
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|(id, r)| {
                let suffix = if self
                    .entries
                    .values()
                    .filter(|other| other.device.name == r.device.name)
                    .count()
                    > 1
                {
                    format!(" · {:06x}", ngine_core::chatmix::route_key(id) & 0xffffff)
                } else {
                    String::new()
                };
                let name = format!("{}{suffix}", r.device.name);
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
    #[test]
    fn one_failed_level_preserves_presence_until_the_device_really_leaves() {
        let now = Instant::now();
        let mut h = History::default();
        for percent in [Some(0), None, Some(35)] {
            let mut r = sample(Origin::Windows, percent.unwrap_or_default(), now);
            if percent.is_none() {
                r.level = None;
            }
            h.choose(vec![r], &[], now);
            let rows = h.present().collect::<Vec<_>>();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].battery.map(|b| b.percent), percent);
        }
        h.choose(vec![], &[], now);
        assert!(h.present().next().is_none());
        assert_eq!(h.entries.len(), 1);
        h.choose(vec![], &[], now + RETAIN_ABSENT);
        assert!(h.entries.is_empty());
    }
    #[test]
    fn a_single_slot_keeps_the_same_owner_when_only_windows_answers() {
        const BRAND: Integration = Integration {
            id: "brand",
            ..crate::extensions::INTEGRATION
        };
        let now = Instant::now();
        let mut h = History::default();
        let mut slot = sample(Origin::Driver, 0, now);
        slot.instance = "one:slot".into();
        slot.entry = Some(&BRAND);
        let os = || sample(Origin::Windows, 17, now);
        for (items, percent) in [(vec![slot, os()], 0), (vec![os()], 17)] {
            let selected = h.choose(items, &[], now);
            assert_eq!(selected.len(), 1);
            let seen = h.present().collect::<Vec<_>>();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].key, "brand-one:slot");
            assert_eq!(seen[0].battery.unwrap().percent, percent);
        }
    }
    #[test]
    fn two_anonymous_readings_do_not_overwrite_each_other() {
        let now = Instant::now();
        let readings = [5, 73].map(|p| {
            let mut x = sample(Origin::Driver, p, now);
            x.instance.clear();
            x
        });
        let mut h = History::default();
        let selected = h.choose(readings.into(), &[], now);
        assert_eq!(selected.len(), 2);
        assert_ne!(selected[0].1.instance, selected[1].1.instance);
        assert_eq!(h.lines().len(), 2);
    }
    #[test]
    fn driver_slot_matches_a_unique_inventory_parent_but_never_merges_siblings() {
        const BRAND: Integration = Integration {
            id: "brand",
            ..crate::extensions::INTEGRATION
        };
        let now = Instant::now();
        let mut h = History::default();
        let slot = |name: &str| {
            let mut item = sample(Origin::Driver, 22, now);
            item.instance = format!("one:{name}");
            item.entry = Some(&BRAND);
            item.kind = DeviceKind::Mouse;
            item
        };
        let report = Report {
            entry: &BRAND,
            device: crate::DetectedDevice {
                instance: Some("one".into()),
                kind: DeviceKind::Mouse,
                name: "Pad".into(),
                shared_rgb: false,
            },
        };
        let chosen = h.choose(
            vec![slot("a"), sample(Origin::Windows, 5, now)],
            std::slice::from_ref(&report),
            now,
        );
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].1.instance, "one");
        assert_eq!(chosen[0].1.battery.percent, 22);
        let chosen = h.choose(
            vec![slot("a"), slot("b"), sample(Origin::Windows, 5, now)],
            &[report],
            now,
        );
        assert_eq!(chosen.len(), 2);
        assert!(chosen.iter().all(|(_, r)| r.battery.percent == 22));
    }
}
