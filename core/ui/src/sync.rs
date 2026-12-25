//! Obsługa zgłoszeń RGB poza wątkiem okna. Żywotność sesji kontrolera
//! zależy od aktywnego profilu, a nie od otwartej strony ustawień.
use crate::{Integration, hardware::Hardware};
use ngine_core::{
    config::Rgb,
    desk::{SyncClock, SyncProfile},
    layout::{Element, Layout},
    openrgb::{ColorStream, Controller, Family, Session, StartError},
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
    /// Integracja ogranicza listę kontrolerów do własnych urządzeń.
    Controller(Hardware),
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

#[derive(Clone, Copy)]
struct Job {
    status: Status,
    parts: Parts,
    revision: u64,
}

type State = Arc<Mutex<Job>>;

/// Zapis ręczny i klatka animacji nie mogą minąć się na dwóch połączeniach
/// SDK. Blokadę bierze tylko wątek roboczy, po otwarciu połączenia.
static WRITES: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];

pub(crate) struct Manual {
    family: Family,
    current: Weak<()>,
}

impl Manual {
    pub fn send(self, session: &Session, device: &Controller, color: Rgb) -> bool {
        let Ok(mut output) = session.stream(device) else {
            return false;
        };
        let _writer = WRITES[self.family as usize].lock().unwrap();
        self.current.strong_count() > 0 && output.set_color(color).is_ok()
    }
}

#[derive(Default)]
pub(crate) struct Services {
    workers: RefCell<HashMap<&'static str, State>>,
    pc: Cell<Option<Parts>>,
    manual: RefCell<[Arc<()>; 2]>,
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
    pub fn controls(&self, id: &str, part: Element) -> bool {
        self.workers.borrow().get(id).is_some_and(|state| {
            let job = state.lock().unwrap();
            job.parts.includes(part) && matches!(job.status, Status::Starting | Status::Active)
        })
    }

    pub fn excluded(&self, part: Element) -> bool {
        self.pc.get().is_some_and(|parts| !parts.includes(part))
    }

    pub fn manual(&self, id: &str, family: Family, part: Element) -> Option<Manual> {
        if self.controls(id, part) {
            return None;
        }
        let token = Arc::new(());
        let current = Arc::downgrade(&token);
        self.manual.borrow_mut()[family as usize] = token;
        Some(Manual { family, current })
    }

    pub fn apply(&self, integrations: &'static [Integration], profile: SyncProfile) {
        // Nowa mapa unieważnia wysyłki z poprzedniego widoku, które nadal
        // są w trakcie otwierania połączenia.
        self.manual.take();
        // Brak czytelnej mapy nie jest zgodą na uruchomienie detektorów.
        let layout = (profile.enabled && profile.pc)
            .then(Layout::load)
            .and_then(Result::ok);
        self.pc.set(layout.as_ref().map(Parts::visible));
        let mut workers = self.workers.borrow_mut();
        for entry in integrations {
            let Some(support) = entry.rgb else { continue };
            let parts = match support {
                RgbSupport::Controller(hardware) => self
                    .pc
                    .get()
                    .unwrap_or_default()
                    .for_family(hardware.family),
                _ => Parts::default(),
            };
            if !profile.enabled || (matches!(support, RgbSupport::Controller(_)) && !parts.any()) {
                workers.remove(entry.id);
                continue;
            }
            if !matches!(support, RgbSupport::Engine(_))
                && let Some(state) = workers.get(entry.id)
            {
                let mut job = state.lock().unwrap();
                if matches!(job.status, Status::Starting | Status::Active) {
                    job.parts = parts;
                    job.revision = job.revision.wrapping_add(1);
                    continue;
                }
            }

            let state = Arc::new(Mutex::new(Job {
                status: Status::Starting,
                parts,
                revision: 0,
            }));
            let handle = Arc::downgrade(&state);
            workers.insert(entry.id, state);
            thread::spawn(move || {
                let status = match support {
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
    static SESSIONS: Mutex<[Weak<Session>; 2]> = Mutex::new([Weak::new(), Weak::new()]);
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
    device: Controller,
    output: Option<ColorStream>,
    previous: Option<Rgb>,
}

impl Target {
    fn update(
        &mut self,
        owner: &Session,
        color: Option<Rgb>,
        current: impl FnOnce() -> bool,
    ) -> Result<(), Status> {
        let Some(color) = color else {
            // Po ponownym dodaniu na mapę trzeba odtworzyć nawet identyczną
            // klatkę. Poza mapą użytkownik mógł wysłać ręcznie inny kolor.
            self.output = None;
            self.previous = None;
            return Ok(());
        };
        if self.previous == Some(color) {
            return Ok(());
        }
        let stream = match &mut self.output {
            Some(output) => output,
            slot @ None => slot.insert(owner.stream(&self.device).map_err(|_| Status::Failed)?),
        };
        let _writer = WRITES[self.family as usize].lock().unwrap();
        if current() {
            stream.set_color(color).map_err(|_| Status::Failed)?;
            self.previous = Some(color);
        }
        Ok(())
    }
}

fn stream(hardware: Hardware, handle: &Weak<Mutex<Job>>) -> Result<(), Status> {
    let owner =
        session_if(hardware.family, || handle.strong_count() > 0).map_err(|why| match why {
            StartError::Package => Status::Package,
            StartError::Server => Status::Failed,
        })?;
    let devices = owner.discover().map_err(|_| Status::Failed)?;
    let mut targets = Vec::new();
    for device in devices {
        if device.leds == 0 || !(hardware.matches)(&device) {
            continue;
        }
        targets.push(Target {
            family: hardware.family,
            part: (hardware.position)(&device),
            device,
            output: None,
            previous: None,
        });
    }
    if targets.is_empty() {
        return Err(Status::Missing);
    }
    let mut clock = SyncClock::default();
    let mut previous = 0;
    let request = || handle.upgrade().map(|state| *state.lock().unwrap());
    'frames: while let Some(Job {
        parts, revision, ..
    }) = request()
    {
        let current = || request().is_some_and(|job| job.revision == revision);
        if previous != revision {
            // Po zapisie mapy nie czekamy na wygaśnięcie starej kopii układu.
            clock = SyncClock::default();
            previous = revision;
            for target in &mut targets {
                target.previous = None;
            }
        }
        let frame = clock.frame_if(|layout| {
            targets
                .iter()
                .any(|target| parts.includes(target.part) && layout.includes(target.part, None))
        });
        let Some(frame) = frame.filter(|frame| frame.profile.pc) else {
            if !current() {
                continue;
            }
            return Err(Status::Missing);
        };
        for target in &mut targets {
            if !current() {
                continue 'frames;
            }
            let color = (parts.includes(target.part) && frame.layout.includes(target.part, None))
                .then(|| frame.color(target.part, 0.5));
            target.update(&owner, color, current)?;
        }
        let Some(status) = handle.upgrade() else {
            break;
        };
        status.lock().unwrap().status = Status::Active;
        drop(status);
        let delay = if frame.profile.mode.animated() && frame.profile.brightness > 0.0 {
            60
        } else {
            500
        };
        thread::sleep(Duration::from_millis(delay));
    }
    Ok(())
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
            parts,
            revision: 1,
        }));
        services
            .workers
            .borrow_mut()
            .insert("gigabyte", job.clone());
        assert!(services.controls("gigabyte", Element::Motherboard));
        assert!(
            services
                .manual("gigabyte", Family::Gigabyte, Element::Motherboard)
                .is_none()
        );
        assert!(!services.excluded(Element::Motherboard));
        assert!(!services.controls("gigabyte", Element::Gpu));
        assert!(services.excluded(Element::Gpu));
        let manual = services
            .manual("gigabyte", Family::Gigabyte, Element::Gpu)
            .unwrap();
        assert!(manual.current.strong_count() > 0);
        services.apply(&[], SyncProfile::default());
        assert_eq!(manual.current.strong_count(), 0);
        job.lock().unwrap().status = Status::Failed;
        assert!(!services.controls("gigabyte", Element::Motherboard));
    }
}
