//! Kontrolery OpenRGB jednej marki. Wątek działa, dopóki marka ma sprzęt, a gdy
//! nikt nie chce świecić, tylko sprawdza zapis.
use super::{
    Order, Status,
    lamp::{IDLE, Lamp, Painter},
};
use crate::{
    hardware::{Hardware, Identified, migration},
    openrgb::{Link, Roster, Sessions},
};
use ngine_core::{
    device::Error,
    lights::{Look, LooksCache, Output, watch},
    live::Frame,
    openrgb::{ColorStream, Family, Session},
    pacing::Alarm,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::ErrorKind,
    rc::Rc,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

/// Jeden wątek obsługuje całą listę SDK. Zmiana indeksów może dotyczyć
/// również następnej lampy w tej samej klatce.
#[derive(Default)]
struct Batch {
    sessions: Sessions,
    order: Weak<Order>,
    job: Cell<u64>,
    failed: Cell<Option<Instant>>,
    withdrawn: RefCell<HashSet<String>>,
}

impl Batch {
    fn current(&self) -> bool {
        self.order
            .upgrade()
            .is_some_and(|order| order.lock().unwrap().revision == self.job.get())
    }

    fn ready(&self, sampled: Instant) -> bool {
        // Także gdy lista jest identyczna i jej rewizja się nie zmieniła,
        // musi pochodzić ze skanu rozpoczętego dopiero po błędzie.
        if self.failed.get().is_some_and(|failed| sampled <= failed) {
            return false;
        }
        self.failed.set(None);
        true
    }

    fn authorized(&self, family: Family, revision: u64, id: Option<&str>) -> bool {
        super::enabled(family)
            && self.sessions.accepts(family, revision, id)
            && id.is_none_or(|key| crate::hardware::sdk_allowed(key, family))
    }
}

struct Controlled {
    session: Arc<Session>,
    batch: Rc<Batch>,
    revision: u64,
    hardware: Hardware,
    target: Identified,
    stream: Option<ColorStream>,
}

impl Controlled {
    fn allowed(&self) -> bool {
        let family = self.hardware.family;
        let id = self.target.instance.as_deref();
        !self.session.attached() && self.batch.authorized(family, self.revision, id)
    }

    /// Nowy właściciel przejął tylko ten kontroler. Nie zatrzymuj pozostałych
    /// i nie próbuj przywracać kolorów po utracie uprawnienia.
    fn withdraw(&mut self) -> Error {
        self.stream = None;
        if self.hardware.family == Family::RgbNgine {
            self.batch.withdrawn.borrow_mut().insert(self.target.key());
            Error::ChangedMeanwhile
        } else {
            Error::Unavailable
        }
    }

    /// Po odłączeniu nie wolno podmienić urządzenia na inną sztukę tego samego
    /// modelu, nawet pod tą samą nazwą SDK.
    fn is_same_device(&self) -> bool {
        (self.hardware.instance)(&self.target.device) == self.target.instance
    }

    fn failed(&mut self) -> Error {
        self.stream = None;
        if !self.allowed() {
            return self.withdraw();
        }
        if self.hardware.family == Family::RgbNgine && self.batch.failed.get().is_none() {
            self.batch.failed.set(Some(Instant::now()));
            self.batch.sessions.survey(self.hardware.family);
        }
        Error::Unavailable
    }

    /// Odczyt drzewa USB i otwarcie SDK mogą potrwać. Sprawdzamy wybór
    /// również po nich, zanim strumień zmieni tryb lub kolor.
    fn connect(&mut self) -> Result<(), Error> {
        if self.stream.is_none() {
            // Dla rgbNgine stream_for sprawdza klucz już przy otwieraniu,
            // a sam strumień ponawia sprawdzenie przed zapisem i zwrotem.
            if !self.allowed() {
                return Err(self.withdraw());
            }
            if self.hardware.family != Family::RgbNgine && !self.is_same_device() {
                return Err(self.failed());
            }
            let Ok(stream) = self
                .session
                .stream_for(&self.target.device, self.target.instance.as_deref())
            else {
                return Err(self.failed());
            };
            self.stream = Some(stream);
        }
        Ok(())
    }
}

impl Output for Controlled {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if self.batch.failed.get().is_some() {
            self.stream = None;
            return Err(Error::Unavailable);
        }
        if !frame.keys.is_empty() || frame.zones.len() != self.target.device.leds {
            return Err(self.failed());
        }
        self.connect()?;
        if !self.allowed() {
            return Err(self.withdraw());
        }
        if !self.batch.current() {
            // W międzyczasie zmienił się wybór w Studio, a nie sprzęt.
            return Err(Error::Unavailable);
        }
        let stream = self.stream.as_mut().unwrap();
        stream
            .set_colors(&frame.zones)
            .map_err(|why| match why.kind() {
                ErrorKind::ResourceBusy => {
                    self.stream = None;
                    Error::ChangedMeanwhile
                }
                _ => self.failed(),
            })
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.batch.failed.get().is_some() {
            // Zachowaj zobowiązanie do zwrotu do czasu ponownego skanu.
            self.stream = None;
            return Err(Error::Unavailable);
        }
        if !self.allowed() || !self.session.holds(&self.target.device) {
            self.stream = None;
            return Ok(());
        }
        self.connect()?;
        let stream = self.stream.take().unwrap();
        if !self.allowed() {
            return Ok(());
        }
        stream.release().map_err(|_| self.failed())
    }

    fn pause(&self) -> Duration {
        Duration::from_millis(16)
    }

    // Każda klatka to dwa zapytania SDK, a część kart i pamięci przyjmuje kolory
    // przez I2C. Serwer trzyma tylko najnowsze kolory każdego kontrolera, więc
    // wolny sprzęt gubi klatki, zamiast ustawiać je w kolejce.
    fn usual_pause(&self) -> Duration {
        Duration::from_millis(33)
    }

    fn settles(&self) -> Duration {
        Duration::from_millis(60)
    }
}

/// Wybory zrobione poza programem, według klucza urządzenia.
type Yielded = HashMap<String, (u64, Look)>;

/// Ten sam trwały klucz nie może prowadzić do dwóch różnych indeksów SDK.
/// Typ kontrolera i używana magistrala nie rozstrzygają o dostępności.
fn unique_controller(target: &Identified, devices: &[Identified]) -> bool {
    let Some(id) = target
        .instance
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    else {
        return false;
    };
    target.device.leds > 0
        && target.shape.spots().len() == target.device.leds
        && devices
            .iter()
            .filter_map(|other| other.instance.as_deref())
            .filter(|other| other.eq_ignore_ascii_case(id))
            .count()
            == 1
}

fn lamps(
    hardware: Hardware,
    roster: &Roster,
    yielded: &mut Yielded,
    batch: &Rc<Batch>,
    routes: &[String],
) -> Vec<Lamp> {
    let mut keys = HashSet::new();
    let paintable = roster.devices.iter().filter(|target| {
        target.paintable
            && (hardware.family != Family::RgbNgine
                || target.instance.as_ref().is_some_and(|id| {
                    !roster.session.attached()
                        && routes.binary_search(id).is_ok()
                        && unique_controller(target, &roster.devices)
                        && batch.authorized(hardware.family, roster.revision, Some(id))
                }))
    });
    paintable
        .map(|target| {
            let key = target.key();
            let first = keys.insert(key.clone());
            let owed = roster.session.holds(&target.device);
            let elsewhere = yielded.remove(&key);
            let output = Controlled {
                session: roster.session.clone(),
                batch: batch.clone(),
                revision: roster.revision,
                hardware,
                target: target.clone(),
                stream: None,
            };
            let mut lamp = Lamp::new(
                key,
                target.part,
                target.instance.clone(),
                target.shape.clone(),
                Box::new(output),
                first,
            )
            .owing(owed)
            .yielding(elsewhere);
            lamp.outputs = target.outputs.clone();
            lamp
        })
        .collect()
}

/// Stan dla strony wspólnego RGB, zanim pojawi się pierwsza klatka.
fn waiting(link: Link) -> Status {
    match link {
        Link::Package => Status::Package,
        Link::Unreachable => super::foreign_session().unwrap_or(Status::Paused),
        Link::Failed | Link::NoMatch | Link::Access => Status::Failed,
        _ => Status::Starting,
    }
}

pub(super) fn run(hardware: Hardware, handle: &Weak<Order>, sessions: &Sessions, alarm: &Alarm) {
    watch::subscribe(alarm);
    if hardware.family != Family::RgbNgine {
        migration::run(
            hardware,
            &LooksCache::default().current().keys().cloned().collect(),
        );
    }
    let batch = Rc::new(Batch {
        sessions: sessions.clone(),
        order: handle.clone(),
        ..Default::default()
    });
    let mut painter = Painter::default();
    let mut painted: Vec<Lamp> = Vec::new();
    let mut yielded = Yielded::new();
    let mut revision = None;
    let mut routes: Arc<[String]> = Arc::default();
    while let Some(state) = handle.upgrade() {
        let job = state.lock().unwrap().clone();
        drop(state);
        batch.job.set(job.revision);
        painter.wake(&job);
        let roster = sessions.roster(hardware.family);
        let current = roster.as_ref().map_or(0, |roster| roster.revision);
        if revision != Some(current) || routes != job.targets.routes {
            revision = Some(current);
            routes = job.targets.routes.clone();
            // Nowa sesja wykryła sprzęt od nowa, więc kolory idą od początku.
            yielded.extend(painted.drain(..).filter_map(Lamp::into_yielded));
            if let Some(roster) = &roster {
                painted = lamps(hardware, roster, &mut yielded, &batch, &routes);
            }
        }
        let (status, until) = if let Some(roster) = roster {
            if !batch.ready(roster.sampled) {
                painter.idle();
                // Identyczny wynik ponownego skanu nie wysyła powiadomienia.
                (Status::Failed, Instant::now() + IDLE)
            } else {
                let result = painter.paint(&mut painted, &job);
                if !batch.withdrawn.borrow().is_empty() {
                    let mut withdrawn = batch.withdrawn.borrow_mut();
                    painted.retain(|lamp| !withdrawn.contains(&lamp.key));
                    withdrawn.clear();
                }
                if result.error.is_some() && batch.failed.get().is_none() {
                    if !batch.current() {
                        // Przerwana wysyłka ze starej mapy nie może opóźniać
                        // nowej o czas ponownej próby po błędzie urządzenia.
                        revision = None;
                        continue;
                    }
                    sessions.survey(hardware.family);
                }
                (result.status(), result.until)
            }
        } else {
            painter.idle();
            (waiting(sessions.link(hardware.family)), painter.rest())
        };
        super::report(handle, &job, status);
        alarm.wait(until);
    }
    if hardware.family == Family::RgbNgine {
        painted.iter_mut().for_each(Lamp::release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RgbSupport,
        devices::tests::USB_RGB,
        sync::{Targets, job, retarget},
    };
    use ngine_core::{
        layout::Element,
        openrgb::{Controller, Found},
    };

    fn mouse(id: &str) -> Identified {
        let Some(RgbSupport::Controller(hardware)) = USB_RGB.rgb else {
            unreachable!()
        };
        hardware
            .identify_for_test(Found {
                device: Controller {
                    name: "Twin".into(),
                    location: id.into(),
                    kind: 6,
                    leds: 3,
                    ..Default::default()
                },
                digital: None,
                zones: vec![],
                positions: vec![],
                paintable: true,
                has_effects: false,
            })
            .unwrap()
    }

    #[test]
    fn sdk_indices_do_not_resolve_ambiguous_instances_or_changed_led_counts() {
        let (a, b) = (mouse("usb-a"), mouse("usb-b"));
        let mut devices = [a.clone(), b.clone()];
        for _ in 0..2 {
            assert!(unique_controller(&a, &devices) && unique_controller(&b, &devices));
            devices.swap(0, 1);
        }
        devices[0].instance = Some("USB-B".into());
        assert!(!unique_controller(&a, &devices) && !unique_controller(&b, &devices));
        devices[0] = a;
        devices[0].device.leds += 1;
        assert!(!unique_controller(&devices[0], &devices));
        for part in Element::ALL {
            devices[1].part = part;
            assert!(unique_controller(&devices[1], &devices));
        }
        devices[1].instance = None;
        assert!(!unique_controller(&devices[1], &devices));
    }

    #[test]
    fn an_sdk_error_waits_for_a_survey_started_after_the_failure() {
        let batch = Batch::default();
        let start = Instant::now();
        let failed = start + Duration::from_secs(1);
        assert!(batch.ready(start));
        batch.failed.set(Some(failed));
        assert!(!batch.ready(start));
        assert!(!batch.ready(failed));
        assert!(batch.ready(failed + Duration::from_millis(1)));
        assert!(batch.failed.get().is_none());
    }

    #[test]
    fn opening_the_sdk_cannot_outlive_a_map_change_or_a_disabled_integration() {
        let order = job(Status::Active, Targets::default());
        let batch = Batch {
            order: Arc::downgrade(&order),
            ..Default::default()
        };
        assert!(batch.current());
        retarget(
            &order,
            Targets {
                instances: vec![(Element::Mouse, "usb-a".into())].into(),
                ..Default::default()
            },
            false,
        );
        assert!(!batch.current());
        batch.job.set(order.lock().unwrap().revision);
        assert!(batch.current());
        drop(order);
        assert!(!batch.current());
    }
}
