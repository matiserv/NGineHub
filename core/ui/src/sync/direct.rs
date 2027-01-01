//! Urządzenia, z którymi program rozmawia sam. Każde ma własny wątek, więc
//! zawieszone nie zatrzymuje pozostałych.
use super::{
    OpenLights, Order, Rival, Status,
    lamp::{Lamp, Painter, Retry},
};
use crate::wear::Memory;
use ngine_core::{
    device::Error,
    hid::lent,
    layout::Element,
    lights::{self, watch},
    pacing::Alarm,
};
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

pub(super) struct Port {
    pub open: OpenLights,
    pub integration: &'static str,
    pub conflicting_session: fn() -> Option<Status>,
    /// Program producenta, który ma pierwszeństwo do tych świateł.
    pub rival: Rival,
    pub part: Element,
    pub instance: String,
    /// Poprzedni wątek tej sztuki musi najpierw oddać światła.
    pub turn: Arc<Mutex<()>>,
    /// Kolory trafiają do trwałej pamięci, na co zgodził się użytkownik.
    pub stored: Option<Memory>,
}

impl Port {
    /// Czy w pamięci urządzenia mogły zostać nasze kolory.
    fn owes(&self) -> bool {
        let is_owed = self.stored.as_ref().map(|memory| memory.is_owed);
        is_owed.is_some_and(|is_owed| is_owed(self.part, &self.instance))
    }

    pub fn key(part: Element, instance: &str) -> String {
        lights::key(part, instance)
    }

    /// Kto inny steruje teraz tymi światłami.
    fn held(&self) -> Option<Status> {
        if let Some(name) = (self.rival)() {
            return Some(Status::Yielding(name));
        }
        if let Some(status) = (self.conflicting_session)() {
            return Some(status);
        }
        let is_ours = crate::hardware::direct_allowed(&self.instance, self.integration);
        (!is_ours).then_some(Status::Paused)
    }

    fn lamp(&self) -> Result<Lamp, Error> {
        if self.held().is_some() {
            return Err(Error::Unavailable);
        }
        let lights = match &self.stored {
            None => (self.open)(&self.instance),
            // Światła oddaje ten sam sposób, który je zabrał.
            Some(memory) if self.owes() => (memory.open)(self.part, &self.instance),
            Some(memory) => (self.open)(&self.instance)
                .map(crate::wear::gentle)
                .or_else(|| (memory.open)(self.part, &self.instance)),
        };
        let lights = lights.ok_or(Error::Unavailable)?;
        // Za jednym odbiornikiem bywa mysz i klawiatura pod tym samym numerem.
        if lights.element != self.part {
            return Err(Error::OtherModel);
        }
        let outputs = crate::rgb_outputs::Map::physical(&self.instance, Some(&lights.shape));
        let mut lamp = Lamp::new(
            Self::key(self.part, &self.instance),
            self.part,
            Some(self.instance.clone()),
            lights.shape,
            lights.output,
            true,
        );
        if let Some(outputs) = outputs {
            lamp.outputs = outputs;
        }
        Ok(lamp)
    }
}

pub(super) fn run(port: &Port, handle: &Weak<Order>, alarm: &Alarm, mut painter: Painter) {
    let _turn = port
        .turn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    watch::subscribe(alarm);
    let key = Port::key(port.part, &port.instance);
    let id = port.instance.to_lowercase();
    let mut geometry = lights::argb::revision(&id);
    let mut retry = Retry::default();
    let mut lamp: Option<Lamp> = None;
    // Poprzednie uruchomienie mogło się skończyć przed oddaniem świateł.
    let mut debt = Debt {
        owed: port.owes(),
        since: None,
    };
    while let Some(state) = handle.upgrade() {
        let job = state.lock().unwrap().clone();
        drop(state);
        let now = painter.wake(&job);
        let on_desk = job.targets.includes(port.part, Some(&port.instance));
        let wanted = on_desk || painter.is_ours(&key) || lights::argb::testing(&key).is_some();
        if (lamp.is_some() || wanted)
            && let Some(status) = port.held()
        {
            // Obcy proces ma już kontrolę. Nie otwieraj urządzenia ponownie
            // ani nie nadpisuj jego efektu przy zamykaniu uchwytu.
            lamp = None;
            debt = Debt::default();
            painter.idle();
            retry = Retry::default();
            super::report(handle, &job, status);
            alarm.wait(now + Duration::from_secs(1));
            continue;
        }
        let latest = lights::argb::revision(&id);
        if latest != geometry {
            if let Some(mut old) = lamp.take() {
                old.release();
                debt.owed = old.is_owed();
            }
            geometry = latest;
            retry = Retry::default();
        }
        if !debt.is_payable(wanted, now) && !wanted {
            lamp = None;
            painter.idle();
            alarm.wait(painter.rest());
            continue;
        }
        if lent::is_leaving(&port.instance) {
            // Zamknięty uchwyt nie przeszkadza programowi producenta.
            if let Some(mut open) = lamp.take() {
                open.stand_by(now);
                debt.owed = open.is_owed();
            }
            painter.idle();
            retry.stand_by(now);
            super::report(handle, &job, Status::Paused);
            alarm.wait(retry.until(painter.rest()));
            continue;
        }
        if lamp.is_none() && retry.due(now) {
            match port.lamp() {
                Ok(opened) => lamp = Some(opened.owing(debt.owed)),
                Err(error) => {
                    painter.fault(&key, port.part, error);
                    retry.failed(now, error);
                }
            }
        }
        let (status, until) = match &mut lamp {
            None => (Status::Failed, retry.until(painter.rest())),
            Some(open) => {
                let result = painter.paint(std::slice::from_mut(open), &job);
                debt.owed = open.is_owed();
                if let Some(error) = result.error {
                    // Po ponownym podłączeniu uchwyt jest nieważny.
                    retry.failed(Instant::now(), error);
                    lamp = None;
                    (result.status(), retry.until(painter.rest()))
                } else {
                    retry = Retry::default();
                    if !wanted && !debt.owed {
                        // Zamknięty uchwyt pozwala działać programowi producenta.
                        lamp = None;
                    }
                    (result.status(), result.until)
                }
            }
        };
        if lamp.is_none() {
            painter.idle();
        }
        super::report(handle, &job, status);
        alarm.wait(until);
    }
    if lamp.is_none() && debt.owed {
        lamp = port.lamp().ok().map(|lamp| lamp.owing(true));
    }
    if let Some(lamp) = &mut lamp {
        lamp.release();
    }
}

/// Po cofnięciu zgody nic już nie rysujemy, tylko przywracamy światła, które
/// urządzenie miało przed pierwszą klatką.
pub(super) fn give_back(port: &Port, handle: &Weak<Order>, alarm: &Alarm) {
    let _turn = port
        .turn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let start = Instant::now();
    let mut retry = Retry::default();
    while handle.strong_count() > 0 && start.elapsed() < Debt::LIMIT && port.owes() {
        let now = Instant::now();
        if retry.due(now) && port.held().is_none() && !lent::is_leaving(&port.instance) {
            match port.lamp() {
                Ok(lamp) => {
                    let mut lamp = lamp.owing(true);
                    lamp.release();
                    if !lamp.is_owed() {
                        return;
                    }
                    retry.failed(now, Error::NotConfirmed);
                }
                Err(error) => retry.failed(now, error),
            }
        }
        alarm.wait(retry.until(now + Duration::from_secs(5)));
    }
}

/// Światła, których nie udało się oddać.
#[derive(Default)]
struct Debt {
    owed: bool,
    /// Od kiedy nikt już nie chce świecić.
    since: Option<Instant>,
}

impl Debt {
    /// Odłączone urządzenie i tak samo wróci do swojego efektu.
    const LIMIT: Duration = Duration::from_secs(600);

    /// Czy jest co oddawać. Po długim czasie odpuszczamy.
    fn is_payable(&mut self, wanted: bool, now: Instant) -> bool {
        if wanted {
            self.since = None;
        } else if now - *self.since.get_or_insert(now) >= Self::LIMIT {
            self.owed = false;
        }
        self.owed
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        DirectLights, State, Targets, job_for,
        lamp::{
            IDLE,
            tests::{Call, Fake, look},
        },
    };
    use super::*;
    use ngine_core::{
        config::{Effect, Rgb},
        lights::{Look, Shape},
    };
    use std::{
        sync::{LazyLock, atomic},
        thread,
    };

    static DEVICE: LazyLock<Fake> = LazyLock::new(Fake::default);

    fn open(instance: &str) -> Option<DirectLights> {
        (instance == "one").then(|| DirectLights {
            element: Element::Mouse,
            shape: Shape::line(Element::Mouse, 1),
            output: Box::new(DEVICE.clone()),
        })
    }

    fn port(part: Element, instance: &str, open: OpenLights) -> Port {
        Port {
            open,
            integration: "fake",
            conflicting_session: || None,
            rival: || None,
            part,
            instance: instance.into(),
            turn: Arc::default(),
            stored: None,
        }
    }

    fn job() -> (Alarm, State) {
        let alarm = Alarm::default();
        let state = job_for(&alarm, Targets::default());
        (alarm, state)
    }

    fn until(done: impl Fn() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("timeout");
    }

    #[test]
    fn a_device_nobody_wants_to_light_is_never_opened() {
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "idle", |_| panic!("opened"));
        let worker = thread::spawn(move || {
            run(&port, &handle, &alarm, Painter::with(|_| Look::default()));
        });
        thread::sleep(Duration::from_millis(40));
        drop(state);
        worker.join().unwrap();
    }

    #[test]
    fn an_unused_light_sleeps_and_still_notices_a_change_at_once() {
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "resting", |_| panic!("opened"));
        let looked = Arc::new(atomic::AtomicUsize::new(0));
        let count = looked.clone();
        let worker = thread::spawn(move || {
            let painter = Painter::with(move |_| {
                count.fetch_add(1, atomic::Ordering::SeqCst);
                Look::default()
            });
            run(&port, &handle, &alarm, painter);
        });
        let looked = || looked.load(atomic::Ordering::SeqCst);
        // Tuż po starcie zapis mógł się jeszcze zmieniać.
        thread::sleep(Duration::from_millis(1700));
        let before = looked();
        assert!(before > 0);
        // Inne testy też zapisują ustawienia, więc spokój sprawdzamy z zapasem.
        watch::changed();
        until(|| looked() > before);
        let start = Instant::now();
        drop(state);
        worker.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_own_look_is_sent_and_quitting_gives_the_lights_back() {
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "one", open);
        let worker = thread::spawn(move || {
            let painter = Painter::with(|_| look(Effect::Solid, Rgb(3, 4, 5)));
            run(&port, &handle, &alarm, painter);
        });
        let calls = || DEVICE.calls.lock().unwrap().clone();
        until(|| !calls().is_empty());
        drop(state);
        worker.join().unwrap();
        let calls = calls();
        let Call::Sent(frame) = &calls[0] else {
            panic!("{calls:?}");
        };
        assert_eq!(frame.zones, [Rgb(3, 4, 5)]);
        assert_eq!(calls[1..], [Call::Released]);
    }

    #[test]
    fn a_failed_release_is_repeated_after_reopening_the_device() {
        static DEVICE: LazyLock<Fake> = LazyLock::new(Fake::default);
        fn open(_: &str) -> Option<DirectLights> {
            Some(DirectLights {
                element: Element::Mouse,
                shape: Shape::line(Element::Mouse, 1),
                output: Box::new(DEVICE.clone()),
            })
        }
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "owed", open);
        let ours = Arc::new(Mutex::new(true));
        let wanted = ours.clone();
        let worker = thread::spawn(move || {
            let painter = Painter::with(move |_| match *wanted.lock().unwrap() {
                true => look(Effect::Solid, Rgb(3, 4, 5)),
                false => Look::default(),
            });
            run(&port, &handle, &alarm, painter);
        });
        let calls = || DEVICE.calls.lock().unwrap().clone();
        until(|| !calls().is_empty());
        *DEVICE.broken.lock().unwrap() = Some(Error::Unavailable);
        *ours.lock().unwrap() = false;
        watch::changed();
        // Dwa obroty pętli: nieudane oddanie i zamknięty uchwyt.
        thread::sleep(IDLE * 3);
        assert_eq!(calls().len(), 1);
        *DEVICE.broken.lock().unwrap() = None;
        drop(state);
        worker.join().unwrap();
        assert_eq!(calls()[1..], [Call::Released]);
    }

    /// Urządzenie, w którym po poprzednim uruchomieniu zostały nasze kolory.
    static LEFT: LazyLock<Fake> = LazyLock::new(Fake::default);

    fn is_released() -> bool {
        LEFT.calls.lock().unwrap().contains(&Call::Released)
    }

    const MEMORY: Memory = Memory {
        open: |element, id| {
            assert_eq!(id, "left");
            Some(DirectLights {
                element,
                shape: Shape::line(element, 1),
                output: Box::new(LEFT.clone()),
            })
        },
        is_owed: |_, id| id == "left" && !is_released(),
    };

    #[test]
    fn refused_consent_returns_the_lights_without_a_single_frame() {
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let port = Port {
            stored: Some(MEMORY),
            // Sterownik marki nie zna świateł sprzed naszych kolorów.
            ..port(Element::Mouse, "left", |_| panic!("opened"))
        };
        *LEFT.broken.lock().unwrap() = Some(Error::Unavailable);
        let worker = thread::spawn(move || give_back(&port, &handle, &alarm));
        thread::sleep(Duration::from_millis(100));
        assert!(!is_released() && !worker.is_finished());
        *LEFT.broken.lock().unwrap() = None;
        // Ponowna próba, mimo że uchwyt wciąż żyje.
        worker.join().unwrap();
        assert_eq!(*LEFT.calls.lock().unwrap(), [Call::Released]);
        drop(state);
    }

    #[test]
    fn a_consented_device_prefers_the_driver_of_its_brand() {
        let port = Port {
            stored: Some(Memory {
                open: |_, _| panic!("memory opened"),
                is_owed: |_, _| false,
            }),
            ..port(Element::Mouse, "one", open)
        };
        assert!(port.lamp().is_ok());
    }

    #[test]
    fn a_debt_waits_for_the_device_but_not_forever() {
        let now = Instant::now();
        let mut debt = Debt {
            owed: true,
            since: None,
        };
        // Dopóki ktoś świeci, czas nie płynie.
        assert!(debt.is_payable(true, now + Debt::LIMIT));
        assert!(debt.is_payable(false, now + Debt::LIMIT));
        assert!(debt.is_payable(false, now + Debt::LIMIT + IDLE));
        assert!(!debt.is_payable(false, now + Debt::LIMIT * 2));
        assert!(!debt.is_payable(true, now + Debt::LIMIT * 3));
    }

    #[test]
    fn foreign_session_blocks_opening_and_the_next_attempt_can_resume() {
        let mut port = port(Element::Mouse, "one", |_| {
            panic!("device opened while busy")
        });
        port.conflicting_session = || Some(Status::Paused);
        assert_eq!(port.lamp().err(), Some(Error::Unavailable));
        port.conflicting_session = || None;
        port.open = open;
        assert!(port.lamp().is_ok());
    }

    #[test]
    fn a_foreign_openrgb_is_named_before_retrying() {
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let mut output = port(Element::Mouse, "paused", |_| {
            panic!("opening a paused device")
        });
        output.conflicting_session = || Some(Status::Yielding("OpenRGB"));
        let worker = thread::spawn(move || {
            run(
                &output,
                &handle,
                &alarm,
                Painter::with(|_| look(Effect::Solid, Rgb(2, 3, 4))),
            );
        });
        until(|| state.lock().unwrap().status == Status::Yielding("OpenRGB"));
        drop(state);
        worker.join().unwrap();
    }

    #[test]
    fn lights_wait_for_the_vendor_app_and_return_when_it_quits() {
        static RUNNING: atomic::AtomicBool = atomic::AtomicBool::new(true);
        static LIT: LazyLock<Fake> = LazyLock::new(Fake::default);
        let (alarm, state) = job();
        let handle = Arc::downgrade(&state);
        let mut output = port(Element::Mouse, "vendor", |_| {
            assert!(!RUNNING.load(atomic::Ordering::SeqCst));
            Some(DirectLights {
                element: Element::Mouse,
                shape: Shape::line(Element::Mouse, 1),
                output: Box::new(LIT.clone()),
            })
        });
        output.rival = || RUNNING.load(atomic::Ordering::SeqCst).then_some("Vendor");
        let worker = thread::spawn(move || {
            run(
                &output,
                &handle,
                &alarm,
                Painter::with(|_| look(Effect::Solid, Rgb(2, 3, 4))),
            );
        });
        until(|| state.lock().unwrap().status == Status::Yielding("Vendor"));
        assert!(LIT.calls.lock().unwrap().is_empty());
        RUNNING.store(false, atomic::Ordering::SeqCst);
        until(|| !LIT.calls.lock().unwrap().is_empty());
        drop(state);
        worker.join().unwrap();
    }

    #[test]
    fn a_shared_receiver_does_not_light_the_wrong_device() {
        assert!(port(Element::Mouse, "one", open).lamp().is_ok());
        let wrong = port(Element::Keyboard, "one", open).lamp();
        assert_eq!(wrong.err(), Some(Error::OtherModel));
        let missing = port(Element::Mouse, "two", open).lamp();
        assert_eq!(missing.err(), Some(Error::Unavailable));
    }
}
