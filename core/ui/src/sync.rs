//! Obsługa zgłoszeń RGB poza wątkiem okna. Żywotność sesji kontrolera
//! zależy od aktywnego profilu, a nie od otwartej strony ustawień.
mod external;

use crate::{Integration, hardware::Hardware};
use ngine_core::{
    config::Rgb,
    desk::{SyncClock, SyncFrame, SyncProfile},
    layout::{Element, Layout},
    openrgb::{ColorStream, Controller, Family, LedZone, Session, StartError},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    thread,
    time::Duration,
};

#[derive(Clone, Copy)]
pub enum RgbSupport {
    /// Osobny silnik czyta wspólny profil również po zamknięciu okna.
    Engine(fn() -> bool),
    /// Sterownik zostaje w procesie huba.
    Embedded,
    /// Zatwierdzeni dostawcy SDK. Każdy zgłasza własne egzemplarze i liczbę LED.
    External,
    /// Integracja ogranicza listę kontrolerów do własnych urządzeń.
    Controller(Hardware),
}

impl RgbSupport {
    fn uses_inventory(self) -> bool {
        match self {
            Self::External => true,
            Self::Controller(h) => !h.family.pc(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Status {
    Starting,
    Active,
    Missing,
    Package,
    Failed,
}

/// Zakres pracy sterownika. Ukrycie np. RAM nie zatrzymuje animacji płyty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Parts {
    board: bool,
    gpu: bool,
    ram: bool,
}

impl Parts {
    fn visible(layout: &Layout) -> Self {
        Self {
            board: layout.includes(Element::Motherboard, None),
            gpu: layout.includes(Element::Gpu, None),
            ram: layout.includes(Element::Ram, None),
        }
    }

    fn for_family(self, family: Family) -> Self {
        match family {
            Family::Razer => Self::default(),
            Family::Gigabyte => self,
            Family::Gainward => Self {
                gpu: self.gpu,
                ..Self::default()
            },
        }
    }

    fn includes(self, part: Element) -> bool {
        match part {
            Element::Motherboard => self.board,
            Element::Gpu => self.gpu,
            Element::Ram => self.ram,
            _ => false,
        }
    }

    fn any(self) -> bool {
        self.board || self.gpu || self.ram
    }
}

/// Wiele urządzeń USB tej samej kategorii może być na mapie jednocześnie.
#[derive(Clone, PartialEq, Eq)]
enum Targets {
    Pc(Parts),
    Usb(Arc<[(Element, String)]>),
}

impl Targets {
    fn usb(id: &str, inventory: &crate::Inventory, layout: &Layout, pc: bool) -> Self {
        let devices = inventory
            .reports
            .iter()
            .filter(|r| r.entry.id == id && r.device.shared_rgb)
            .filter_map(|r| {
                let part = r.device.kind.art();
                let instance = r.device.instance.as_deref()?;
                (allowed(part, pc) && layout.includes(part, Some(instance)))
                    .then(|| (part, instance.to_owned()))
            })
            .collect();
        Self::Usb(devices)
    }

    fn includes(&self, part: Element, instance: Option<&str>) -> bool {
        match self {
            Self::Pc(parts) => parts.includes(part),
            Self::Usb(devices) => devices
                .iter()
                .any(|(kind, id)| *kind == part && Some(id.as_str()) == instance),
        }
    }

    fn any(&self) -> bool {
        match self {
            Self::Pc(parts) => parts.any(),
            Self::Usb(devices) => !devices.is_empty(),
        }
    }
}

fn allowed(part: Element, pc: bool) -> bool {
    pc || !matches!(part, Element::Motherboard | Element::Gpu | Element::Ram)
}

#[derive(Clone)]
struct Job {
    status: Status,
    targets: Targets,
    revision: u64,
}

type State = Arc<Mutex<Job>>;

/// Zapis ręczny i klatka animacji nie mogą minąć się na dwóch połączeniach
/// SDK. Blokadę bierze tylko wątek roboczy, po otwarciu połączenia.
static WRITES: [Mutex<()>; Family::COUNT] = [const { Mutex::new(()) }; Family::COUNT];

pub(crate) struct Manual {
    family: Family,
    current: Weak<()>,
}

impl Manual {
    pub fn send(
        self,
        session: &Session,
        device: &Controller,
        zone: Option<&LedZone>,
        from: Rgb,
        to: Rgb,
    ) -> bool {
        let Ok(mut output) = session.stream(device) else {
            return false;
        };
        let _writer = WRITES[self.family as usize].lock().unwrap();
        self.current.strong_count() > 0 && output.paint(zone, from, to).is_ok()
    }
}

#[derive(Default)]
pub(crate) struct Services {
    workers: RefCell<HashMap<&'static str, State>>,
    // Po wyłączeniu usuwamy Job natychmiast. Starszy wątek musi skończyć
    // oddawanie urządzeń przed pierwszą klatką następnej sesji.
    external: RefCell<HashMap<&'static str, external::Session>>,
    pc: Cell<Option<Parts>>,
    layout: RefCell<Option<Layout>>,
    manual: RefCell<[Arc<()>; Family::COUNT]>,
}

impl gpui::Global for Services {}

impl Services {
    pub fn status(&self, id: &str) -> Option<Status> {
        self.workers
            .borrow()
            .get(id)
            .map(|state| state.lock().unwrap().status)
    }

    /// Stan konkretnego kontrolera. Pozostałe kontrolery tej samej marki
    /// mogą w tym czasie pracować w zupełnie innym trybie.
    pub fn controls(&self, id: &str, part: Element, instance: Option<&str>) -> bool {
        self.workers.borrow().get(id).is_some_and(|state| {
            let job = state.lock().unwrap();
            job.targets.includes(part, instance)
                && matches!(job.status, Status::Starting | Status::Active)
        })
    }

    pub fn excluded(&self, part: Element, instance: Option<&str>) -> bool {
        if instance.is_some() {
            return self
                .layout
                .borrow()
                .as_ref()
                .is_some_and(|layout| !layout.includes(part, instance));
        }
        self.pc.get().is_some_and(|parts| !parts.includes(part))
    }

    pub fn manual(
        &self,
        id: &str,
        family: Family,
        part: Element,
        instance: Option<&str>,
    ) -> Option<Manual> {
        if self.controls(id, part, instance) {
            return None;
        }
        let token = Arc::new(());
        let current = Arc::downgrade(&token);
        self.manual.borrow_mut()[family as usize] = token;
        Some(Manual { family, current })
    }

    pub fn apply(
        &self,
        integrations: &'static [Integration],
        profile: SyncProfile,
        inventory: &crate::Inventory,
    ) {
        self.manual.take();
        self.update(integrations, profile, inventory, false);
    }

    /// Skan USB nie powinien włączać ani restartować silników innych producentów.
    pub fn refresh_usb(&self, entries: &'static [Integration], inventory: &crate::Inventory) {
        if !entries
            .iter()
            .any(|e| e.rgb.is_some_and(RgbSupport::uses_inventory) && !(e.isolated)())
        {
            return;
        }
        self.update(
            entries,
            SyncProfile::load().unwrap_or_default(),
            inventory,
            true,
        );
    }

    fn update(
        &self,
        integrations: &'static [Integration],
        profile: SyncProfile,
        inventory: &crate::Inventory,
        usb_only: bool,
    ) {
        let layout = profile.enabled.then(Layout::load).and_then(Result::ok);
        self.pc
            .set(layout.as_ref().filter(|_| profile.pc).map(Parts::visible));
        self.layout.replace(layout.clone());
        let mut workers = self.workers.borrow_mut();
        for entry in integrations {
            let Some(support) = entry.rgb else { continue };
            let usb = support.uses_inventory();
            if usb_only && !usb {
                continue;
            }
            if matches!(support, RgbSupport::External) && (entry.isolated)() {
                workers.remove(entry.id);
                continue;
            }
            let targets = match support {
                RgbSupport::Controller(h) if h.family.pc() => {
                    Targets::Pc(self.pc.get().unwrap_or_default().for_family(h.family))
                }
                RgbSupport::Controller(_) | RgbSupport::External => {
                    let Some(layout) = layout.as_ref() else {
                        workers.remove(entry.id);
                        continue;
                    };
                    Targets::usb(entry.id, inventory, layout, profile.pc)
                }
                _ => Targets::Pc(Parts::default()),
            };
            if !profile.enabled
                || (matches!(support, RgbSupport::Controller(_) | RgbSupport::External)
                    && !targets.any())
            {
                workers.remove(entry.id);
                continue;
            }
            let mut rescan = false;
            let session = matches!(support, RgbSupport::External).then(|| {
                let mut sessions = self.external.borrow_mut();
                let session = sessions.entry(entry.id).or_default();
                rescan = session.refresh(&targets);
                session.clone()
            });
            if !matches!(support, RgbSupport::Engine(_))
                && let Some(state) = workers.get(entry.id)
            {
                let mut job = state.lock().unwrap();
                // Po zmianie zestawu USB odczytujemy ponownie kontrolery i ich matryce.
                if matches!(job.status, Status::Starting | Status::Active)
                    && !rescan
                    && (!usb || job.targets == targets)
                {
                    if !usb_only {
                        job.targets = targets;
                        job.revision = job.revision.wrapping_add(1);
                    }
                    continue;
                }
            }

            let state = Arc::new(Mutex::new(Job {
                status: Status::Starting,
                targets,
                revision: 0,
            }));
            let handle = Arc::downgrade(&state);
            workers.insert(entry.id, state);
            thread::spawn(move || {
                let status = match support {
                    RgbSupport::External => session.unwrap().stream(&handle),
                    RgbSupport::Controller(hardware) => stream(hardware, &handle),
                    RgbSupport::Engine(start) if !start() => Err(Status::Failed),
                    _ => Ok(()),
                };
                if let Some(state) = handle.upgrade() {
                    state.lock().unwrap().status = status.err().unwrap_or(Status::Active);
                }
            });
        }
    }
}

/// Panel ręcznego sterowania i animator współdzielą proces OpenRGB.
// Uruchomienie może pobrać pakiet. Wywoływać wyłącznie w tle.
pub(crate) fn session(family: Family) -> Result<Arc<Session>, StartError> {
    session_if(family, || true)
}

fn session_if(family: Family, needed: impl FnOnce() -> bool) -> Result<Arc<Session>, StartError> {
    static SESSIONS: Mutex<[Weak<Session>; Family::COUNT]> =
        Mutex::new([const { Weak::new() }; Family::COUNT]);
    let mut sessions = SESSIONS.lock().unwrap();
    // Oczekiwanie na instalację pakietu przez drugą integrację mogło
    // potrwać dłużej niż zgoda na synchronizację tego kontrolera.
    if !needed() {
        return Err(StartError::Server);
    }
    let slot = &mut sessions[family as usize];
    if let Some(existing) = slot.upgrade() {
        return Ok(existing);
    }
    let fresh = Arc::new(Session::open(family)?);
    *slot = Arc::downgrade(&fresh);
    Ok(fresh)
}

struct Target {
    family: Family,
    part: Element,
    instance: Option<String>,
    device: Controller,
    output: Option<ColorStream>,
    previous: Vec<Rgb>,
    pixels: Vec<Rgb>,
}

impl Target {
    fn selected(&self, targets: &Targets, layout: &Layout) -> bool {
        let id = self.instance.as_deref();
        targets.includes(self.part, id) && layout.includes(self.part, id)
    }

    fn update(
        &mut self,
        owner: &Session,
        frame: Option<&SyncFrame>,
        current: impl FnOnce() -> bool,
    ) -> Result<(), Status> {
        let Some(frame) = frame else {
            self.output = None;
            self.previous.clear();
            return Ok(());
        };
        let stream = match &mut self.output {
            Some(output) => output,
            slot @ None => slot.insert(owner.stream(&self.device).map_err(|_| Status::Failed)?),
        };
        self.pixels.clear();
        sample_pixels(
            frame,
            self.part,
            self.instance.as_deref(),
            self.device.leds,
            stream.positions(),
            &mut self.pixels,
        );
        if self.pixels == self.previous {
            return Ok(());
        }
        let _writer = WRITES[self.family as usize].lock().unwrap();
        if current() {
            stream
                .set_colors(&self.pixels)
                .map_err(|_| Status::Failed)?;
            std::mem::swap(&mut self.pixels, &mut self.previous);
        }
        Ok(())
    }
}

/// Macierz podaje pozycje diod klawiatury. Pojedyncza dioda trafia na
/// środek, a strefy bez geometrii liniowo na dłuższą oś urządzenia.
fn sample_pixels(
    frame: &SyncFrame,
    part: Element,
    instance: Option<&str>,
    count: usize,
    positions: &[Option<(f32, f32)>],
    pixels: &mut Vec<Rgb>,
) {
    for index in 0..count {
        let color = match positions.get(index) {
            Some(Some((x, y))) => frame.instance_point(part, instance, *x, *y),
            Some(None) => frame.instance_point(part, instance, 0.5, 0.5),
            None => {
                let t = if count > 1 {
                    index as f32 / (count - 1) as f32
                } else {
                    0.5
                };
                frame.instance_color(part, instance, t)
            }
        };
        pixels.push(color);
    }
}

fn stream(hardware: Hardware, handle: &Weak<Mutex<Job>>) -> Result<(), Status> {
    let owner =
        session_if(hardware.family, || handle.strong_count() > 0).map_err(|why| match why {
            StartError::Package => Status::Package,
            StartError::Server => Status::Failed,
        })?;
    let devices = owner.discover().map_err(|_| Status::Failed)?;
    let mut targets: Vec<_> = devices
        .into_iter()
        .filter_map(|d| hardware.target(d))
        .map(|identified| Target {
            family: hardware.family,
            part: (hardware.position)(&identified.device),
            instance: identified.instance,
            device: identified.device,
            output: None,
            previous: Vec::new(),
            pixels: Vec::new(),
        })
        .collect();
    if targets.is_empty() {
        return Err(Status::Missing);
    }
    let mut clock = SyncClock::default();
    let mut previous = 0;
    let request = || handle.upgrade().map(|state| state.lock().unwrap().clone());
    'frames: while let Some(Job {
        targets: selected,
        revision,
        ..
    }) = request()
    {
        let current = || request().is_some_and(|job| job.revision == revision);
        if previous != revision {
            // Po zapisie mapy nie czekamy na wygaśnięcie starej kopii układu.
            clock = SyncClock::default();
            previous = revision;
            for target in &mut targets {
                target.previous.clear();
            }
        }
        let frame = clock.frame_if(|layout| {
            targets
                .iter()
                .any(|target| target.selected(&selected, layout))
        });
        let Some(frame) = frame.filter(|frame| !hardware.family.pc() || frame.profile.pc) else {
            if !current() {
                continue;
            }
            return Err(Status::Missing);
        };
        for target in &mut targets {
            if !current() {
                continue 'frames;
            }
            let active = target.selected(&selected, &frame.layout);
            target.update(&owner, active.then_some(&frame), current)?;
        }
        let Some(status) = handle.upgrade() else {
            break;
        };
        status.lock().unwrap().status = Status::Active;
        drop(status);
        thread::sleep(frame_delay(&frame));
    }
    Ok(())
}

fn frame_delay(frame: &SyncFrame) -> Duration {
    let active = frame.profile.animated() && frame.profile.brightness > 0.0;
    Duration::from_millis(if active { 60 } else { 500 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pc_uses_only_the_components_on_the_map_and_supported_by_its_driver() {
        let mut layout = Layout::default();
        layout.set_visible(Element::Motherboard, false);
        layout.set_visible(Element::Gpu, false);
        layout.set_visible(Element::Ram, false);
        layout.set_visible(Element::Case, true);
        let parts = Parts::visible(&layout);
        assert!(!parts.for_family(Family::Gigabyte).any());
        assert!(!parts.for_family(Family::Gainward).any());
        layout.set_visible(Element::Ram, true);
        let ram = Parts::visible(&layout);
        assert!(ram.for_family(Family::Gigabyte).includes(Element::Ram));
        assert!(!ram.for_family(Family::Gainward).any());
        layout.set_visible(Element::Motherboard, true);
        layout.set_visible(Element::Gpu, true);
        let all = Parts::visible(&layout);
        let gainward = all.for_family(Family::Gainward);
        assert!(gainward.includes(Element::Gpu));
        assert!(!gainward.includes(Element::Motherboard));
        assert!(!gainward.includes(Element::Ram));
        assert!(
            all.for_family(Family::Gigabyte)
                .includes(Element::Motherboard)
        );
        assert!(!all.includes(Element::Case));
    }

    #[test]
    fn active_board_leaves_hidden_gpu_available_for_manual_updates() {
        let services = Services::default();
        let parts = Parts {
            board: true,
            ..Default::default()
        };
        services.pc.set(Some(parts));
        let job = Arc::new(Mutex::new(Job {
            status: Status::Active,
            targets: Targets::Pc(parts),
            revision: 1,
        }));
        services
            .workers
            .borrow_mut()
            .insert("gigabyte", job.clone());
        assert!(services.controls("gigabyte", Element::Motherboard, None));
        assert!(
            services
                .manual("gigabyte", Family::Gigabyte, Element::Motherboard, None)
                .is_none()
        );
        assert!(!services.excluded(Element::Motherboard, None));
        assert!(!services.controls("gigabyte", Element::Gpu, None));
        assert!(services.excluded(Element::Gpu, None));
        let manual = services
            .manual("gigabyte", Family::Gigabyte, Element::Gpu, None)
            .unwrap();
        assert!(manual.current.strong_count() > 0);
        services.apply(&[], SyncProfile::default(), &crate::Inventory::default());
        assert_eq!(manual.current.strong_count(), 0);
        job.lock().unwrap().status = Status::Failed;
        assert!(!services.controls("gigabyte", Element::Motherboard, None));
    }

    #[test]
    fn usb_sync_follows_each_mouse_and_the_keyboard_matrix_without_pc_opt_in() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "Basilisk #1");
        layout.assign(Element::Mouse, "b", "Basilisk #2");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.set_visible(second, false);
        let selected = Targets::Usb(vec![(Element::Mouse, "a".to_owned())].into());
        assert!(selected.includes(Element::Mouse, Some("a")));
        assert!(!selected.includes(Element::Mouse, Some("b")));
        assert!(!selected.includes(Element::Mouse, None));
        let profile = SyncProfile {
            enabled: true,
            mode: ngine_core::desk::SyncMode::Rainbow,
            ..Default::default()
        };
        assert!(!profile.pc && !Family::Razer.pc());
        let frame = SyncFrame::new(profile, layout, vec![], 250);
        let mut pixels = Vec::new();
        sample_pixels(
            &frame,
            Element::Keyboard,
            None,
            3,
            &[Some((1., 0.)), None, Some((0., 0.))],
            &mut pixels,
        );
        assert_eq!(
            pixels[0],
            frame.instance_point(Element::Keyboard, None, 1., 0.)
        );
        assert_eq!(
            pixels[1],
            frame.instance_point(Element::Keyboard, None, 0.5, 0.5)
        );
        assert_ne!(pixels[0], pixels[2]);
    }
}
