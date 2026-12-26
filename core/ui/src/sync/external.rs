//! Animacje dostawców SDK korzystają z zegara i mapy wspólnego RGB.
//! Kanał każdego procesu jest sekwencyjny. Powolny proces nie może
//! blokować pozostałych ani gromadzić zaległych klatek.
use super::{Job, Status, Targets, allowed, frame_delay};
use ngine_core::{
    config::Rgb,
    desk::{SyncClock, SyncFrame},
    extensions::{self, Catalog},
    layout::{Element, Layout},
};
use std::{
    io,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[derive(PartialEq)]
struct Strip {
    part: Element,
    instance: String,
    leds: usize,
}

#[derive(PartialEq)]
struct Provider {
    digest: String,
    strips: Vec<Strip>,
}

#[derive(Clone, Default)]
pub(super) struct Session {
    providers: Arc<[Provider]>,
    sequence: Arc<Mutex<()>>,
    failed: Arc<AtomicBool>,
}

struct Device<'a> {
    strip: &'a Strip,
    pixels: Vec<Rgb>,
    previous: Vec<Rgb>,
}

impl<'a> Device<'a> {
    fn new(strip: &'a Strip) -> Self {
        Self {
            strip,
            pixels: Vec::with_capacity(strip.leds),
            previous: Vec::with_capacity(strip.leds),
        }
    }

    fn visible(&self, layout: &Layout) -> bool {
        layout.includes(self.strip.part, Some(&self.strip.instance))
    }

    fn release(&mut self, send: impl FnOnce(&str, &[Rgb]) -> io::Result<()>) {
        if !self.previous.is_empty() {
            let _ = send(&self.strip.instance, &[]);
            self.previous.clear();
        }
    }

    fn paint(
        &mut self,
        frame: &SyncFrame,
        send: impl FnOnce(&str, &[Rgb]) -> io::Result<()>,
    ) -> io::Result<bool> {
        if !allowed(self.strip.part, frame.profile.pc) || !self.visible(&frame.layout) {
            self.release(send);
            return Ok(false);
        }
        self.pixels.clear();
        let leds = self.strip.leds;
        self.pixels.extend((0..leds).map(|index| {
            let t = if leds > 1 {
                index as f32 / (leds - 1) as f32
            } else {
                0.5
            };
            frame.instance_color(self.strip.part, Some(&self.strip.instance), t)
        }));
        if self.previous != self.pixels {
            send(&self.strip.instance, &self.pixels)?;
            std::mem::swap(&mut self.previous, &mut self.pixels);
        }
        Ok(true)
    }
}

/// W skanie mogły zmienić się liczba diod i rodzaj urządzenia. Łączymy
/// zatwierdzony katalog z widocznymi egzemplarzami tylko na początku sesji.
fn providers(catalog: &Catalog, targets: &Targets) -> Vec<Provider> {
    let mut groups = Vec::new();
    for package in &catalog.packages {
        if !package.enabled || package.failed {
            continue;
        }
        let mut strips = Vec::new();
        for device in &package.devices {
            if !(1..=512).contains(&device.leds) {
                continue;
            }
            let Some(kind) = crate::DeviceKind::from_id(&device.kind) else {
                continue;
            };
            let part = kind.art();
            let instance = package.instance(device);
            if targets.includes(part, Some(&instance)) {
                strips.push(Strip {
                    part,
                    instance,
                    leds: device.leds,
                });
            }
        }
        if !strips.is_empty() {
            groups.push(Provider {
                digest: package.digest.clone(),
                strips,
            });
        }
    }
    groups
}

fn paint_all(
    devices: &mut Vec<Device<'_>>,
    frame: &SyncFrame,
    current: impl Fn() -> bool,
    failed: &AtomicBool,
    mut send: impl FnMut(&str, &[Rgb]) -> io::Result<()>,
) -> Result<(), Status> {
    let mut active = false;
    devices.retain_mut(|device| {
        if !current() {
            return true;
        }
        match device.paint(frame, &mut send) {
            Ok(visible) => {
                active |= visible;
                true
            }
            Err(_) => {
                // Ponowna próba po skanie. Wadliwe urządzenie nie powinno
                // dostawać kilkunastu żądań na sekundę.
                failed.store(true, Ordering::Relaxed);
                device.release(&mut send);
                false
            }
        }
    });
    if active {
        Ok(())
    } else if devices.is_empty() {
        Err(Status::Failed)
    } else {
        Err(Status::Missing)
    }
}

fn run(
    devices: &mut Vec<Device<'_>>,
    handle: &Weak<Mutex<Job>>,
    failed: &AtomicBool,
) -> Result<(), Status> {
    let mut clock = SyncClock::default();
    let mut last_revision = 0;
    let revision = || handle.upgrade().map(|state| state.lock().unwrap().revision);
    while let Some(current) = revision() {
        if last_revision != current {
            clock = SyncClock::default();
            last_revision = current;
        }
        let frame = clock.frame_if(|layout| devices.iter().any(|d| d.visible(layout)));
        let Some(frame) = frame else {
            if revision() != Some(current) {
                continue;
            }
            return Err(Status::Missing);
        };
        let result = paint_all(
            devices,
            &frame,
            || revision() == Some(current),
            failed,
            extensions::rgb,
        );
        if revision() != Some(current) {
            continue;
        }
        result?;
        if let Some(state) = handle.upgrade() {
            state.lock().unwrap().status = Status::Active;
        }
        thread::sleep(frame_delay(&frame));
    }
    Ok(())
}

fn provider(
    group: &Provider,
    handle: &Weak<Mutex<Job>>,
    failed: &AtomicBool,
) -> Result<(), Status> {
    let mut devices = group.strips.iter().map(Device::new).collect();
    let result = run(&mut devices, handle, failed);
    for device in &mut devices {
        device.release(extensions::rgb);
    }
    result
}

impl Session {
    pub(super) fn refresh(&mut self, targets: &Targets) -> bool {
        self.update(&extensions::catalog(), targets)
    }

    fn update(&mut self, catalog: &Catalog, targets: &Targets) -> bool {
        // Zmiana suwaka SDK też wywołuje skan. Nie przerywamy RGB,
        // jeżeli zmieniły się wyłącznie kontrolki.
        let next = providers(catalog, targets);
        if self.providers.as_ref() == next.as_slice() && !self.failed.load(Ordering::Relaxed) {
            return false;
        }
        self.providers = next.into();
        self.failed = Arc::default();
        true
    }

    pub(super) fn stream(&self, handle: &Weak<Mutex<Job>>) -> Result<(), Status> {
        // Oczekiwanie obejmuje też wysłanie pustych list przez poprzednika.
        // Szybkie wyłączenie i włączenie nie może zakończyć już nowej animacji.
        let _session = self.sequence.lock().unwrap();
        if handle.strong_count() == 0 {
            return Ok(());
        }
        let Some((first, groups)) = self.providers.split_first() else {
            return Err(Status::Missing);
        };
        thread::scope(|scope| {
            let others: Vec<_> = groups
                .iter()
                .map(|group| scope.spawn(move || provider(group, handle, &self.failed)))
                .collect();
            let mut result = provider(first, handle, &self.failed);
            for worker in others {
                if matches!(worker.join(), Ok(Err(Status::Failed)) | Err(_)) {
                    result = Err(Status::Failed);
                }
            }
            result
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DetectedDevice, DeviceKind, Inventory, Report};
    use ngine_core::{
        desk::{SyncMode, SyncProfile},
        extensions::{Manifest, Package},
    };

    fn setup() -> (Catalog, Inventory, Layout) {
        let mut package = Package {
            manifest: Manifest {
                api: 1,
                id: "sample".into(),
                name: "Sample".into(),
                vendor: "Test".into(),
            },
            digest: "one".into(),
            enabled: true,
            failed: false,
            devices: vec![],
        };
        let mut inventory = Inventory::default();
        let mut layout = Layout::default();
        for (id, kind, leds) in [
            ("a", DeviceKind::Mouse, 1),
            ("b", DeviceKind::Mouse, 3),
            ("board", DeviceKind::Motherboard, 10),
            ("gpu", DeviceKind::Gpu, 512),
            ("off", DeviceKind::Headset, 0),
        ] {
            let device = extensions::Device {
                id: id.into(),
                name: id.into(),
                kind: kind.id().into(),
                leds,
                controls: vec![],
            };
            let instance = package.instance(&device);
            layout.set_visible(kind.art(), true);
            layout.assign(kind.art(), &instance, id);
            inventory.reports.push(Report {
                entry: &crate::extensions::INTEGRATION,
                device: DetectedDevice {
                    kind,
                    name: id.into(),
                    instance: Some(instance),
                    shared_rgb: leds > 0,
                },
            });
            package.devices.push(device);
        }
        (
            Catalog {
                packages: vec![package],
                invalid: 0,
            },
            inventory,
            layout,
        )
    }

    fn selected(inventory: &Inventory, layout: &Layout, pc: bool) -> Targets {
        Targets::usb(crate::extensions::INTEGRATION.id, inventory, layout, pc)
    }

    #[test]
    fn only_approved_visible_instances_with_leds_receive_rgb() {
        let (mut catalog, inventory, mut layout) = setup();
        let slot = layout.slots(Element::Mouse).next().unwrap();
        layout.set_visible(slot, false);
        let usb = selected(&inventory, &layout, false);
        let groups = providers(&catalog, &usb);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].strips.len(), 1);
        assert_eq!(groups[0].strips[0].instance, "sdk:sample:b");
        let pc = selected(&inventory, &layout, true);
        let groups = providers(&catalog, &pc);
        assert_eq!(groups[0].strips.len(), 3);
        assert_eq!(groups[0].strips[2].leds, 512);
        catalog.packages[0].enabled = false;
        assert!(providers(&catalog, &pc).is_empty());
        catalog.packages[0].enabled = true;
        catalog.packages[0].failed = true;
        assert!(providers(&catalog, &pc).is_empty());
    }

    #[test]
    fn one_error_does_not_stop_the_next_mouse_or_duplicate_unchanged_pixels() {
        let (catalog, inventory, layout) = setup();
        let groups = providers(&catalog, &selected(&inventory, &layout, false));
        let mut devices: Vec<_> = groups[0].strips.iter().map(Device::new).collect();
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Rainbow,
            ..Default::default()
        };
        let mut frame = SyncFrame::new(profile, layout, vec![], 250);
        let failed = AtomicBool::default();
        let mut events = vec![];
        let mut send = |id: &str, colors: &[Rgb]| {
            events.push((id.to_owned(), colors.to_vec()));
            if id == "sdk:sample:a" {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            Ok(())
        };
        for _ in 0..2 {
            assert!(paint_all(&mut devices, &frame, || true, &failed, &mut send).is_ok());
        }
        assert!(failed.load(Ordering::Relaxed));
        assert_eq!(devices.len(), 1);
        let expected =
            [0., 0.5, 1.].map(|t| frame.instance_color(Element::Mouse, Some("sdk:sample:b"), t));
        let slot = frame.layout.slots(Element::Mouse).nth(1).unwrap();
        frame.layout.set_visible(slot, false);
        assert!(matches!(
            paint_all(&mut devices, &frame, || true, &failed, &mut send),
            Err(Status::Missing)
        ));
        devices[0].release(&mut send);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].1.len(), 1);
        assert_eq!(events[1].1, expected);
        assert_eq!(events[2], ("sdk:sample:b".to_owned(), vec![]));
    }

    #[test]
    fn rescan_restarts_only_when_needed_and_shares_the_release_lock() {
        let (mut catalog, inventory, layout) = setup();
        let targets = selected(&inventory, &layout, false);
        let mut session = Session::default();
        assert!(session.update(&catalog, &targets));
        let old = session.clone();
        catalog.packages[0].devices[0].name = "renamed".into();
        assert!(!session.update(&catalog, &targets));
        catalog.packages[0].devices[0].leds = 12;
        assert!(session.update(&catalog, &targets));
        assert_eq!(session.providers[0].strips[0].leds, 12);
        let release = old.sequence.lock().unwrap();
        assert!(session.sequence.try_lock().is_err());
        drop(release);
        assert!(session.stream(&Weak::new()).is_ok());
        session.failed.store(true, Ordering::Relaxed);
        assert!(session.update(&catalog, &targets));
        assert!(!session.update(&catalog, &targets));
    }
}
