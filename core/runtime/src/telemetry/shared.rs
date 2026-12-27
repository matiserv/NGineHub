//! A hub, a standalone panel and the device engine may be separate processes.
//! Each requested sensor group has one live producer. Readers only copy its
//! snapshot. The next reader takes over when that producer leaves.
use super::{Kind, Snapshot};
use crate::{device::Battery, live::SharedSection};
use std::collections::HashMap;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{SystemTime, UNIX_EPOCH};

type Values = [Option<f64>; 3];
fn now() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as u32
}

fn publish(section: &SharedSection, values: Values) {
    let words = section.words();
    let version = words[0].load(SeqCst) | 1;
    words[0].store(version, SeqCst);
    words[1].store(now(), SeqCst);
    for (out, value) in words[2..].iter().zip(values) {
        out.store(value.map_or(f32::NAN, |v| v as f32).to_bits(), SeqCst);
    }
    words[0].store(version.wrapping_add(1), SeqCst);
}

fn read(section: &SharedSection, lifetime: u32) -> Values {
    let words = section.words();
    for _ in 0..4 {
        let version = words[0].load(SeqCst);
        if version & 1 == 1 {
            continue;
        }
        let at = words[1].load(SeqCst);
        let values = std::array::from_fn(|i| {
            let v = f32::from_bits(words[2 + i].load(SeqCst));
            v.is_finite().then_some(f64::from(v))
        });
        if words[0].load(SeqCst) == version && now().wrapping_sub(at) < lifetime {
            return values;
        }
    }
    [None; 3]
}

#[derive(Default)]
pub(super) struct Collectors {
    owners: HashMap<Kind, SharedSection>,
    #[cfg(test)]
    test_key: Option<String>,
}

impl Collectors {
    pub fn sample(
        &mut self,
        requested: impl Fn(Kind) -> bool,
        local: impl FnOnce(&dyn Fn(Kind) -> bool) -> Snapshot,
    ) -> Snapshot {
        let group = |kind| {
            if kind == Kind::GpuTemp {
                Kind::GpuLoad
            } else {
                kind
            }
        };
        let needed = |kind| requested(kind) || (kind == Kind::GpuLoad && requested(Kind::GpuTemp));
        self.owners.retain(|kind, _| needed(*kind));
        let mut remote = HashMap::new();
        for kind in [
            Kind::CpuLoad,
            Kind::Ram,
            Kind::GpuLoad,
            Kind::CpuTemp,
            Kind::Fps,
        ] {
            if !needed(kind) || self.owners.contains_key(&kind) {
                continue;
            }
            let key = format!("telemetry/v1/{kind:?}");
            #[cfg(test)]
            let key = self
                .test_key
                .as_ref()
                .map_or_else(|| key.clone(), |prefix| format!("{prefix}/{key}"));
            if let Some(writer) = SharedSection::create(&key) {
                publish(&writer, [None; 3]);
                self.owners.insert(kind, writer);
            } else if let Some(reader) = SharedSection::open(&key) {
                remote.insert(kind, read(&reader, super::FRESH.as_secs() as u32));
            }
        }
        // A system without shared memory can still use the local monitor.
        let mut data = local(&|k| requested(k) && !remote.contains_key(&group(k)));
        for (kind, writer) in &self.owners {
            let value = match kind {
                Kind::CpuLoad => data.cpu,
                Kind::CpuTemp => data.cpu_temp,
                Kind::Ram => data.ram,
                Kind::Fps => data.fps,
                Kind::GpuLoad => {
                    publish(writer, [data.gpu, data.gpu_temp, data.gpu_memory]);
                    continue;
                }
                _ => continue,
            };
            publish(writer, [value, None, None]);
        }
        for (kind, values) in remote {
            match kind {
                Kind::CpuLoad => data.cpu = values[0],
                Kind::CpuTemp => data.cpu_temp = values[0],
                Kind::Ram => data.ram = values[0],
                Kind::Fps => data.fps = values[0],
                Kind::GpuLoad => [data.gpu, data.gpu_temp, data.gpu_memory] = values,
                _ => {}
            }
        }
        data
    }
}

/// Store an opaque reference instead of putting a USB path in a layout.
pub fn battery_key(identity: &str) -> String {
    format!("{:016x}", crate::chatmix::route_key(identity))
}

/// Populated by the existing battery collector, never by a renderer.
#[derive(Default)]
pub struct Batteries(HashMap<String, SharedSection>);
impl Batteries {
    pub fn update(&mut self, values: impl IntoIterator<Item = (String, Battery)>) {
        let mut next = HashMap::new();
        for (id, value) in values {
            let key = format!("telemetry/v1/battery/{}", battery_key(&id));
            if let Some(slot) = self.0.remove(&key).or_else(|| SharedSection::create(&key)) {
                publish(
                    &slot,
                    [
                        Some(f64::from(value.percent)),
                        value.charging.map(|b| f64::from(u8::from(b))),
                        None,
                    ],
                );
                next.insert(key, slot);
            }
        }
        self.0 = next;
    }
}

pub fn battery(id: &str) -> Option<Battery> {
    if id.len() != 16 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let slot = SharedSection::open(&format!("telemetry/v1/battery/{id}"))?;
    let [percent, charging, _] = read(&slot, 90);
    Some(Battery {
        percent: percent.filter(|p| (0.0..=100.0).contains(p))? as u8,
        charging: charging.map(|v| v != 0.),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_and_dashboard_sample_once_and_transfer_ownership() {
        let prefix = format!("test/{}", std::process::id());
        let make = || Collectors {
            test_key: Some(prefix.clone()),
            ..Default::default()
        };
        let mut engine = make();
        let mut dashboard = make();
        let load = |k| k == Kind::GpuLoad;
        let temp = |k| k == Kind::GpuTemp;
        let first = engine.sample(load, |need| {
            assert!(need(Kind::GpuLoad));
            Snapshot {
                gpu: Some(0.),
                gpu_temp: Some(41.),
                ..Default::default()
            }
        });
        let second = dashboard.sample(temp, |need| {
            assert!(!need(Kind::GpuTemp));
            Snapshot::default()
        });
        assert_eq!(second.gpu, first.gpu);
        assert_eq!(second.gpu_temp, Some(41.));
        drop(engine);
        let fresh = dashboard.sample(temp, |need| {
            assert!(need(Kind::GpuTemp));
            Snapshot {
                gpu_temp: Some(46.),
                ..Default::default()
            }
        });
        assert_eq!(fresh.gpu_temp, Some(46.));
    }
    #[test]
    fn two_batteries_are_distinct_and_removal_expires_the_slot() {
        let device = format!("test/{}", std::process::id());
        let other = format!("{device}/2");
        let low = Battery {
            percent: 0,
            charging: None,
        };
        let high = Battery {
            percent: 84,
            charging: Some(true),
        };
        let mut hub = Batteries::default();
        hub.update([(device.clone(), low), (other.clone(), high)]);
        assert_eq!(battery(&battery_key(&device)), Some(low));
        assert_eq!(battery(&battery_key(&other)), Some(high));
        hub.update([(other.clone(), high)]);
        assert_eq!(battery(&battery_key(&device)), None);
        drop(hub);
        assert_eq!(battery(&battery_key(&other)), None);
    }
}
