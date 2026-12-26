//! Urządzenia, z którymi program rozmawia sam. Każde ma własny wątek, więc
//! zawieszone nie zatrzymuje pozostałych.
use super::{
    Job, OpenLights, Status,
    lamp::{IDLE, Lamp, Painter, Retry},
};
use ngine_core::{device::Error, layout::Element, lights};
use std::{
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Port {
    pub open: OpenLights,
    pub part: Element,
    pub instance: String,
    /// Poprzedni wątek tej sztuki musi najpierw oddać światła.
    pub turn: Arc<Mutex<()>>,
}

impl Port {
    pub fn key(part: Element, instance: &str) -> String {
        lights::key(part, instance)
    }

    fn lamp(&self) -> Result<Lamp, Error> {
        let lights = (self.open)(&self.instance).ok_or(Error::Unavailable)?;
        // Za jednym odbiornikiem bywa mysz i klawiatura pod tym samym numerem.
        if lights.element != self.part {
            return Err(Error::OtherModel);
        }
        Ok(Lamp::new(
            Self::key(self.part, &self.instance),
            self.part,
            Some(self.instance.clone()),
            lights.shape,
            lights.output,
            true,
        ))
    }
}

pub(super) fn run(port: &Port, handle: &Weak<Mutex<Job>>, mut painter: Painter) {
    let _turn = port
        .turn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let key = Port::key(port.part, &port.instance);
    let mut retry = Retry::default();
    let mut lamp: Option<Lamp> = None;
    let mut debt = Debt::default();
    while let Some(state) = handle.upgrade() {
        let job = state.lock().unwrap().clone();
        drop(state);
        let on_desk = job.targets.includes(port.part, Some(&port.instance));
        let wanted = on_desk || painter.look(&key).is_ours();
        let now = Instant::now();
        if !debt.is_payable(wanted, now) && !wanted {
            lamp = None;
            thread::sleep(IDLE);
            continue;
        }
        if lamp.is_none() && retry.due(now) {
            match port.lamp() {
                Ok(opened) => lamp = Some(opened.owing(debt.owed)),
                Err(error) => retry.failed(now, error),
            }
        }
        let (status, pause) = match &mut lamp {
            None => (Status::Failed, IDLE),
            Some(open) => {
                let result = painter.paint(std::slice::from_mut(open), &job);
                debt.owed = open.is_owed();
                if let Some(error) = result.error {
                    // Po ponownym podłączeniu uchwyt jest nieważny.
                    retry.failed(Instant::now(), error);
                    lamp = None;
                } else {
                    retry = Retry::default();
                    if !wanted {
                        // Zamknięty uchwyt pozwala działać programowi producenta.
                        lamp = None;
                    }
                }
                (result.status(), result.pause)
            }
        };
        super::report(handle, &job, status);
        thread::sleep(pause);
    }
    if lamp.is_none() && debt.owed {
        lamp = port.lamp().ok().map(|lamp| lamp.owing(true));
    }
    if let Some(lamp) = &mut lamp {
        lamp.release();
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
        DirectLights, Targets,
        lamp::tests::{Call, Fake, look},
    };
    use super::*;
    use ngine_core::{
        config::{Effect, Rgb},
        lights::{Look, Shape},
    };
    use std::sync::LazyLock;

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
            part,
            instance: instance.into(),
            turn: Arc::default(),
        }
    }

    fn job() -> Arc<Mutex<Job>> {
        Arc::new(Mutex::new(Job {
            status: Status::Starting,
            targets: Targets::default(),
            revision: 0,
        }))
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
        let state = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "idle", |_| panic!("opened"));
        let worker = thread::spawn(move || {
            run(&port, &handle, Painter::with(|_| Look::default()));
        });
        thread::sleep(Duration::from_millis(40));
        drop(state);
        worker.join().unwrap();
    }

    #[test]
    fn the_own_look_is_sent_and_quitting_gives_the_lights_back() {
        let state = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "one", open);
        let worker = thread::spawn(move || {
            let painter = Painter::with(|_| look(Effect::Solid, Rgb(3, 4, 5)));
            run(&port, &handle, painter);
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
        let state = job();
        let handle = Arc::downgrade(&state);
        let port = port(Element::Mouse, "owed", open);
        let ours = Arc::new(Mutex::new(true));
        let wanted = ours.clone();
        let worker = thread::spawn(move || {
            let painter = Painter::with(move |_| match *wanted.lock().unwrap() {
                true => look(Effect::Solid, Rgb(3, 4, 5)),
                false => Look::default(),
            });
            run(&port, &handle, painter);
        });
        let calls = || DEVICE.calls.lock().unwrap().clone();
        until(|| !calls().is_empty());
        *DEVICE.broken.lock().unwrap() = Some(Error::Unavailable);
        *ours.lock().unwrap() = false;
        // Dwa obroty pętli: nieudane oddanie i zamknięty uchwyt.
        thread::sleep(IDLE * 3);
        assert_eq!(calls().len(), 1);
        *DEVICE.broken.lock().unwrap() = None;
        drop(state);
        worker.join().unwrap();
        assert_eq!(calls()[1..], [Call::Released]);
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
    fn a_shared_receiver_does_not_light_the_wrong_device() {
        assert!(port(Element::Mouse, "one", open).lamp().is_ok());
        let wrong = port(Element::Keyboard, "one", open).lamp();
        assert_eq!(wrong.err(), Some(Error::OtherModel));
        let missing = port(Element::Mouse, "two", open).lamp();
        assert_eq!(missing.err(), Some(Error::Unavailable));
    }
}
