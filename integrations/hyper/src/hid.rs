//! Podłączanie urządzeń i rozmowa z nimi przez HID.
//!
//! Jeden wątek pilnuje, co jest podłączone. Windows sam mówi o zmianach, więc
//! niczego nie trzeba odpytywać. Każde urządzenie, które ma coś do
//! powiedzenia, dostaje dwa wątki: jeden pisze, drugi czyta.

use std::collections::{HashMap, HashSet};
use std::ffi::{CString, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice, HidResult};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_NOTIFY_ACTION, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use windows::core::PCWSTR;

use crate::Event;
use crate::devices::{self, Model};
use crate::models::MODELS;
use crate::protocol::{self, Change, Command, Packet, Protocol};

/// Świeżo podłączone urządzenie bywa jeszcze zajęte przez system.
const RETRY: Duration = Duration::from_secs(2);
const ATTEMPTS: u32 = 5;

pub enum Message {
    /// Zmieniło się coś w podłączonych urządzeniach.
    Changed,
    Send(&'static Model, Command),
    Shutdown,
}

pub fn spawn(events: async_channel::Sender<Event>) -> Sender<Message> {
    let (tx, rx) = channel();
    let messages = tx.clone();
    thread::spawn(move || {
        let watch = watch(messages);
        manage(rx, events, watch.is_some());
    });
    tx
}

struct Watch {
    handle: HCMNOTIFICATION,
    context: Arc<Sender<Message>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // Po pomyślnym wyrejestrowaniu żaden callback nie użyje już context.
        // Przy błędzie zachowujemy jedną referencję na potrzeby Windows.
        let status = unsafe { CM_Unregister_Notification(self.handle) };
        if status != CR_SUCCESS {
            std::mem::forget(self.context.clone());
            eprintln!("wyrejestrowanie powiadomień HID: {status:?}");
        }
    }
}

/// Prosi Windows o wiadomość przy każdym podłączeniu i odłączeniu.
fn watch(messages: Sender<Message>) -> Option<Watch> {
    unsafe extern "system" fn changed(
        _: HCMNOTIFICATION,
        context: *const c_void,
        _: CM_NOTIFY_ACTION,
        _: *const CM_NOTIFY_EVENT_DATA,
        _: u32,
    ) -> u32 {
        let messages = unsafe { &*context.cast::<Sender<Message>>() };
        let _ = messages.send(Message::Changed);
        0
    }
    let filter = CM_NOTIFY_FILTER {
        cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        u: CM_NOTIFY_FILTER_0 {
            DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                ClassGuid: GUID_DEVINTERFACE_HID,
            },
        },
        ..Default::default()
    };
    let context = Arc::new(messages);
    let mut handle = HCMNOTIFICATION::default();
    let status = unsafe {
        CM_Register_Notification(
            &filter,
            Some(Arc::as_ptr(&context).cast()),
            Some(changed),
            &mut handle,
        )
    };
    if status != CR_SUCCESS {
        eprintln!("powiadomienia o urządzeniach: {status:?}");
        return None;
    }
    Some(Watch { handle, context })
}

/// Ścieżki wszystkich podłączonych urządzeń HID. Żadnego nie otwiera.
fn present() -> Option<Vec<String>> {
    let mut len = 0;
    let mut buf = vec![];
    unsafe {
        let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        let class = &GUID_DEVINTERFACE_HID;
        if CM_Get_Device_Interface_List_SizeW(&mut len, class, PCWSTR::null(), flags) != CR_SUCCESS
        {
            return None;
        }
        // Zapas na urządzenie, które pojawi się w międzyczasie.
        buf.resize(len as usize + 1024, 0);
        if CM_Get_Device_Interface_ListW(class, PCWSTR::null(), &mut buf, flags) != CR_SUCCESS {
            return None;
        }
    }
    Some(
        buf.split(|c| *c == 0)
            .filter(|path| !path.is_empty())
            .map(String::from_utf16_lossy)
            .collect(),
    )
}

fn open_path(path: &str) -> HidResult<HidDevice> {
    // disable_device_discovery jest globalne i może wywołać panic, jeśli inna
    // integracja utworzyła już kontekst. Inicjalizujemy własny tylko raz.
    static API: Mutex<Option<HidApi>> = Mutex::new(None);
    let path = CString::new(path).unwrap_or_default();
    let mut slot = API.lock().unwrap_or_else(|error| error.into_inner());
    let api = match slot.as_ref() {
        Some(api) => api,
        None => slot.insert(HidApi::new()?),
    };
    api.open_path(&path)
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

/// Otwiera pierwsze urządzenie, którego ścieżka pasuje do podanych fragmentów.
pub fn open(fragments: &[&str]) -> Option<HidDevice> {
    let device = open_path(locate(&present()?, fragments)?).ok()?;
    // Także interfejs diod może przejść do trybu aktualizacji.
    (device.get_device_info().ok()?.release_number() > 1).then_some(device)
}

struct Link {
    model: &'static Model,
    path: String,
    /// `None`: z tym urządzeniem nie ma o czym rozmawiać.
    commands: Option<Sender<Command>>,
    alive: Arc<AtomicBool>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
        // Budzi wątek, który czeka na polecenia, żeby mógł się skończyć.
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Poll);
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
            Ok(Message::Send(model, command)) => {
                let link = links.iter().find(|link| link.model == model);
                if let Some(commands) = link.and_then(|link| link.commands.as_ref()) {
                    let _ = commands.send(command);
                }
            }
            Ok(Message::Changed) => (scan, attempts) = (true, ATTEMPTS),
            Err(RecvTimeoutError::Timeout) => scan = true,
            Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => return,
        }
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
    // Ta sama mysz może być widoczna i przez kabel, i przez odbiornik.
    let mut names = HashSet::new();
    for model in MODELS {
        let mut find = |fragments: &[&str]| {
            let path = locate(&present, fragments)?.to_owned();
            if !versions.contains_key(&path) {
                match open_path(&path).and_then(|device| device.get_device_info()) {
                    Ok(info) => versions.insert(path.clone(), info.release_number()),
                    Err(_) => {
                        complete = false;
                        return None;
                    }
                };
            }
            model.firmware.contains(&versions[&path]).then_some(path)
        };
        // Kabel ma pierwszeństwo przed odbiornikiem.
        let wanted = find(model.control)
            .map(|path| (path, false))
            .or_else(|| find(model.dongle).map(|path| (path, true)))
            .filter(|_| names.insert(model.name));

        let current = links.iter().position(|link| link.model == model);
        if current.map(|index| &links[index].path) == wanted.as_ref().map(|(path, _)| path) {
            continue;
        }
        if let Some(index) = current {
            links.remove(index);
            if wanted.is_none() {
                let _ = events.send_blocking(Event::Disconnected(model));
            }
        }
        if let Some((path, wireless)) = wanted {
            links.push(connect(model, path, wireless, events));
        }
    }
    complete
}

fn connect(
    model: &'static Model,
    path: String,
    wireless: bool,
    events: &async_channel::Sender<Event>,
) -> Link {
    let alive = Arc::new(AtomicBool::new(true));
    let mut commands = None;
    if model.protocol == Protocol::None {
        let _ = events.send_blocking(Event::Connected { model, wireless });
    } else {
        let (tx, rx) = channel();
        let talk = Talk {
            model,
            path: path.clone(),
            wireless,
            commands: tx.clone(),
            events: events.clone(),
            alive: alive.clone(),
        };
        commands = Some(tx);
        thread::spawn(move || talk.start(rx));
    }
    Link {
        model,
        path,
        commands,
        alive,
    }
}

/// Rozmowa z jednym urządzeniem. Kończy ją dopiero zniknięcie ścieżki, a po
/// zwykłym błędzie urządzenie otwieramy od nowa.
#[derive(Clone)]
struct Talk {
    model: &'static Model,
    path: String,
    wireless: bool,
    commands: Sender<Command>,
    events: async_channel::Sender<Event>,
    /// Gaśnie, gdy urządzenie odłączono albo znalazło się lepsze połączenie.
    alive: Arc<AtomicBool>,
}

impl Talk {
    fn alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    fn report(&self, changes: impl IntoIterator<Item = Change>) {
        for change in changes {
            if !self.alive() {
                return;
            }
            let _ = self.events.send_blocking(Event::Change(self.model, change));
        }
    }

    fn start(self, rx: Receiver<Command>) {
        // Stan czytamy, zanim ruszy podświetlenie: oba idą tym samym kanałem.
        let status = read_status(self.model);
        // Odczyt musi czekać, zanim padnie pierwsze pytanie.
        let speaks = self.model.protocol.speaks();
        let mut device = speaks.then(|| self.open()).flatten();
        if !self.alive() {
            return;
        }
        let (model, wireless) = (self.model, self.wireless);
        let connected = Event::Connected { model, wireless };
        let _ = self.events.send_blocking(connected);
        self.report(status.into_iter().flatten());
        let _ = self.commands.send(Command::Refresh);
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
            device = self.open();
            if device.is_some() && self.alive() {
                let _ = self.commands.send(Command::Refresh);
            }
        }
    }

    /// Po błędzie ta sama ścieżka może prowadzić do innej wersji firmware.
    fn open(&self) -> Option<HidDevice> {
        if !self.alive() {
            return None;
        }
        let device = open_path(&self.path).ok()?;
        let firmware = device.get_device_info().ok()?.release_number();
        self.model.firmware.contains(&firmware).then_some(device)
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
            self.report(changes);
            if let Some(awake) = awake {
                // Uśpione urządzenie nie odpowiadało, więc pytamy jeszcze raz.
                if awake && *asleep {
                    let _ = self.commands.send(Command::Refresh);
                }
                *asleep = !awake;
            }
        }
    }

    fn write(&self, rx: Receiver<Command>) {
        let mut device = None;
        let poll = self.model.protocol.poll(self.model);
        loop {
            let command = match poll {
                Some(interval) => rx.recv_timeout(interval),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            if !self.alive() {
                return;
            }
            let command = match command {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => Command::Poll,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let mut packets = protocol::packets(self.model, command);
            if self.wireless && matches!(command, Command::Refresh | Command::Poll) {
                packets.splice(0..0, protocol::packets(self.model, Command::Reach));
            }
            for packet in packets {
                if !self.alive() {
                    return;
                }
                // Drugie podejście na wypadek, gdyby otwarte połączenie padło.
                for _ in 0..2 {
                    if device.is_none() {
                        device = self.open();
                    }
                    match &device {
                        Some(open) if self.send(open, &packet).is_ok() => break,
                        _ => device = None,
                    }
                }
                thread::sleep(self.model.protocol.pause());
            }
        }
    }

    fn send(&self, device: &HidDevice, packet: &Packet) -> HidResult<()> {
        send(device, packet)?;
        if let Packet::Ask(asked) = packet {
            thread::sleep(Duration::from_millis(50));
            let mut reply = [0u8; 65];
            reply[0] = asked[0];
            // Brak odpowiedzi to jeszcze nie awaria.
            if let Ok(len) = device.get_feature_report(&mut reply) {
                let reply = &reply[..len.min(reply.len())];
                self.report(protocol::answer(self.model, asked, reply));
            }
        }
        Ok(())
    }
}

pub fn send(device: &HidDevice, packet: &Packet) -> HidResult<()> {
    match packet {
        Packet::Output(bytes) => device.write(bytes).map(drop),
        Packet::Feature(bytes) | Packet::Ask(bytes) => device.send_feature_report(bytes),
    }
}

/// Stan początkowy QuadCast S. Inne modele odpowiadają na zwykłe pytania.
fn read_status(model: &Model) -> Option<[Change; 2]> {
    let Protocol::ReportsOnly { acknowledged, .. } = model.protocol else {
        return None;
    };
    let device = open(model.lights.as_ref()?.paths)?;
    device.send_feature_report(&protocol::STATUS_REQUEST).ok()?;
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
