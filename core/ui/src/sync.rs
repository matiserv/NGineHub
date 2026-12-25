//! Obsługa zgłoszeń RGB poza wątkiem okna. Żywotność sesji kontrolera
//! zależy od aktywnego profilu, a nie od otwartej strony ustawień.
use crate::{Integration, hardware::Hardware};
use ngine_core::{
    desk::{SyncClock, SyncMode, SyncProfile},
    openrgb::{Family, Session, StartError},
};
use std::{
    cell::RefCell,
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

type State = Arc<Mutex<Status>>;

#[derive(Default)]
pub(crate) struct Services {
    workers: RefCell<HashMap<&'static str, State>>,
}

impl gpui::Global for Services {}

impl Services {
    pub fn status(&self, id: &str) -> Option<Status> {
        self.workers
            .borrow()
            .get(id)
            .map(|state| *state.lock().unwrap())
    }

    pub fn apply(&self, integrations: &'static [Integration], profile: SyncProfile) {
        let mut workers = self.workers.borrow_mut();
        for entry in integrations {
            let Some(support) = entry.rgb else { continue };
            if !profile.enabled || (!profile.pc && matches!(support, RgbSupport::Controller(_))) {
                workers.remove(entry.id);
                continue;
            }
            if workers.get(entry.id).is_some_and(|state| {
                matches!(*state.lock().unwrap(), Status::Starting | Status::Active)
            }) && !matches!(support, RgbSupport::Engine(_))
            {
                continue;
            }

            let state = Arc::new(Mutex::new(Status::Starting));
            let handle = Arc::downgrade(&state);
            workers.insert(entry.id, state);
            thread::spawn(move || {
                let status = match support {
                    RgbSupport::Controller(hardware) => stream(hardware, &handle),
                    RgbSupport::Engine(start) if !start() => Err(Status::Failed),
                    _ => Ok(()),
                };
                if let Some(state) = handle.upgrade() {
                    *state.lock().unwrap() = status.err().unwrap_or(Status::Active);
                }
            });
        }
    }
}

/// Panel ręcznego sterowania i animator współdzielą proces OpenRGB.
// Uruchomienie może pobrać pakiet. Wywoływać wyłącznie w tle.
pub(crate) fn session(family: Family) -> Result<Arc<Session>, StartError> {
    static SESSIONS: Mutex<[Weak<Session>; 2]> = Mutex::new([Weak::new(), Weak::new()]);
    let mut sessions = SESSIONS.lock().unwrap();
    let slot = &mut sessions[family as usize];
    if let Some(existing) = slot.upgrade() {
        return Ok(existing);
    }
    let fresh = Arc::new(Session::open(family)?);
    *slot = Arc::downgrade(&fresh);
    Ok(fresh)
}

fn stream(hardware: Hardware, handle: &Weak<Mutex<Status>>) -> Result<(), Status> {
    let owner = session(hardware.family).map_err(|why| match why {
        StartError::Package => Status::Package,
        StartError::Server => Status::Failed,
    })?;
    let devices = owner.discover().map_err(|_| Status::Failed)?;
    let mut targets = Vec::new();
    for device in devices {
        if device.leds == 0 || !(hardware.matches)(&device) {
            continue;
        }
        let part = (hardware.position)(&device);
        let stream = owner.stream(&device).map_err(|_| Status::Failed)?;
        targets.push((part, stream, None));
    }
    if targets.is_empty() {
        return Err(Status::Missing);
    }
    let mut clock = SyncClock::default();
    while handle.strong_count() > 0 {
        let Some(frame) = clock.frame().filter(|frame| frame.profile.pc) else {
            return Err(Status::Missing);
        };
        for (part, output, previous) in &mut targets {
            let color = frame.color(*part, 0.5);
            if *previous != Some(color) {
                output.set_color(color).map_err(|_| Status::Failed)?;
                *previous = Some(color);
            }
        }
        let Some(status) = handle.upgrade() else {
            break;
        };
        *status.lock().unwrap() = Status::Active;
        drop(status);
        let delay = if frame.profile.mode == SyncMode::Solid {
            500
        } else {
            60
        };
        thread::sleep(Duration::from_millis(delay));
    }
    Ok(())
}
