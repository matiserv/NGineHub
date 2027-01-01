//! Podłączanie urządzeń i rozmowa z nimi przez HID.
//!
//! Jeden wątek pilnuje, co jest podłączone. Windows sam mówi o zmianach, więc
//! niczego nie trzeba odpytywać. Każde urządzenie, które ma coś do
//! powiedzenia, dostaje dwa wątki: jeden pisze, drugi czyta.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::Event;
use crate::devices::{self, Model};
use crate::models::MODELS;
use crate::protocol::{self, Change, Command, Packet, Protocol};
use crate::wire::{Job, Port};
use ngine_core::hid::lent::saving;
use ngine_core::hid::{HidDevice, HidResult, open_path, paths as present, usb_instance_for_hid};

mod shift;

/// Świeżo podłączone urządzenie bywa jeszcze zajęte przez system.
const RETRY: Duration = Duration::from_secs(2);
const ATTEMPTS: u32 = 5;

pub enum Message {
    /// Zmieniło się coś w podłączonych urządzeniach.
    Changed,
    Removed(String),
    Send(Target, Command),
    ForgetMotion(Target),
    /// Rozmowa krok po kroku, na przykład zapis do pamięci urządzenia.
    Run(Target, Port, Job),
    Shutdown,
}

/// Zlecenie dla wątku, który pisze do jednego urządzenia.
enum Task {
    Command(Command),
    Shift(shift::Order),
    Job(Port, Job),
}

pub fn spawn(events: async_channel::Sender<Event>) -> Sender<Message> {
    let (tx, rx) = channel();
    let messages = tx.clone();
    thread::spawn(move || {
        let watch = ngine_core::hid::watch(move |removed| {
            let _ = messages.send(removed.map_or(Message::Changed, Message::Removed));
        });
        manage(rx, events, watch.is_some());
    });
    tx
}

/// Najlepsze z podłączonych urządzeń. Jeśli do fragmentu pasuje kilka części
/// jednego interfejsu, polecenia przyjmuje ta zdefiniowana przez producenta.
fn locate<'a>(present: &'a [String], fragments: &[&str]) -> Option<&'a str> {
    fragments.iter().find_map(|fragment| {
        let found: Vec<&String> = present
            .iter()
            .filter(|path| devices::matches(path, &[fragment]))
            .collect();
        let vendor = |path: &&&String| {
            open_path(path)
                .and_then(|device| device.get_device_info())
                .is_ok_and(|info| info.usage_page() >= 0xFF00)
        };
        match found[..] {
            [] => None,
            [only] => Some(only.as_str()),
            _ => Some(found.iter().find(vendor).unwrap_or(&found[0]).as_str()),
        }
    })
}

/// Jedno połączenie z konkretną sztuką. Ponowne włożenie do tego samego
/// gniazda tworzy nowy token, nawet gdy system ponownie nada tę samą ścieżkę.
#[derive(Clone, Debug)]
pub struct Target {
    pub model: &'static Model,
    pub instance: Arc<str>,
    path: Arc<str>,
    alive: Arc<AtomicBool>,
    /// Klatki podświetlenia nie mogą wejść w środek zapisu do pamięci.
    traffic: Arc<Mutex<()>>,
}

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.alive, &other.alive)
    }
}

impl Target {
    pub fn new(model: &'static Model, instance: &str, path: &str) -> Self {
        Self {
            model,
            instance: instance.into(),
            path: path.into(),
            alive: Arc::new(AtomicBool::new(true)),
            traffic: Arc::default(),
        }
    }

    /// Rozmowa na wyłączność. Blokada nie chroni danych, więc panika
    /// innego wątku niczego w niej nie psuje.
    pub fn exclusive(&self) -> MutexGuard<'_, ()> {
        self.traffic
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Każde ponowne otwarcie sprawdza właściciela ścieżki i firmware.
    fn open(&self) -> Option<HidDevice> {
        if !self.alive() {
            return None;
        }
        let device = open_path(&self.path).ok()?;
        let firmware = device.get_device_info().ok()?.release_number();
        (self.model.firmware.contains(&firmware)
            && usb_instance_for_hid(&self.path).as_deref() == Some(&*self.instance)
            && self.alive())
        .then_some(device)
    }

    pub fn open_lights(&self) -> Option<HidDevice> {
        let paths = self.model.lights.as_ref()?.paths;
        if paths.is_empty() {
            // Mysz, klawiatura i podkładka sterują RGB na swoim głównym HID.
            return self.open();
        }
        // Niektóre mikrofony mają oddzielny kontroler o innym PID.
        // W razie niejednoznaczności nie zgadujemy, który do nich należy.
        let mut candidates = BTreeMap::<String, Vec<String>>::new();
        for path in present()?
            .into_iter()
            .filter(|p| devices::matches(p, paths))
        {
            candidates
                .entry(usb_instance_for_hid(&path)?)
                .or_default()
                .push(path);
        }
        let group = candidates.get(&*self.instance).or_else(|| {
            if candidates.len() == 1 {
                candidates.values().next()
            } else {
                None
            }
        })?;
        let device = open_path(locate(group, paths)?).ok()?;
        (self.alive() && device.get_device_info().ok()?.release_number() > 1).then_some(device)
    }
}

struct Link {
    target: Target,
    session: u64,
    /// `None`: z tym urządzeniem nie ma o czym rozmawiać.
    tasks: Option<Sender<Task>>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.target.alive.store(false, Ordering::Release);
        // Budzi wątek, który czeka na polecenia, żeby mógł się skończyć.
        if let Some(tasks) = &self.tasks {
            let _ = tasks.send(Task::Command(Command::Poll));
        }
    }
}

fn manage(rx: Receiver<Message>, events: async_channel::Sender<Event>, watching: bool) {
    let mut links: Vec<Link> = vec![];
    let mut versions = HashMap::new();
    let mut attempts = ATTEMPTS;
    let mut scan = true;
    loop {
        if scan {
            let complete = rescan(&mut links, &mut versions, &events);
            shift::publish(&links);
            attempts = if complete { 0 } else { attempts.max(1) - 1 };
        }
        scan = false;
        let message = if attempts > 0 {
            rx.recv_timeout(RETRY)
        } else if !watching {
            // Tylko gdy Windows odmówił rejestracji powiadomień.
            rx.recv_timeout(Duration::from_secs(30))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match message {
            Ok(Message::Send(target, command)) => assign(&links, &target, Task::Command(command)),
            Ok(Message::ForgetMotion(target)) => {
                assign(&links, &target, Task::Shift(shift::Order::Forget))
            }
            Ok(Message::Run(target, port, job)) => assign(&links, &target, Task::Job(port, job)),
            Ok(Message::Removed(path)) => {
                // Po szybkim powrocie ta sama ścieżka może być znów widoczna.
                // Unieważniamy stare połączenie przed ponownym skanem.
                versions.retain(|known, _| !known.eq_ignore_ascii_case(&path));
                disconnect_path(&mut links, &path, &events);
                (scan, attempts) = (true, ATTEMPTS);
            }
            Ok(Message::Changed) => (scan, attempts) = (true, ATTEMPTS),
            Err(RecvTimeoutError::Timeout) => scan = true,
            Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                shift::shutdown(&links);
                return;
            }
        }
    }
}

/// Zlecenie dla urządzenia, którego już nie ma, przepada. Nadawca pracy
/// pozna to po zamkniętym kanale.
fn assign(links: &[Link], target: &Target, task: Task) {
    let link = links.iter().find(|link| link.target == *target);
    if let Some(tasks) = link.and_then(|link| link.tasks.as_ref()) {
        let _ = tasks.send(task);
    }
}

fn disconnect_path(links: &mut Vec<Link>, path: &str, events: &async_channel::Sender<Event>) {
    if let Some(index) = links
        .iter()
        .position(|link| link.target.path.eq_ignore_ascii_case(path))
    {
        let link = links.swap_remove(index);
        let target = link.target.clone();
        drop(link);
        let _ = events.send_blocking(Event::Disconnected(target));
    }
}

/// Porównuje listę połączeń z tym, co jest podłączone. Zwraca `false`, jeśli
/// któregoś urządzenia nie udało się jeszcze otworzyć.
fn rescan(
    links: &mut Vec<Link>,
    versions: &mut HashMap<String, u16>,
    events: &async_channel::Sender<Event>,
) -> bool {
    // Błąd odczytu listy nie oznacza odłączenia wszystkich urządzeń.
    let Some(present) = present() else {
        return false;
    };
    versions.retain(|path, _| present.contains(path));
    let mut complete = true;
    let groups = group_interfaces(present, |path| {
        let id = usb_instance_for_hid(path);
        complete &= id.is_some();
        id
    });
    let mut wanted = Vec::new();
    let mut claimed = HashSet::new();
    let mut audio = HashSet::new();
    for model in MODELS {
        for (instance, paths) in &groups {
            if claimed.contains(instance) || audio.contains(model.name) {
                continue;
            }
            let mut find = |fragments: &[&str]| {
                let path = locate(paths, fragments)?;
                if !versions.contains_key(path) {
                    match open_path(path).and_then(|device| device.get_device_info()) {
                        Ok(info) => versions.insert(path.to_owned(), info.release_number()),
                        Err(_) => {
                            complete = false;
                            return None;
                        }
                    };
                }
                model.firmware.contains(&versions[path]).then_some(path)
            };
            let candidate = find(model.control)
                .map(|path| (path, false))
                .or_else(|| find(model.dongle).map(|path| (path, true)));
            if let Some((path, wireless)) = candidate {
                claimed.insert(instance);
                // Windows może wystawiać audio pod innym PID niż sterowanie.
                // Dopóki nie znamy powiązania, zachowujemy jedną kartę na model.
                if model.has_microphone() {
                    audio.insert(model.name);
                }
                wanted.push((model, instance, path, wireless));
            }
        }
    }

    let mut previous = std::mem::take(links);
    for (model, instance, path, wireless) in wanted {
        let existing = previous.iter().position(|link| {
            link.target.model == model
                && &*link.target.instance == instance
                && &*link.target.path == path
        });
        if let Some(index) = existing {
            links.push(previous.swap_remove(index));
        } else {
            links.push(connect(
                Target::new(model, instance, path),
                wireless,
                events,
            ));
        }
    }
    for link in previous {
        let target = link.target.clone();
        drop(link);
        let _ = events.send_blocking(Event::Disconnected(target));
    }
    complete
}

/// Kolekcje HID (COL) należą do jednej sztuki, nawet gdy mają różne MI.
/// Brak potwierdzonego rodzica USB nie może oznaczać „pierwsza pasująca”.
fn group_interfaces(
    paths: Vec<String>,
    mut identify: impl FnMut(&str) -> Option<String>,
) -> BTreeMap<String, Vec<String>> {
    let mut result = BTreeMap::<String, Vec<String>>::new();
    for path in paths {
        let supported = MODELS.iter().any(|model| {
            devices::matches(&path, model.control) || devices::matches(&path, model.dongle)
        });
        if supported && let Some(id) = identify(&path) {
            result.entry(id).or_default().push(path);
        }
    }
    result
}

fn connect(target: Target, wireless: bool, events: &async_channel::Sender<Event>) -> Link {
    let mut tasks = None;
    if target.model.protocol == Protocol::None && target.model.memory.is_none() {
        let _ = events.send_blocking(Event::Connected {
            target: target.clone(),
            wireless,
        });
    } else {
        let (tx, rx) = channel();
        let talk = Talk {
            model: target.model,
            target: target.clone(),
            wireless,
            tasks: tx.clone(),
            events: events.clone(),
        };
        tasks = Some(tx);
        thread::spawn(move || talk.start(rx));
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    Link {
        target,
        tasks,
        session: NEXT.fetch_add(1, Ordering::Relaxed),
    }
}

/// Rozmowa z jednym urządzeniem. Kończy ją dopiero zniknięcie ścieżki, a po
/// zwykłym błędzie urządzenie otwieramy od nowa.
#[derive(Clone)]
struct Talk {
    model: &'static Model,
    target: Target,
    wireless: bool,
    tasks: Sender<Task>,
    events: async_channel::Sender<Event>,
}

impl Talk {
    fn alive(&self) -> bool {
        self.target.alive()
    }

    fn report(&self, changes: impl IntoIterator<Item = Change>) {
        for change in changes {
            if !self.alive() {
                return;
            }
            let _ = self
                .events
                .send_blocking(Event::Change(self.target.clone(), change));
        }
    }

    fn refresh(&self) {
        let _ = self.tasks.send(Task::Command(Command::Refresh));
    }

    fn start(self, rx: Receiver<Task>) {
        // Stan czytamy, zanim ruszy podświetlenie: oba idą tym samym kanałem.
        let status = read_status(&self.target);
        // Odczyt musi czekać, zanim padnie pierwsze pytanie.
        let speaks = self.model.protocol.speaks();
        let mut device = speaks.then(|| self.target.open()).flatten();
        if !self.alive() {
            return;
        }
        let wireless = self.wireless;
        let connected = Event::Connected {
            target: self.target.clone(),
            wireless,
        };
        let _ = self.events.send_blocking(connected);
        self.report(status.into_iter().flatten());
        self.refresh();
        let writer = self.clone();
        thread::spawn(move || writer.write(rx));

        let mut asleep = wireless;
        while speaks && self.alive() {
            if let Some(device) = device {
                self.listen(&device, &mut asleep);
            }
            if !self.alive() {
                return;
            }
            thread::sleep(RETRY);
            device = self.target.open();
            if device.is_some() && self.alive() {
                self.refresh();
            }
        }
    }

    /// Czeka na raporty aż do pierwszego błędu.
    fn listen(&self, device: &HidDevice, asleep: &mut bool) {
        let mut buf = [0u8; 256];
        // Przy przejściu na kabel odbiornik pozostaje podłączony. Czekanie
        // bez limitu zatrzymywało wątek z uchwytem do starego urządzenia.
        while let Ok(len) = device.read_timeout(&mut buf, 1000) {
            if !self.alive() {
                return;
            }
            if len == 0 {
                continue;
            }
            let changes = protocol::parse(self.model, &buf[..len]);
            let awake = changes.iter().find_map(|change| match change {
                Change::Awake(awake) => Some(*awake),
                _ => None,
            });
            if awake == Some(false) && self.model.max_dpi.is_some() {
                let _ = self.tasks.send(Task::Shift(shift::Order::Asleep));
            }
            self.report(changes);
            if let Some(awake) = awake {
                // Uśpione urządzenie nie odpowiadało, więc pytamy jeszcze raz.
                if awake && *asleep {
                    self.refresh();
                }
                *asleep = !awake;
            }
        }
    }

    fn write(&self, rx: Receiver<Task>) {
        let mut device = None;
        let mut motion = shift::State::default();
        let poll = self.model.protocol.poll(self.model);
        loop {
            let task = match poll {
                Some(interval) => rx.recv_timeout(interval),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            if !self.alive() {
                return;
            }
            match task {
                Ok(Task::Command(command)) => {
                    if let Command::Motion(value) = command {
                        motion.applied(self.obey(command, &mut device).then_some(value));
                    } else {
                        self.obey(command, &mut device);
                    }
                }
                Ok(Task::Shift(order)) => motion.handle(order, &self.target, device.as_ref()),
                Ok(Task::Job(Port::Mix, job)) => {
                    if !self.sample(&mut device, job) {
                        device = None;
                    }
                }
                Ok(Task::Job(port, job)) => self.perform(port, job),
                Err(RecvTimeoutError::Timeout) => {
                    self.obey(Command::Poll, &mut device);
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn obey(&self, command: Command, device: &mut Option<HidDevice>) -> bool {
        let mut packets = protocol::packets(self.model, command);
        if self.wireless && matches!(command, Command::Refresh | Command::Poll) {
            packets.splice(0..0, protocol::packets(self.model, Command::Reach));
        }
        let mut complete = !packets.is_empty();
        for packet in packets {
            if !self.alive() {
                return false;
            }
            // Drugie podejście na wypadek, gdyby otwarte połączenie padło.
            for _ in 0..2 {
                if device.is_none() {
                    *device = self.target.open();
                }
                match device {
                    Some(open) if self.send(open, &packet).is_ok() => break,
                    _ => *device = None,
                }
            }
            complete &= device.is_some();
            thread::sleep(self.model.protocol.pause());
        }
        complete
    }

    // The station writer already owns this interface. Drain stale replies,
    // then issue one read on its existing handle. An error drops that handle.
    fn sample(&self, device: &mut Option<HidDevice>, job: Job) -> bool {
        if self.model.name != "Cloud Alpha 2 Wireless" {
            return false;
        }
        let Ok(_saving) = saving(&self.target.instance) else {
            return false;
        };
        let _exclusive = self.target.exclusive();
        if device.is_none() {
            *device = self.target.open();
        }
        let Some(port) = device.as_mut() else {
            return false;
        };
        let mut bytes = [0; 256];
        for _ in 0..32 {
            match port.read_timeout(&mut bytes, 0) {
                Ok(0) => return job(port),
                Ok(_) => continue,
                Err(_) => return false,
            }
        }
        false
    }

    /// Nowy uchwyt ma pustą kolejkę, więc praca widzi tylko świeże odpowiedzi.
    fn perform(&self, port: Port, job: Job) {
        // Nagrywanie poczeka na koniec całej pracy, a zaczęte ją wyklucza.
        let Ok(_saving) = saving(&self.target.instance) else {
            return;
        };
        let _exclusive = self.target.exclusive();
        let device = match port {
            Port::Control => self.target.open(),
            Port::Mix => return,
            Port::Lights => self.target.open_lights(),
        };
        if let Some(mut device) = device {
            job(&mut device);
        }
    }

    fn send(&self, device: &HidDevice, packet: &Packet) -> HidResult<()> {
        send(device, packet)?;
        if let Packet::Ask(asked) = packet {
            let (pause, tries) = self.model.protocol.listen();
            for _ in 0..tries {
                thread::sleep(pause);
                let mut reply = [0u8; 65];
                reply[0] = asked[0];
                // Brak odpowiedzi to jeszcze nie awaria.
                let Ok(len) = device.get_feature_report(&mut reply) else {
                    break;
                };
                let reply = &reply[..len.min(reply.len())];
                let changes = protocol::answer(self.model, asked, reply);
                if !changes.is_empty() {
                    self.report(changes);
                    break;
                }
            }
        }
        Ok(())
    }
}

pub fn send(device: &HidDevice, packet: &Packet) -> HidResult<()> {
    match packet {
        Packet::Output(bytes) => ngine_core::hid::send(device, bytes, false),
        Packet::Feature(bytes) | Packet::Ask(bytes) => ngine_core::hid::send(device, bytes, true),
    }
}

/// Stan początkowy QuadCast S. Inne modele odpowiadają na zwykłe pytania.
fn read_status(target: &Target) -> Option<[Change; 2]> {
    let model = target.model;
    let Protocol::ReportsOnly { acknowledged, .. } = model.protocol else {
        return None;
    };
    let device = target.open_lights()?;
    ngine_core::hid::send(&device, &protocol::STATUS_REQUEST, true).ok()?;
    let mut report = [0u8; 65];
    let mut len = 0;
    for _ in 0..=acknowledged as u8 {
        thread::sleep(Duration::from_millis(50));
        report = [0; 65];
        len = device.get_feature_report(&mut report).ok()?;
    }
    protocol::status(model, &report[..len.min(report.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_hid_paths_are_grouped_by_usb_parent_or_rejected_if_unknown() {
        let paths = ["second", "unknown", "first"]
            .map(|serial| format!(r"\\?\HID#VID_03F0&PID_0B97&MI_02#{serial}#{{4d1e55b2}}"));
        let groups = group_interfaces(paths.to_vec(), |path| {
            if path == paths[2] {
                Some("A".into())
            } else if path == paths[0] {
                Some("B".into())
            } else {
                None
            }
        });
        assert_eq!(groups.len(), 2);
        assert_eq!(groups["A"], [paths[2].clone()]);
        assert_eq!(groups["B"], [paths[0].clone()]);
    }

    #[test]
    fn removal_invalidates_only_that_connection_even_after_fast_reconnect() {
        let model = crate::protocol::named("Pulsefire Haste 2");
        let a = Target::new(model, "a", "HID#A");
        let b = Target::new(model, "b", "HID#B");
        let (events, rx) = async_channel::unbounded();
        let mut links = vec![
            Link {
                target: a.clone(),
                session: 1,
                tasks: None,
            },
            Link {
                target: b.clone(),
                session: 2,
                tasks: None,
            },
        ];
        disconnect_path(&mut links, "hid#a", &events);
        assert!(matches!(rx.try_recv(), Ok(Event::Disconnected(target)) if target == a));
        assert!(!a.alive());
        assert!(b.alive());
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, b);
        assert_ne!(a, Target::new(model, "a", "HID#A"));
    }

    #[test]
    fn earlier_fragments_win() {
        let present = [
            r"\\?\HID#VID_03F0&PID_07AF&MI_03&Col04#1#{4d1e55b2}",
            r"\\?\HID#VID_03F0&PID_07B4&MI_02&Col04#2#{4d1e55b2}",
        ]
        .map(String::from);
        let model = &MODELS[0];
        assert_eq!(locate(&present, model.control), Some(present[1].as_str()));
        assert_eq!(
            locate(&present[..1], model.control),
            Some(present[0].as_str())
        );
        assert_eq!(locate(&present, model.dongle), None);
    }
}
