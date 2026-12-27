//! Urządzenia SteelSeries po USB.

mod handover;
pub mod headset;
pub mod headset_lamp;
pub mod keyboard;
pub mod lamp;
pub mod mouse;
pub mod station;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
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
fn enumerate() -> Vec<Found> {
    hid::collections(VENDOR)
        .unwrap_or_default()
        .into_iter()
        .map(|d| Found {
            pid: d.product_id(),
            interface: d.interface_number(),
            page: d.usage_page(),
            usage: d.usage(),
            path: d.path().to_owned(),
            name: d.product_string().unwrap_or_default().trim().to_owned(),
        })
        .collect()
}

/// Kolekcje podłączonych urządzeń. Szuka ich od nowa tylko po zmianie.
pub fn found() -> Vec<Found> {
    let names = names();
    let mut seen = SEEN.lock().unwrap();
    let now = Instant::now();
    let read = match &*seen {
        Some(last) if last.names == names => {
            (last.read - last.changed < SETTLE && now - last.read > RETRY).then_some(last.changed)
        }
        _ => Some(now),
    };
    if let Some(changed) = read {
        let found = if names.is_empty() {
            Vec::new()
        } else {
            enumerate()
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
}

fn open_one(found: &Found) -> Option<HidDevice> {
    hid::open_path(found.path.to_str().ok()?).ok()
}

fn open_with_instance(found: &Found) -> Option<Opened> {
    Some(Opened {
        device: open_one(found)?,
        instance: found.instance(),
    })
}

/// Klatka, którą urządzenie przyjęło jako ostatnią, i jej podgląd w oknie.
struct Shown {
    key: String,
    element: Element,
    frame: Option<Frame>,
    preview: Publisher,
}

impl Shown {
    fn new(element: Element, instance: Option<&str>) -> Self {
        let key = lights::key(element, instance.unwrap_or_default());
        Self {
            element,
            frame: None,
            preview: Publisher::new(&key),
            key,
        }
    }

    fn order(&self) -> lights::channels::Mapping {
        lights::channels::current().mapping(self.element, &self.key)
    }

    /// Do porównania raportów i ponownego wysłania po pytaniu sprzętowym
    /// zachowujemy faktyczne bajty. Podgląd dostaje kolory sprzed korekcji.
    fn send(
        &mut self,
        frame: Frame,
        send: impl FnOnce(&Frame, Option<&Frame>) -> HidResult<()>,
    ) -> HidResult<()> {
        let physical = self.order().frame(&frame);
        let _frame = trace::streaming();
        send(&physical, self.frame.as_ref())?;
        self.preview.publish(&frame);
        self.frame = Some(match physical {
            std::borrow::Cow::Owned(wire) => wire,
            std::borrow::Cow::Borrowed(_) => frame,
        });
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
    open_one(found().iter().find(same)?)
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
        thread::sleep(self.ready.saturating_duration_since(Instant::now()));
        hid::send(self.device, &packet.raw(), packet.feature)?;
        if packet.reply {
            self.device.read_timeout(&mut [0; 64], 200)?;
        }
        self.ready = Instant::now() + self.gap;
        Ok(())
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
    /// przypadkowej klatki animacji. `None`, gdy nie wiadomo, co wybrano:
    /// wtedy zostaje ostatnia klatka, bo czerń zgasiłaby diody na stałe.
    pub still: Option<Rgb>,
    pub reply: Box<dyn FnOnce(Request, Result<Reading, Error>) + Send>,
}

impl Question {
    fn is_for(&self, instance: Option<&str>) -> bool {
        instance == Some(&self.request.instance)
    }

    /// Czy odpowiedź może zmienić pamięć urządzenia.
    fn writes(&self) -> bool {
        matches!(self.request.action, Action::Write { .. })
    }

    fn answer(self, line: &mut Line) {
        let mut perform = || {
            let (_, model) = settings::find(self.pid).ok_or(Error::Unavailable)?;
            // Zapisu nie wolno przerwać w połowie, więc nagrywanie na niego czeka.
            let _saving = self
                .writes()
                .then(|| hid::lent::saving(&self.request.instance))
                .transpose()
                .map_err(|_| Error::Recorded)?;
            settings::perform(model, line, &self.request.action)
        };
        let result = perform();
        (self.reply)(self.request, result);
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
    open_one(best(&found, pid, port.interface, port.page)?)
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
