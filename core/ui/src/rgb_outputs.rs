//! Physical outputs keep their controller indices even when the editor hides them.
//! A mask belongs to the device instance, never to a profile or translated name.
use crate::{
    Integration, RgbSupport,
    device_panel::Device,
    hardware::{self, Identified},
    sync::Services,
};
use gpui::App;
use ngine_core::{
    adapters::Adapter,
    config::Rgb,
    device::{LightZone, Setting},
    layout::Element,
    lights::{self, Shape, outputs::Settings},
    openrgb::{Family, LedZone},
    t,
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Port {
    pub id: String,
    pub start: usize,
    pub count: usize,
    label: Label,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Label {
    Raw(Option<LightZone>),
    Named(String),
    Fusion,
}

impl Port {
    pub fn title(&self, logo: bool) -> String {
        match &self.label {
            Label::Raw(Some(zone)) => Setting::ZoneColour(*zone).label(),
            Label::Raw(None) | Label::Fusion if !logo => {
                t!("lights.channel_number", self.start + 1)
            }
            Label::Named(name) => name.clone(),
            _ => t!("lights.strip").into(),
        }
    }

    pub fn alias_id(&self) -> String {
        match self.label {
            Label::Raw(Some(LightZone::Extra(n))) => format!("zone/{n}"),
            Label::Raw(Some(zone)) => format!("zone/{zone:?}"),
            Label::Raw(None) => format!("zone/{}", self.start + 1),
            _ => self.id.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Map {
    pub ports: Arc<[Port]>,
    pub fusion: bool,
    pub logo: Option<usize>,
}

impl Map {
    pub fn physical(instance: &str, shape: Option<&Shape>) -> Option<Self> {
        let ports = lights::argb::ports(instance)?;
        let counts = lights::argb::lengths(instance, &ports);
        let mut start = 0;
        let ports = ports
            .iter()
            .zip(counts)
            .map(|(p, count)| {
                let port = Port {
                    id: p.id.clone(),
                    label: Label::Named(p.label.clone()),
                    start,
                    count,
                };
                start += count;
                port
            })
            .collect();
        if shape.is_some_and(|s| s.spots().len() != start) {
            return None;
        }
        Some(Self {
            ports,
            ..Default::default()
        })
    }

    pub fn native(shape: &Shape) -> Self {
        let ports = shape
            .spots()
            .iter()
            .enumerate()
            .filter(|(_, spot)| spot.key.is_none())
            .map(|(start, spot)| Port {
                id: format!("led/{start}"),
                start,
                count: 1,
                label: Label::Raw(spot.name),
            })
            .collect();
        Self {
            ports,
            ..Self::default()
        }
    }

    pub fn controller(family: Family, part: Element, shape: &Shape, zones: &[LedZone]) -> Self {
        if zones.is_empty() {
            return Self::native(shape);
        }
        // OpenRGB 1.1 creates five generic slots for every Fusion 2 GPU.
        // Do not infer this layout from the number of LEDs alone.
        let fusion = family == Family::Gigabyte
            && part == Element::Gpu
            && shape.spots().len() == 5
            && zones.len() == 5
            && zones.iter().enumerate().all(|(i, z)| {
                z.start == i
                    && z.count == 1
                    && z.name.eq_ignore_ascii_case(&format!("GPU zone {}", i + 1))
            });
        let ports = zones
            .iter()
            .map(|z| Port {
                id: format!("output/{}", z.name),
                start: z.start,
                count: z.count,
                label: if fusion {
                    Label::Fusion
                } else {
                    Label::Named(z.name.clone())
                },
            })
            .collect();
        Self {
            ports,
            fusion,
            logo: None,
        }
    }

    pub fn enabled(&self, settings: &Settings, key: &str, port: &Port) -> bool {
        settings.enabled(key, &port.id, self.logo.is_none_or(|n| n == port.start))
    }

    pub fn profile_key<'a>(&self, key: &'a str) -> &'a str {
        if let Some((_, instance)) = key.split_once('/')
            && lights::argb::registered(instance)
        {
            return instance;
        }
        key
    }

    pub fn paint(&self, key: &str, test: Option<&str>, colors: &mut [Rgb]) {
        if self.ports.is_empty() {
            return;
        }
        let profile = lights::argb::current(self.profile_key(key));
        if profile.is_empty() && test.is_none() {
            return;
        }
        for port in &*self.ports {
            let Some(range) = colors.get_mut(port.start..port.start.saturating_add(port.count))
            else {
                continue;
            };
            let setup = profile.get(&port.id);
            if Some(port.id.as_str()) == test {
                lights::argb::mark(
                    &mut range[..setup.map_or(port.count, |s| s.active(port.count))],
                );
            }
            if let Some(setup) = setup {
                setup.apply(range);
            }
        }
    }

    pub fn mask(&self, settings: &Settings, key: &str, colors: &mut [Rgb]) {
        if self.ports.is_empty() {
            settings.mask_native(key, colors);
            return;
        }
        for port in self.ports.iter() {
            if !self.enabled(settings, key, port)
                && let Some(range) =
                    colors.get_mut(port.start..port.start.saturating_add(port.count))
            {
                range.fill(Rgb(0, 0, 0));
            }
        }
    }

    pub fn hidden(&self, settings: &Settings, key: &str, len: usize) -> Vec<bool> {
        let mut hidden = vec![false; len];
        let profile = lights::argb::current(self.profile_key(key));
        for port in self.ports.iter() {
            let active = if self.enabled(settings, key, port) {
                profile
                    .get(&port.id)
                    .map_or(port.count, |s| s.active(port.count))
            } else {
                0
            };
            if let Some(range) = hidden
                .get_mut(port.start.saturating_add(active)..port.start.saturating_add(port.count))
            {
                range.fill(true);
            }
        }
        hidden
    }
}

// One reported board variant. Neither DXGI's marketing name nor OpenRGB's
// index uniquely identifies a card in a multi-GPU system.
fn logo_channel(name: &str, adapters: &[Adapter]) -> Option<usize> {
    let mut matched = adapters.iter().filter(|a| a.subsystem_vendor() == 0x1458);
    let gpu = matched.next()?;
    let name = name.to_ascii_lowercase().replace(' ', "");
    (matched.next().is_none()
        && name.contains("rtx3060ti")
        && (gpu.vendor, gpu.device, gpu.subsystem) == (0x10de, 0x2489, 0x405e1458))
        .then_some(4)
}

pub(crate) fn apply_gpu_defaults(devices: &mut [Identified], read: impl FnOnce() -> Vec<Adapter>) {
    let mut cards = devices.iter_mut().filter(|d| d.part == Element::Gpu);
    if let Some(card) = cards.next()
        && card.outputs.fusion
        && cards.next().is_none()
    {
        card.outputs.logo = logo_channel(&card.device.name, &read());
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub name: String,
    pub part: Element,
    pub map: Map,
}

#[derive(Default)]
struct Visited(BTreeMap<String, Entry>);
impl gpui::Global for Visited {}

// Native integrations supply their actual lighting geometry when their panel
// opens. Never open a HID device merely to populate Settings.
pub(crate) fn for_panel(integration: &Integration, device: &Device, cx: &mut App) -> Map {
    let Some(lights) = &device.lights else {
        return Map::default();
    };
    if let Some(map) = Map::physical(&device.instance, Some(&lights.shape)) {
        return map;
    }
    if let Some(target) = hardware::target(integration, device, cx) {
        return target.outputs;
    }
    if device.instance.is_empty()
        || (integration.isolated)()
        || matches!(integration.rgb, Some(RgbSupport::Controller(_)))
    {
        return Map::default();
    }
    let map = Map::native(&lights.shape);
    let key = lights::key(device.kind.art(), &device.instance);
    cx.default_global::<Visited>().0.insert(
        key,
        Entry {
            name: device.name.clone(),
            part: device.kind.art(),
            map: map.clone(),
        },
    );
    map
}

pub(crate) fn available(entries: &[Integration], cx: &App) -> BTreeMap<String, Entry> {
    let mut list = discovered(entries, cx);
    list.retain(|_, entry| entry.map.ports.iter().any(|p| p.count > 0));
    list
}

pub(crate) fn discovered(entries: &[Integration], cx: &App) -> BTreeMap<String, Entry> {
    let mut list = cx
        .try_global::<Visited>()
        .map(|known| known.0.clone())
        .unwrap_or_default();
    if let Some(inventory) = cx.try_global::<crate::Inventory>()
        && inventory.scanned
    {
        let mut present = std::collections::BTreeSet::new();
        for report in &inventory.reports {
            let device = &report.device;
            let Some(id) = device.instance.as_deref().filter(|id| !id.is_empty()) else {
                continue;
            };
            let part = device.kind.art();
            let key = lights::key(part, id);
            present.insert(key.clone());
            if device.shared_rgb && report.entry.rgb.is_some() {
                if let Some(map) = Map::physical(id, None) {
                    list.insert(
                        key,
                        Entry {
                            name: device.name.clone(),
                            part,
                            map,
                        },
                    );
                    continue;
                }
                list.entry(key)
                    .or_insert_with(|| Entry {
                        name: device.name.clone(),
                        part,
                        map: Map::default(),
                    })
                    .name
                    .clone_from(&device.name);
            }
        }
        list.retain(|key, _| present.contains(key));
    }
    if let Some(services) = cx.try_global::<Services>() {
        for entry in entries {
            if let Some(RgbSupport::Controller(h)) = entry.rgb
                && let Some(roster) = services.sessions.roster(h.family)
            {
                for target in roster
                    .devices
                    .iter()
                    .filter(|t| t.paintable || t.digital.is_some())
                {
                    list.insert(
                        target.key(),
                        Entry {
                            name: list
                                .get(&target.key())
                                .map(|e| e.name.clone())
                                .unwrap_or_else(|| target.device.name.clone()),
                            part: target.part,
                            map: target.outputs.clone(),
                        },
                    );
                }
            }
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    fn adapter(subsystem: u32) -> Adapter {
        Adapter {
            vendor: 0x10de,
            device: 0x2489,
            subsystem,
            name: "RTX 3060 Ti".into(),
        }
    }
    fn zones() -> Vec<LedZone> {
        (0..5)
            .map(|start| LedZone {
                start,
                count: 1,
                name: format!("GPU zone {}", start + 1),
            })
            .collect()
    }
    #[test]
    fn only_a_matching_unambiguous_card_defaults_to_channel_five() {
        let model = "Gigabyte GeForce RTX 3060 Ti GAMING OC LHR";
        let gpu = adapter(0x405e1458);
        let other = adapter(0x405f1458);
        assert_eq!(logo_channel(model, std::slice::from_ref(&gpu)), Some(4));
        assert_eq!(logo_channel(model, std::slice::from_ref(&other)), None);
        assert_eq!(logo_channel("RTX 3060", std::slice::from_ref(&gpu)), None);
        assert_eq!(logo_channel(model, &[gpu, other]), None);
        let shape = Shape::line(Element::Gpu, 5);
        let mut ports = zones();
        let mut map = Map::controller(Family::Gigabyte, Element::Gpu, &shape, &ports);
        assert!(map.fusion);
        let defaults = Settings::default();
        assert_eq!(map.hidden(&defaults, "gpu", 5), [false; 5]);
        map.logo = Some(4);
        assert_eq!(
            map.hidden(&defaults, "gpu", 5),
            [true, true, true, true, false]
        );
        let mut frame = [Rgb(44, 55, 66); 5];
        map.mask(&defaults, "gpu", &mut frame);
        assert_eq!(&frame[..4], &[Rgb(0, 0, 0); 4]);
        assert_eq!(frame[4], Rgb(44, 55, 66));
        assert!(!Map::controller(Family::Msi, Element::Gpu, &shape, &ports).fusion);
        ports[0].name = "Fan".to_owned();
        assert!(!Map::controller(Family::Gigabyte, Element::Gpu, &shape, &ports).fusion);
    }
}
