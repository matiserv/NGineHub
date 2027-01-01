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
    /// Klucz USB sprzed przełączenia między kablem a odbiornikiem.
    former: Option<String>,
}

impl DeviceItem {
    pub fn matches(&self, provider: &str, instance: Option<&str>, kind: DeviceKind) -> bool {
        self.report.entry.id == provider
            && self.report.device.instance.as_deref() == instance
            && self.functions.iter().any(|r| r.device.kind == kind)
    }

    /// Nowy klucz urządzenia, które na tej liście stało dotąd pod `instance`.
    pub(crate) fn moved_from(
        &self,
        provider: &str,
        instance: &str,
        kind: DeviceKind,
    ) -> Option<&str> {
        let now = self.report.device.instance.as_deref()?;
        (self.connected
            && self.former.as_deref() == Some(instance)
            && self.matches(provider, Some(now), kind))
        .then_some(now)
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

// Gdy marka przejmie kartę obsługiwaną wcześniej tylko przez rgbNgine,
// nie zostawiamy jej drugiego egzemplarza na liście odłączonych urządzeń.
fn same_card(a: &Report, b: &Report) -> bool {
    same(a, b)
        || (crate::hardware::is_rgbngine(a.entry) || crate::hardware::is_rgbngine(b.entry))
            && identified(a)
            && a.device.instance == b.device.instance
}

/// Kabel i odbiornik mają osobne klucze USB, więc po przełączeniu to samo
/// urządzenie wraca jako nowe. Przy kilku takich samych sztukach nie zgadujemy.
fn relinked(old: &DeviceItem, known: &[DeviceItem], items: &[DeviceItem]) -> Option<usize> {
    use ngine_core::layout::{Link, split_link};
    // LogiNGine sam łączy kabel z odbiornikiem, po numerze egzemplarza z HID++.
    if old.report.entry.id == "lifengine" {
        return None;
    }
    let is_radio = |item: &DeviceItem| split_link(model(&item.name)).1 == Some(Link::Radio);
    let is_twin = |item: &DeviceItem| {
        let (a, b) = (&old.report, &item.report);
        a.entry.id == b.entry.id
            && a.device.kind == b.device.kind
            && identified(b)
            && split_link(model(&old.name)).0 == split_link(model(&item.name)).0
    };
    let is_alone = known.iter().filter(|item| is_twin(item)).count() == 1;
    let mut twins = (0..items.len()).filter(|&at| is_twin(&items[at]));
    let only = twins.next().filter(|_| twins.next().is_none())?;
    (is_alone && is_radio(old) != is_radio(&items[only])).then_some(only)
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
                former: None,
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
            if let Some(i) = items
                .iter()
                .position(|new| same_card(&old.report, &new.report))
                .or_else(|| relinked(old, &self.0, &items))
            {
                let mut new = items.remove(i);
                let moved = old.report.device.instance != new.report.device.instance;
                new.former = match moved {
                    true => old.report.device.instance.clone(),
                    false => old.former.clone(),
                };
                if model(&old.name) == model(&new.name) {
                    new.name.clone_from(&old.name);
                }
                ordered.push(new);
            } else if identified(&old.report) && offline < 32 {
                // A fallback light route disappears as soon as the physical owner
                // becomes known. Keeping it as unplugged would duplicate the device.
                if crate::hardware::is_rgbngine(old.report.entry) {
                    continue;
                }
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
    fn the_same_keyboard_on_a_cable_and_over_its_receiver_is_one_card() {
        let scan = |entries: &[(&str, &str)]| {
            let mut scan = scan(
                &entries
                    .iter()
                    .map(|&(_, id)| (Keyboard, Some(id)))
                    .collect::<Vec<_>>(),
            );
            for report in &mut scan.reports {
                let id = report.device.instance.as_deref();
                let (name, _) = entries
                    .iter()
                    .find(|(_, other)| Some(*other) == id)
                    .unwrap();
                report.device.name = (*name).into();
            }
            scan
        };
        let (cable, radio) = (("Q6", "a"), ("Q6 (2.4 GHz)", "b"));
        let mut list = Directory::default().refresh(&scan(&[radio]));
        for link in [cable, radio, cable] {
            list = list.refresh(&scan(&[link]));
            assert_eq!(list.0.len(), 1);
            assert!(list.0[0].connected);
            assert!(list.0[0].matches(FIXTURE.id, Some(link.1), Keyboard));
            assert_eq!(list.0[0].name, link.0);
            // Otwarta strona ma trafić na nowy klucz.
            let before = if link == cable { radio } else { cable };
            let moved = list.0[0].moved_from(FIXTURE.id, before.1, Keyboard);
            assert_eq!(moved, Some(link.1));
            assert_eq!(list.0[0].moved_from(FIXTURE.id, before.1, Mouse), None);
        }
        // Odłączona całkiem zostaje na liście, a inny model jej nie zastąpi.
        let other = list.refresh(&scan(&[("K3 (2.4 GHz)", "c")]));
        assert_eq!(other.0.len(), 2);
        assert!(!other.0[0].connected);
        // Przy dwóch takich samych nie wiadomo, która przeszła na odbiornik.
        let twins = Directory::default().refresh(&scan(&[cable, ("Q6", "c")]));
        assert_eq!(twins.refresh(&scan(&[("Q6", "c"), radio])).0.len(), 3);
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

    #[test]
    fn fallback_does_not_leave_a_second_card_after_reclassification_or_disable() {
        use crate::devices::tests::{DPI, USB_RGB, mouse, organize};
        let generic = Directory::default().refresh(&organize(vec![mouse(&USB_RGB, "a")]));
        let mut dedicated = mouse(&DPI, "a");
        dedicated.device.kind = Keyboard;
        let known = generic.refresh(&organize(vec![dedicated]));
        assert_eq!(known.0.len(), 1);
        assert!(known.0[0].matches(DPI.id, Some("a"), Keyboard));
        assert!(generic.refresh(&Inventory::default()).0.is_empty());
    }

    #[test]
    fn switching_the_lighting_provider_never_creates_a_second_mouse_card() {
        use crate::devices::tests::{DPI, USB_RGB, mouse, organize};
        let rgb = mouse(&USB_RGB, "one");
        let controls = mouse(&DPI, "one");
        let mut directory = Directory::default();
        for (reports, provider, lights) in [
            (vec![rgb.clone()], USB_RGB.id, true),
            (vec![rgb.clone(), controls.clone()], DPI.id, true),
            (vec![controls.clone()], DPI.id, false),
            (vec![controls, rgb.clone()], DPI.id, true),
            (vec![rgb], USB_RGB.id, true),
        ] {
            directory = directory.refresh(&organize(reports));
            assert_eq!(directory.0.len(), 1);
            let item = &directory.0[0];
            assert!(item.connected && item.matches(provider, Some("one"), Mouse));
            assert_eq!(item.rgb(), lights);
        }
    }
}
