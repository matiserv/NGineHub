//! Presentation of the last completed scan. Only Inventory can establish identity.
//! Unplugged entries are labels for this session, never candidates for an operation.
use crate::{DeviceKind, Inventory, Report, catalogue::Support};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone)]
pub struct DeviceItem {
    pub report: Report,
    pub functions: Vec<Report>,
    pub connected: bool,
    pub name: String,
    pub detection_only: bool,
}

impl DeviceItem {
    pub fn matches(&self, provider: &str, instance: Option<&str>, kind: DeviceKind) -> bool {
        self.report.entry.id == provider
            && self.report.device.instance.as_deref() == instance
            && self.functions.iter().any(|r| r.device.kind == kind)
    }

    pub fn rgb(&self) -> bool {
        self.functions.iter().any(|r| r.device.shared_rgb)
    }

    pub fn battery(&self, cx: &gpui::App) -> Option<ngine_core::device::Battery> {
        self.connected.then_some(())?;
        let report = &self.report;
        crate::status::battery(report.entry.id, report.device.instance.as_deref()?, cx)
    }

    pub fn description(&self) -> String {
        self.functions
            .iter()
            .map(|r| r.device.kind.label())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

#[derive(Clone, Default)]
pub(crate) struct Directory(Arc<[DeviceItem]>);
impl gpui::Global for Directory {}

pub fn device_items(cx: &gpui::App) -> Arc<[DeviceItem]> {
    cx.try_global::<Directory>()
        .map(|d| d.0.clone())
        .unwrap_or_default()
}

fn model(name: &str) -> &str {
    name.rsplit_once(" #")
        .filter(|(_, suffix)| suffix.parse::<usize>().is_ok())
        .map_or(name, |(model, _)| model)
}

fn identified(report: &Report) -> bool {
    report
        .device
        .instance
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
}

fn same(a: &Report, b: &Report) -> bool {
    identified(a) && a.entry.id == b.entry.id && a.device.instance == b.device.instance
}

impl Directory {
    pub fn refresh(&self, scan: &Inventory) -> Self {
        // The model lists contain data only. Resolve each relevant provider once
        // per scan on the worker, never in the render loop.
        let mut catalogues = HashMap::new();
        let mut items: Vec<DeviceItem> = Vec::new();
        for report in &scan.reports {
            if let Some(item) = items.iter_mut().find(|item| same(&item.report, report)) {
                item.functions.push(report.clone());
                continue;
            }
            items.push(DeviceItem {
                report: report.clone(),
                functions: vec![report.clone()],
                name: report.device.name.clone(),
                connected: true,
                detection_only: false,
            });
        }
        for item in &mut items {
            let entry = item.report.entry;
            let list = catalogues
                .entry(entry.id)
                .or_insert_with(|| (entry.catalogue)());
            item.detection_only = !item.rgb()
                && item.functions.iter().all(|report| {
                    list.iter()
                        .filter(|m| {
                            m.kind == report.device.kind && m.name == model(&report.device.name)
                        })
                        .map(|m| m.support)
                        .min()
                        == Some(Support::Recognised)
                });
        }

        // Keep the relative order and display numbers of known instances, even
        // when a twin disconnects or a new one sorts before the others.
        let mut ordered = Vec::new();
        let mut offline = 0;
        for old in self.0.iter() {
            if let Some(i) = items.iter().position(|new| same(&old.report, &new.report)) {
                let mut new = items.remove(i);
                if model(&old.name) == model(&new.name) {
                    new.name.clone_from(&old.name);
                }
                ordered.push(new);
            } else if identified(&old.report) && offline < 32 {
                // A fallback light route disappears as soon as the physical owner
                // becomes known. Keeping it as unplugged would duplicate the device.
                #[cfg(windows)]
                if old.report.entry.id == crate::windows_devices::ID {
                    continue;
                }
                let mut lost = old.clone();
                lost.connected = false;
                ordered.push(lost);
                offline += 1;
            }
        }
        ordered.extend(items);
        let mut used = std::collections::HashSet::new();
        let mut totals = HashMap::new();
        for item in &ordered {
            *totals.entry(model(&item.name).to_owned()).or_insert(0) += 1;
        }
        for item in &mut ordered {
            let base = model(&item.name);
            if totals[base] < 2 || (base != item.name && used.insert(item.name.clone())) {
                continue;
            }
            for n in 1.. {
                let name = format!("{base} #{n}");
                if used.insert(name.clone()) {
                    item.name = name;
                    break;
                }
            }
        }
        Self(ordered.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DetectedDevice, devices::tests::FIXTURE};
    use DeviceKind::*;

    fn scan(entries: &[(DeviceKind, Option<&str>)]) -> Inventory {
        let mut reports = entries
            .iter()
            .map(|&(kind, id)| Report {
                entry: &FIXTURE,
                device: DetectedDevice {
                    kind,
                    name: "Twin".into(),
                    instance: id.map(str::to_owned),
                    shared_rgb: kind == Keyboard,
                },
            })
            .collect();
        Inventory::organize(&mut reports);
        Inventory {
            reports,
            scanned: true,
            ..Default::default()
        }
    }

    #[test]
    fn unplug_and_reconnect_never_renumber_or_retarget_twins() {
        let both = scan(&[(Mouse, Some("b")), (Mouse, Some("a"))]);
        let directory = Directory::default().refresh(&both);
        let second = directory.refresh(&scan(&[(Mouse, Some("b"))]));
        assert!(!second.0[0].connected);
        assert_eq!(second.0[1].name, "Twin #2");
        let both = second.refresh(&both);
        assert_eq!(both.0.len(), 2);
        assert!(both.0[0].connected);
        assert!(both.0[0].matches(FIXTURE.id, Some("a"), Mouse));
        assert!(!both.0[0].matches("other", Some("a"), Mouse));
        assert_eq!(both.0[0].name, "Twin #1");
    }

    #[test]
    fn group_roles_only_with_a_known_identity() {
        let list = Directory::default().refresh(&scan(&[
            (Keyboard, Some("one")),
            (Mouse, Some("one")),
            (Mouse, None),
            (Mouse, None),
        ]));
        assert_eq!(list.0.len(), 3);
        assert!(list.0[0].matches(FIXTURE.id, Some("one"), Mouse));
        assert!(list.0[0].rgb());
        assert_eq!(list.refresh(&scan(&[])).0.len(), 1);
    }
}
