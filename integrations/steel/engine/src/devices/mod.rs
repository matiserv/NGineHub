//! Urządzenia SteelSeries po USB.

mod extra_oled;
mod handover;
pub mod headset;
pub mod headset_lamp;
pub mod keyboard;
pub mod lamp;
pub mod mouse;
pub mod queue;
pub mod station;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use ngine_core::adapters::usb_instance_for_hid;
use ngine_core::device::Error;
use ngine_core::hid;
use ngine_core::hid::{HidDevice, HidResult};
use ngine_core::layout::Element;
use ngine_core::lights;
use ngine_core::live::{Frame, Publisher};
use ngine_core::pacing::Pace;
use ngine_core::trace;
use steelngine_core::catalog;
use steelngine_core::config::Rgb;
use steelngine_core::packet::Packet;
use steelngine_core::settings::{self, Action, Port, Reading, Request, Wire};

const VENDOR: u16 = 0x1038;
const RETRY: Duration = Duration::from_secs(2);
/// Świeżo podłączone urządzenie nie od razu mówi o sobie wszystko.
const SETTLE: Duration = Duration::from_secs(8);
/// Nie pozwalamy, aby stały strumień raportów zagłodził kolejkę poleceń.
const MAX_DRAIN: usize = 32;
/// Tyle odstępu między poleceniami znoszą także najstarsze urządzenia.
const GAP: Duration = Duration::from_millis(50);

/// Jedna kolekcja HID urządzenia.
#[derive(Clone, Debug)]
pub struct Found {
    pub pid: u16,
    pub interface: i32,
    pub page: u16,
    usage: u16,
    path: CString,
    pub name: String,
}

/// Podłączony model i identyfikator USB egzemplarza, jeśli Windows go podał.
pub type Present = Option<(u16, Option<String>)>;

struct Seen {
    names: Vec<String>,
    /// Od kiedy każdy egzemplarz jest podłączony bez przerwy.
    since: BTreeMap<String, Instant>,
    changed: Instant,
    read: Instant,
    found: Vec<Found>,
    /// Modele bez potrzebnej kolekcji, które są już w dzienniku.
    missing: BTreeSet<u16>,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// Podłączone kolekcje HID firmy SteelSeries, same nazwy. Tanie, więc służy
/// do wykrywania zmian.
fn names() -> Vec<String> {
    let vendor = format!("vid_{VENDOR:04x}");
    hid::paths()
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.to_ascii_lowercase().contains(&vendor))
        .collect()
}

/// Czyta opisy kolekcji. Trwa długo, bo Windows otwiera przy tym wszystkie.
fn enumerate() -> Option<Vec<Found>> {
    Some(
        hid::surveyed_collections(VENDOR)
            .ok()??
            .into_iter()
            .map(|d| Found {
                pid: d.product_id(),
                interface: d.interface_number(),
                page: d.usage_page(),
                usage: d.usage(),
                path: d.path().to_owned(),
                name: d.product_string().unwrap_or_default().trim().to_owned(),
            })
            .collect(),
    )
}

/// Kolekcje podłączonych urządzeń. Szuka ich od nowa tylko po zmianie.
pub fn found() -> Vec<Found> {
    survey(
        &mut SEEN.lock().unwrap(),
        names(),
        Instant::now(),
        enumerate,
    )
}

fn survey(
    seen: &mut Option<Seen>,
    names: Vec<String>,
    now: Instant,
    read_now: impl FnOnce() -> Option<Vec<Found>>,
) -> Vec<Found> {
    let read = match &*seen {
        Some(last) if last.names == names && (!names.is_empty() || last.found.is_empty()) => {
            (last.read - last.changed < SETTLE && now - last.read > RETRY).then_some(last.changed)
        }
        _ => Some(now),
    };
    if let Some(changed) = read {
        let found = if names.is_empty() {
            Vec::new()
        } else if let Some(fresh) = read_now() {
            fresh
        } else {
            // Nie podpisuj starego spisu nowymi ścieżkami. Po odblokowaniu
            // urządzeń następny obieg musi móc ponowić odczyt.
            *seen = None;
            return Vec::new();
        };
        let before = seen.take().map(|last| last.since).unwrap_or_default();
        let since = connected(&before, found.iter().filter_map(Found::instance), now);
        *seen = Some(Seen {
            names,
            since,
            changed,
            read: now,
            found,
            missing: BTreeSet::new(),
        });
    }
    seen.as_ref().map(|s| s.found.clone()).unwrap_or_default()
}

/// Następne pytanie przeczyta kolekcje od nowa, nawet jeśli nazwy są te same.
pub fn look_again() {
    if let Some(seen) = &mut *SEEN.lock().unwrap() {
        seen.names.clear();
    }
}

/// Jeden egzemplarz ma kilka kolekcji, więc powtarza się na liście.
fn connected(
    before: &BTreeMap<String, Instant>,
    now_present: impl Iterator<Item = String>,
    now: Instant,
) -> BTreeMap<String, Instant> {
    let start = |id: String| {
        let since = before.get(&id).copied().unwrap_or(now);
        (id, since)
    };
    now_present.map(start).collect()
}

/// Od kiedy egzemplarz jest podłączony bez przerwy.
pub fn connected_since(instance: &str) -> Option<Instant> {
    found();
    let seen = SEEN.lock().unwrap();
    seen.as_ref()?.since.get(instance).copied()
}

/// Która kolekcja najlepiej pasuje do opisu. Mniej znaczy lepiej.
fn fit(found: &Found, interface: i32, page: u16) -> Option<u8> {
    // Myszy i klawiatury systemowej Windows nie pozwala otworzyć.
    if found.page == 1 && matches!(found.usage, 2 | 6) {
        return None;
    }
    let here = found.interface == interface || (interface == 0 && found.interface < 0);
    let vendor = found.page >= 0xff00;
    match (here, found.page == page) {
        (true, true) => Some(0),
        (false, true) if page != 0 => Some(1),
        (true, _) if vendor => Some(2),
        // Ten sam numer interfejsu nie wystarcza do wysłania komendy
        // producenta na standardową kolekcję (np. klawisze multimedialne).
        _ => None,
    }
}

impl Found {
    /// Identyfikator USB egzemplarza, do którego należy kolekcja.
    fn instance(&self) -> Option<String> {
        usb_instance_for_hid(self.path.to_str().ok()?)
    }
}

/// Otwarta kolekcja i egzemplarz, do którego należy.
struct Opened {
    device: HidDevice,
    instance: Option<String>,
    path: CString,
}

impl Opened {
    fn check(&self, pid: u16) -> HidResult<()> {
        present(&found(), pid, &self.path)
    }
}

/// Windows zwraca opis z chwili otwarcia również po wyjęciu wtyczki.
/// Przy bezczynności sprawdzamy ścieżkę otwartej kolekcji na bieżącej liście.
fn present(entries: &[Found], pid: u16, path: &CStr) -> HidResult<()> {
    if entries
        .iter()
        .any(|entry| entry.pid == pid && entry.path.as_c_str() == path)
    {
        Ok(())
    } else {
        Err(hid::HidError::HidApiErrorEmpty)
    }
}

fn open_one(found: &Found, instance: &str) -> Option<HidDevice> {
    hid::open_instance_path(found.path.to_str().ok()?, instance).ok()
}

fn open_with_instance(found: &Found) -> Option<Opened> {
    let instance = found.instance();
    let device = match &instance {
        Some(id) => open_one(found, id)?,
        None => hid::open_path(found.path.to_str().ok()?).ok()?,
    };
    Some(Opened {
        device,
        instance,
        path: found.path.clone(),
    })
}

/// Klatka, którą urządzenie przyjęło jako ostatnią, i jej podgląd w oknie.
struct Shown {
    key: String,
    element: Element,
    frame: Option<Frame>,
    preview: Publisher,
    ready: Instant,
    minimum: Duration,
    pace: Pace,
    resume: u64,
    dropped: u64,
}

impl Shown {
    fn new(element: Element, instance: Option<&str>) -> Self {
        let key = lights::key(element, instance.unwrap_or_default());
        Self {
            element,
            frame: None,
            preview: Publisher::new(&key),
            ready: Instant::now(),
            minimum: match element {
                Element::Keyboard | Element::Mousepad => crate::lights::WIRED_FRAME,
                _ => crate::lights::FRAME,
            },
            pace: Pace::new(&key),
            resume: lights::watch::resume_revision(),
            dropped: 0,
            key,
        }
    }

    fn order(&self) -> lights::channels::Mapping {
        lights::channels::current().mapping(self.element, &self.key)
    }

    /// Po wybudzeniu ten sam uchwyt nie gwarantuje zachowania kolorów.
    fn resumed(&mut self, revision: u64) {
        if self.resume != revision {
            self.resume = revision;
            self.pace.restart();
            self.frame = None;
        }
    }

    // Kolejka może dostarczyć dwa zlecenia prawie naraz. Liczy się czas
    // rozpoczęcia rzeczywistej transmisji, także przy powtórzeniu po zapisie.
    fn start(&self) -> Instant {
        if let Some(wait) = self.ready.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        Instant::now()
    }

    fn skipped(&mut self) {
        self.dropped += 1;
        self.pace.dropped(self.dropped);
    }

    /// Do porównania raportów i ponownego wysłania po pytaniu sprzętowym
    /// zachowujemy faktyczne bajty. Podgląd dostaje kolory sprzed korekcji.
    fn send(
        &mut self,
        frame: Frame,
        send: impl FnOnce(&Frame, Option<&Frame>) -> HidResult<bool>,
    ) -> HidResult<()> {
        self.resumed(lights::watch::resume_revision());
        let physical = self.order().frame(&frame);
        let _frame = trace::streaming();
        let start = self.start();
        if send(&physical, self.frame.as_ref())? {
            self.ready = start + self.minimum;
            self.pace.sent(start, Instant::now());
        } else {
            return Ok(());
        }
        self.preview.publish(&frame);
        self.frame = Some(match physical {
            std::borrow::Cow::Owned(wire) => wire,
            std::borrow::Cow::Borrowed(_) => frame,
        });
        Ok(())
    }

    fn replay(&mut self, send: impl FnOnce(&Frame) -> HidResult<bool>) -> HidResult<()> {
        if let Some(frame) = &self.frame {
            let _frame = trace::streaming();
            let start = self.start();
            if send(frame)? {
                self.ready = start + self.minimum;
                self.pace.repeated(start, Instant::now());
            }
        }
        Ok(())
    }

    fn set(&mut self, frame: Frame) {
        self.preview.publish(&frame);
        self.frame = Some(frame);
    }

    /// Urządzenie świeci samo. `true`, jeśli dotąd świeciło naszymi kolorami.
    fn clear(&mut self) -> bool {
        self.preview.publish(&Frame::default());
        self.frame.take().is_some()
    }
}

/// Kolekcja, przez którą urządzenie przyjmuje polecenia.
fn open(pid: u16, interface: i32, page: u16) -> Option<Opened> {
    let found = found();
    let best = best(&found, pid, interface, page);
    if best.is_none() {
        note_missing(pid, page);
    }
    open_with_instance(best?)
}

/// Urządzenie jest podłączone, a nie ma kolekcji na polecenia. Wątki próbują co
/// dwie sekundy, więc wpis powstaje raz na podłączenie.
fn note_missing(pid: u16, page: u16) {
    let mut seen = SEEN.lock().unwrap();
    if let Some(seen) = &mut *seen
        && seen.changed.elapsed() > SETTLE
        && seen.missing.insert(pid)
    {
        let text = format_args!("{VENDOR:04X}:{pid:04X} has no usable collection {page:04X}");
        trace::error("steel devices", text);
    }
}

fn best(found: &[Found], pid: u16, interface: i32, page: u16) -> Option<&Found> {
    let ranked = found.iter().filter(|f| f.pid == pid);
    let ranked = ranked.filter_map(|f| Some((fit(f, interface, page)?, f)));
    ranked.min_by_key(|(fit, _)| *fit).map(|(_, found)| found)
}

/// Dokładnie ta kolekcja albo żadna.
fn open_exact(pid: u16, interface: Option<i32>, page: u16) -> Option<Opened> {
    let same =
        |f: &&Found| f.pid == pid && f.page == page && interface.is_none_or(|n| n == f.interface);
    let found = found();
    let exact = found.iter().find(same);
    if exact.is_none() {
        note_missing(pid, page);
    }
    open_with_instance(exact?)
}

/// Druga kolekcja tego samego egzemplarza.
fn open_sibling(of: &Opened, pid: u16, page: u16) -> Option<HidDevice> {
    let same = |f: &&Found| f.pid == pid && f.page == page && f.instance() == of.instance;
    open_one(found().iter().find(same)?, of.instance.as_deref()?)
}

/// Pierwszy podłączony model z listy.
fn plugged(models: impl IntoIterator<Item = u16>) -> Option<u16> {
    let found = found();
    models
        .into_iter()
        .find(|pid| found.iter().any(|f| f.pid == *pid))
}

/// Podłączone urządzenia, których nie ma w żadnej z naszych tabel.
pub fn unknown() -> Vec<(u16, String)> {
    let known = |pid: u16| catalog::name(pid).is_some();
    let mut list: Vec<(u16, String)> = Vec::new();
    for found in found() {
        if !known(found.pid) && list.iter().all(|(pid, _)| *pid != found.pid) {
            list.push((found.pid, found.name));
        }
    }
    list
}

/// Wysyła pakiety z odstępem, żeby starsze urządzenia nadążały.
struct Line<'a> {
    device: &'a HidDevice,
    gap: Duration,
    ready: Instant,
}

impl<'a> Line<'a> {
    fn new(device: &'a HidDevice, gap: Duration) -> Self {
        Self {
            device,
            gap,
            ready: Instant::now(),
        }
    }

    fn send(&mut self, packet: &Packet) -> HidResult<()> {
        let wait = self.ready.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            thread::sleep(wait);
        }
        hid::send(self.device, &packet.raw(), packet.feature)?;
        if packet.reply {
            self.device.read_timeout(&mut [0; 64], 200)?;
        }
        self.ready = Instant::now() + self.gap;
        Ok(())
    }

    fn send_colors(&mut self, packets: &[Packet]) -> HidResult<bool> {
        self.send_all(packets)?;
        Ok(!packets.is_empty())
    }

    fn send_all(&mut self, packets: &[Packet]) -> HidResult<()> {
        packets.iter().try_for_each(|packet| self.send(packet))
    }
}

impl Wire for Line<'_> {
    fn send(&mut self, packet: &Packet) -> Result<(), Error> {
        Line::send(self, packet).map_err(|_| Error::Unavailable)
    }

    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut buffer = [0; 64];
        let read = self
            .device
            .read_timeout(&mut buffer, timeout.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        Ok((read > 0).then(|| buffer[..read].to_vec()))
    }

    fn apex_channel(&self, pid: u16) -> bool {
        let Ok(info) = self.device.get_device_info() else {
            return false;
        };
        let Ok(path) = info.path().to_str() else {
            return false;
        };
        matches!(pid, 0x1628 | 0x1642)
            && info.vendor_id() == VENDOR
            && info.product_id() == pid
            && info.usage_page() == 0xffc0
            && info.usage() == 1
            && hid::feature_length(path) == Some(645)
            && hid::output_length(path) == Some(65)
    }
    fn apex_reply(&mut self) -> Result<Vec<u8>, Error> {
        let mut bytes = vec![0; 645];
        let n = self
            .device
            .get_feature_report(&mut bytes)
            .map_err(|_| Error::UnexpectedReply)?;
        bytes.truncate(n);
        Ok(bytes)
    }
    fn release(&self) -> u16 {
        let info = self.device.get_device_info();
        info.map_or(0, |info| info.release_number())
    }

    fn pause(&mut self, time: Duration) {
        thread::sleep(time);
    }
}

/// Pytanie panelu o ustawienia jednego egzemplarza. Trafia do wątku, który
/// trzyma jego uchwyt, żeby odpowiedzi nie mieszały się ze światłami i ekranem.
pub struct Question {
    pub pid: u16,
    pub request: Request,
    /// Stały kolor, który może trafić do pamięci razem z ustawieniami, zamiast
    /// przypadkowej klatki animacji. Bez koloru ani komendy oddania
    /// urządzeniu trzeba wstrzymać zapis podczas animacji.
    pub still: Option<Rgb>,
    pub reply: Box<dyn FnOnce(Request, Result<Reading, Error>) + Send>,
}

impl Question {
    fn is_for(&self, instance: Option<&str>) -> bool {
        instance == Some(&self.request.instance)
    }

    /// Czy odpowiedź może zmienić pamięć urządzenia.
    fn writes(&self) -> bool {
        matches!(
            self.request.action,
            Action::Write { .. } | Action::ApexLive { .. }
        )
    }

    fn answer(self, line: &mut Line) {
        self.answer_resting(line, None);
    }

    fn answer_resting(self, line: &mut dyn Wire, resting: Option<Vec<Packet>>) -> bool {
        let mut perform = || {
            let (_, model) = settings::find(self.pid).ok_or(Error::Unavailable)?;
            // Zapisu nie wolno przerwać w połowie, więc nagrywanie na niego czeka.
            let _saving = self
                .writes()
                .then(|| hid::lent::saving(&self.request.instance))
                .transpose()
                .map_err(|_| Error::Recorded)?;
            if let Some(packets) = &resting {
                if packets.is_empty() {
                    return Err(Error::LightingUnavailable);
                }
                for packet in packets {
                    line.send(packet).map_err(|_| Error::LightingUnavailable)?;
                }
            }
            settings::perform(model, line, &self.request.action)
        };
        let result = perform();
        let succeeded = result.is_ok();
        (self.reply)(self.request, result);
        succeeded
    }

    /// Otwiera wskazany egzemplarz tylko na czas rozmowy. Dotyczy urządzeń
    /// bez własnego wątku i drugiego z dwóch takich samych.
    pub fn answer_alone(self) {
        thread::spawn(move || {
            let port = settings::find(self.pid).map(|(port, _)| port);
            match port.and_then(|port| open_instance(self.pid, &self.request.instance, port)) {
                Some(device) => self.answer(&mut Line::new(&device, GAP)),
                None => (self.reply)(self.request, Err(Error::Unavailable)),
            }
        });
    }
}

fn open_instance(pid: u16, instance: &str, port: Port) -> Option<HidDevice> {
    let mut found = found();
    found.retain(|f| f.pid == pid && f.instance().as_deref() == Some(instance));
    open_one(best(&found, pid, port.interface, port.page)?, instance)
}

/// Model podłączony pod tym identyfikatorem USB.
pub fn model_of(instance: &str) -> Option<u16> {
    let same = |f: &Found| f.instance().as_deref() == Some(instance);
    found().into_iter().find(same).map(|f| f.pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{gadgets, headsets, keyboards, lamps, mice, nova};

    fn at(interface: i32, page: u16, usage: u16) -> Found {
        Found {
            pid: 1,
            interface,
            page,
            usage,
            path: CString::default(),
            name: String::new(),
        }
    }

    fn mock_question(
        pid: u16,
        reply: impl FnOnce(Result<Reading, Error>) + Send + 'static,
    ) -> Question {
        use ngine_core::device::{Setting, Value};
        let key = Setting::ActuationPoint;
        let action = Action::Write {
            wanted: vec![(key, Value::Number(12))].into(),
            changed: vec![key],
            shown_profile: Some(1),
        };
        Question {
            pid,
            request: Request {
                instance: "mock-light".into(),
                action,
            },
            still: None,
            reply: Box::new(move |_, result| reply(result)),
        }
    }

    #[test]
    fn failed_or_missing_resting_colour_aborts_before_any_settings_io() {
        struct FailOnce(Vec<Packet>);

        impl Wire for FailOnce {
            fn send(&mut self, packet: &Packet) -> Result<(), Error> {
                self.0.push(packet.clone());
                if self.0.len() == 1 {
                    Err(Error::Unavailable)
                } else {
                    Ok(())
                }
            }
            fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
                panic!("unexpected settings read")
            }
            fn pause(&mut self, _: Duration) {}
            fn release(&self) -> u16 {
                0
            }
        }

        for pid in [keyboards::APEX_7_TKL, 0x161a] {
            let model = keyboards::find(pid).unwrap();
            let packets: Vec<_> = model.release(keyboards::Codes::First).into_iter().collect();
            assert_eq!(packets.is_empty(), pid == 0x161a);
            let mut line = FailOnce(Vec::new());
            let (tx, rx) = std::sync::mpsc::channel();
            let question = mock_question(pid, move |result| tx.send(result.err()).unwrap());
            question.answer_resting(&mut line, Some(packets.clone()));
            assert_eq!(rx.recv().unwrap(), Some(Error::LightingUnavailable));
            assert_eq!(line.0, packets);
        }
    }

    #[test]
    fn only_a_successful_nonempty_transmission_counts_and_resume_requires_a_full_frame() {
        let mut shown = Shown::new(Element::Mouse, Some("sent-test"));
        let frame = Frame {
            zones: vec![Rgb(1, 2, 3)],
            ..Default::default()
        };
        let stats = || {
            let all = ngine_core::pacing::stats();
            let item = all
                .iter()
                .find(|stat| stat.device == "mouse/sent-test")
                .unwrap();
            (item.posted, item.frames, item.repeated)
        };
        assert!(
            shown
                .send(frame.clone(), |_, _| Err(hid::HidError::HidApiErrorEmpty))
                .is_err()
        );
        shown.send(frame.clone(), |_, _| Ok(false)).unwrap();
        assert_eq!(stats(), (0, 0, 0));
        assert!(shown.frame.is_none());
        shown
            .send(frame.clone(), |_, before| {
                assert!(before.is_none());
                Ok(true)
            })
            .unwrap();
        shown
            .send(frame.clone(), |_, before| {
                assert!(before.is_some());
                Ok(false)
            })
            .unwrap();
        assert_eq!(stats(), (0, 1, 0));
        shown.replay(|_| Ok(true)).unwrap();
        assert_eq!(stats(), (0, 2, 1));
        shown.resumed(shown.resume + 1);
        assert!(shown.frame.is_none());
        shown
            .send(frame, |_, before| {
                assert!(before.is_none());
                Ok(true)
            })
            .unwrap();
        assert_eq!(stats(), (0, 3, 1));
    }

    #[test]
    fn a_stalled_pad_never_replays_old_colours_after_ask_and_release() {
        use lamp::Command::*;
        let (tx, rx) = queue::channel();
        let (ready, wait) = std::sync::mpsc::channel();
        let (resume, wake) = std::sync::mpsc::channel();
        tx.send(Colors(1, vec![Rgb::default()])).unwrap();
        let worker = thread::spawn(move || {
            let first = rx.recv_timeout(Duration::ZERO).unwrap();
            assert!(matches!(first, Colors(1, _)));
            // Udawany sterownik czeka w trakcie transmisji.
            ready.send(()).unwrap();
            wake.recv().unwrap();
            let mut rest = rx.try_iter();
            assert!(matches!(rest.next(), Some(Ask(_))));
            assert!(matches!(rest.next(), Some(Release)));
            assert!(matches!(rest.next(), Some(Quit)));
            assert!(rest.next().is_none());
        });
        wait.recv().unwrap();
        for n in 0..1000 {
            let replaced = tx.send(Colors(1, vec![Rgb(n as u8, 2, 3)])).unwrap();
            assert_eq!(replaced, n != 0);
        }
        tx.send(Ask(mock_question(1, |_| {}))).unwrap();
        assert!(tx.send(Release).unwrap());
        tx.send(Quit).unwrap();
        resume.send(()).unwrap();
        worker.join().unwrap();
        assert!(tx.send(Release).is_err());
    }

    #[test]
    fn pending_colours_are_independent_for_each_mouse_and_the_oled() {
        let (tx, rx) = queue::channel();
        for n in 0..1000 {
            for id in [1, 2] {
                tx.send(mouse::Command::Colors(id, vec![Rgb(n as u8, id as u8, 3)]))
                    .unwrap();
            }
        }
        tx.send(mouse::Command::Release(2)).unwrap();
        let mut rest = rx.try_iter();
        assert!(
            matches!(rest.next(), Some(mouse::Command::Colors(1, zones)) if zones == [Rgb(231, 1, 3)])
        );
        assert!(matches!(rest.next(), Some(mouse::Command::Release(2))));
        assert!(rest.next().is_none());

        let (tx, rx) = queue::channel();
        for _ in 0..1000 {
            tx.send(keyboard::Command::Screen(None)).unwrap();
            tx.send(keyboard::Command::Colors(1, Frame::default()))
                .unwrap();
        }
        let mut rest = rx.try_iter();
        assert!(matches!(rest.next(), Some(keyboard::Command::Screen(None))));
        assert!(matches!(rest.next(), Some(keyboard::Command::Colors(1, _))));
        assert!(rest.next().is_none());
    }

    #[test]
    fn queued_frames_and_replays_respect_the_transport_interval() {
        let mut shown = Shown::new(Element::Mousepad, Some("slow-consumer"));
        let mut times = Vec::new();
        for _ in 0..2 {
            shown
                .send(Frame::default(), |_, _| {
                    times.push(Instant::now());
                    Ok(true)
                })
                .unwrap();
        }
        shown
            .replay(|_| {
                times.push(Instant::now());
                Ok(true)
            })
            .unwrap();
        for pair in times.windows(2) {
            assert!(pair[1] - pair[0] + Duration::from_millis(1) >= crate::lights::WIRED_FRAME);
        }
    }

    #[test]
    fn a_deferred_survey_retries_even_after_the_settling_period() {
        let start = Instant::now();
        let mut seen = None;
        let old = survey(&mut seen, vec!["a".into()], start, || {
            Some(vec![at(1, 0xffc0, 1)])
        });
        assert_eq!(old[0].interface, 1);
        for at in [start + SETTLE, start + SETTLE * 3] {
            assert!(survey(&mut seen, vec!["b".into()], at, || None).is_empty());
        }
        let current = survey(&mut seen, vec!["b".into()], start + SETTLE * 4, || {
            Some(vec![at(2, 0xffc0, 1)])
        });
        assert_eq!(current[0].interface, 2);
    }

    #[test]
    fn cached_metadata_never_keeps_an_unplugged_collection_present() {
        let mut entry = at(1, 0xffc0, 1);
        entry.path = CString::new("first").unwrap();
        let cached = entry.clone();
        let path = &cached.path;
        assert!(present(&[entry.clone()], 1, path).is_ok());
        assert!(present(&[], 1, path).is_err());
        assert!(present(&[entry.clone()], 2, path).is_err());
        entry.path = CString::new("other").unwrap();
        assert!(present(&[entry], 1, path).is_err());
        assert!(present(std::slice::from_ref(&cached), 1, path).is_ok());
    }

    #[test]
    fn the_described_collection_wins() {
        assert_eq!(fit(&at(3, 0xffc0, 1), 3, 0xffc0), Some(0));
        assert_eq!(fit(&at(2, 0xffc0, 1), 0, 0xffc0), Some(1));
        assert_eq!(fit(&at(0, 0xff00, 1), 0, 0xffc0), Some(2));
        assert_eq!(fit(&at(-1, 0x0c, 1), 0, 0xffc0), None);
        assert_eq!(fit(&at(0, 0x0c, 1), 0, 0xffc0), None);
        assert_eq!(fit(&at(-1, 0xffc0, 1), 0, 0xffc0), Some(0));
        assert_eq!(fit(&at(1, 0x0c, 1), 0, 0xffc0), None);
        assert_eq!(fit(&at(0, 0xff00, 1), 0, 0), Some(2));
        assert_eq!(fit(&at(1, 0, 1), 0, 0), None);
    }

    #[test]
    fn system_mouse_and_keyboard_are_never_opened() {
        assert_eq!(fit(&at(0, 1, 2), 0, 0xffc0), None);
        assert_eq!(fit(&at(0, 1, 6), 0, 0xffc0), None);
    }

    #[test]
    fn a_device_with_many_collections_keeps_its_first_connection_time() {
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let ids = |list: &[&str]| list.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let first = connected(&BTreeMap::new(), ids(&["a", "a"]).into_iter(), start);
        let second = connected(&first, ids(&["a", "b", "a"]).into_iter(), later);
        assert_eq!((second["a"], second["b"]), (start, later));
        let gone = connected(&second, ids(&["b"]).into_iter(), later);
        let back = connected(&gone, ids(&["a"]).into_iter(), later);
        assert_eq!(back["a"], later);
    }

    #[test]
    fn the_preview_shows_only_what_the_device_accepted() {
        let instance = format!("test-{}", std::process::id());
        let mouse = lights::key(Element::Mouse, &instance);
        let frame = Frame {
            zones: vec![Rgb(1, 2, 3), Rgb::default()],
            ..Default::default()
        };
        let mut shown = Shown::new(Element::Mouse, Some(&instance));
        assert!(!shown.clear());
        shown.set(frame.clone());
        assert_eq!(ngine_core::live::latest(&mouse), Some(frame.clone()));
        let keyboard = lights::key(Element::Keyboard, &instance);
        assert_eq!(ngine_core::live::latest(&keyboard), None);
        assert!(shown.clear());
        assert_eq!(ngine_core::live::latest(&mouse), None);
        // Odłączenie zamyka połączenie razem z podglądem.
        shown.set(frame);
        drop(shown);
        assert_eq!(ngine_core::live::latest(&mouse), None);
    }

    #[test]
    fn no_model_belongs_to_two_threads() {
        for pid in 0..=u16::MAX {
            let owners = [
                mice::find(pid).is_some(),
                keyboards::find(pid).is_some(),
                headsets::find(pid).is_some(),
                nova::find(pid).is_some(),
                lamps::find(pid).is_some_and(|model| !model.is_headset()),
                gadgets::find(pid).is_some(),
            ];
            let count = owners.iter().filter(|owns| **owns).count();
            assert!(count <= 1, "{pid:04x}");
        }
    }
}
