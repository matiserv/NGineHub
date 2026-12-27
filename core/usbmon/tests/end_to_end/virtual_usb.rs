//! Urządzenie USB złożone z samego programu. Moduł `vhci-hcd` widzi po drugiej
//! stronie gniazda zwykły sprzęt i wystawia go reszcie jądra, więc `usbhid`,
//! `hidraw` i usbmon działają tu tak jak z prawdziwą myszą.
//!
//! Protokół: <https://docs.kernel.org/usb/usbip_protocol.html>. Narzędzia
//! `usbip` nie są potrzebne.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const CONTROLLER: &str = "/sys/devices/platform/vhci_hcd.0";
const HIGH_SPEED: u32 = 3;
pub const SERIAL: &str = "SECRET-SERIAL-123";
/// Ruch myszy, którego w nagraniu ma nie być.
pub const MOVEMENT: [u8; 5] = [0, 0xc3, 0x5a, 0xc3, 0x5a];
/// Lewy Shift. Trafia też do konsoli tego Linuksa, więc niczego nie pisze.
pub const KEY: [u8; 8] = [2, 2, 0, 0, 0, 0, 0, 0];

pub const KEYBOARD: u8 = 0;
pub const MOUSE: u8 = 1;
pub const VENDOR: u8 = 2;
pub const MIXED: u8 = 3;

/// Interfejs: podklasa, protokół, opis raportów, endpointy.
type Part = (u8, u8, &'static [u8], &'static [u8]);

const COMPOSITE: &[Part] = &[
    (1, 1, BOOT_KEYBOARD, &[0x81]),
    (1, 2, MOUSE_WITH_FEATURE, &[0x82]),
    (0, 0, VENDOR_ONLY, &[0x83, 0x04]),
    (0, 0, SHARED_ENDPOINT, &[0x85]),
];

const BOOT_KEYBOARD: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x06, 0x75, 0x08,
    0x15, 0x00, 0x25, 0x65, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00, 0xc0,
];

/// Mysz z raportem ustawień producenta w swojej kolekcji.
const MOUSE_WITH_FEATURE: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x08,
    0x15, 0x00, 0x25, 0x01, 0x95, 0x08, 0x75, 0x01, 0x81, 0x02, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31,
    0x16, 0x01, 0x80, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x02, 0x81, 0x06, 0xc0, 0x06, 0x00, 0xff,
    0x09, 0x02, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 0x5a, 0xb1, 0x02, 0xc0,
];

/// Kanał producenta: 32 bajty w obie strony, bez numeru raportu.
const VENDOR_ONLY: &[u8] = &[
    0x06, 0x60, 0xff, 0x09, 0x61, 0xa1, 0x01, 0x09, 0x62, 0x15, 0x00, 0x26, 0xff, 0x00, 0x95, 0x20,
    0x75, 0x08, 0x81, 0x02, 0x09, 0x63, 0x95, 0x20, 0x91, 0x02, 0xc0,
];

/// Klawisze pod numerem 2, a rozmowa producenta pod numerem 0x10.
const SHARED_ENDPOINT: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 0x02, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00,
    0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x19, 0x00, 0x29, 0xa4, 0x26, 0xa4, 0x00, 0x75,
    0x08, 0x95, 0x06, 0x81, 0x00, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x10, 0x75,
    0x08, 0x95, 0x06, 0x15, 0x00, 0x26, 0xff, 0x00, 0x09, 0x01, 0x81, 0x00, 0x09, 0x01, 0x91, 0x00,
    0xc0,
];

#[derive(Clone, Copy)]
pub enum Shape {
    Composite,
    /// Sam opis, bez interfejsów. Służy do zużywania adresów.
    Empty,
}

struct State {
    socket: UnixStream,
    /// Odczyty, na które urządzenie jeszcze nie odpowiedziało.
    waiting: HashMap<u8, VecDeque<u32>>,
    ready: HashMap<u8, VecDeque<Vec<u8>>>,
    /// Endpoint, który odpowiada natychmiast i bez końca.
    flood: Option<u8>,
    sent: u64,
}

pub struct Virtual {
    /// Port kontrolera, od zera.
    index: u32,
    state: Arc<Mutex<State>>,
    server: Option<JoinHandle<()>>,
}

/// Jak w wielu prawdziwych protokołach: początek polecenia wraca bez zmian,
/// a reszta to wynik. Tu są to odwrócone bity.
pub fn answer(command: &[u8]) -> Vec<u8> {
    let changed = |(at, byte): (usize, &u8)| if at < 4 { *byte } else { !byte };
    command.iter().enumerate().map(changed).collect()
}

/// Numer magistrali wirtualnego kontrolera USB 2.0.
pub fn bus() -> u16 {
    let entries = fs::read_dir(CONTROLLER).expect("moduł vhci-hcd nie działa");
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let bus: u16 = entry
                .file_name()
                .to_str()?
                .strip_prefix("usb")?
                .parse()
                .ok()?;
            let speed = fs::read_to_string(entry.path().join("speed")).ok()?;
            (speed.trim() == "480").then_some(bus)
        })
        .next()
        .expect("brak magistrali USB 2.0")
}

pub fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < until, "nie doczekano się: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Virtual {
    pub fn plug(index: u32, model: (u16, u16), shape: Shape) -> Self {
        let (kernel, own) = UnixStream::pair().unwrap();
        let state = Arc::new(Mutex::new(State {
            socket: own.try_clone().unwrap(),
            waiting: HashMap::new(),
            ready: HashMap::new(),
            flood: None,
            sent: 0,
        }));
        let shared = state.clone();
        let server = std::thread::spawn(move || {
            // Koniec połączenia po odłączeniu to zwykły koniec pracy.
            let _ = serve(own, &shared, model, shape);
        });
        let line = format!("{index} {} {} {HIGH_SPEED}", kernel.as_raw_fd(), index + 1);
        // Po poprzednim urządzeniu port zwalnia się z małym opóźnieniem.
        wait_for("wolny port kontrolera", || {
            fs::write(Path::new(CONTROLLER).join("attach"), &line).ok()
        });
        Self {
            index,
            state,
            server: Some(server),
        }
    }

    /// Nazwa gniazda w sysfs.
    pub fn port(&self) -> String {
        format!("{}-{}", bus(), self.index + 1)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Raport od urządzenia, np. ruch myszy.
    pub fn send(&self, endpoint: u8, data: &[u8]) {
        let mut state = self.state();
        state
            .ready
            .entry(endpoint)
            .or_default()
            .push_back(data.into());
        state.flush(endpoint).unwrap();
    }

    pub fn flood(&self, endpoint: Option<u8>) {
        let mut state = self.state();
        state.flood = endpoint;
        if let Some(endpoint) = endpoint {
            state.flush(endpoint).unwrap();
        }
    }

    /// Ile raportów wejściowych wysłało urządzenie.
    pub fn sent(&self) -> u64 {
        self.state().sent
    }

    /// Węzeł `/dev/hidrawN` danego interfejsu.
    pub fn hidraw(&self, interface: u8) -> PathBuf {
        let folder = format!("/sys/bus/usb/devices/{0}/{0}:1.{interface}", self.port());
        wait_for("węzeł hidraw", || {
            let inside = |path: PathBuf| fs::read_dir(path).ok();
            let node = inside(folder.clone().into())?
                .filter_map(|entry| Some(entry.ok()?.path().join("hidraw")))
                .find_map(inside)?
                .find_map(|entry| Some(entry.ok()?.file_name()))?;
            let node = Path::new("/dev").join(node);
            node.exists().then_some(node)
        })
    }
}

impl Drop for Virtual {
    fn drop(&mut self) {
        let detach = Path::new(CONTROLLER).join("detach");
        let _ = fs::write(detach, self.index.to_string());
        let _ = self.state.lock().map(|state| {
            let _ = state.socket.shutdown(std::net::Shutdown::Both);
        });
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
        let folder = Path::new("/sys/bus/usb/devices").join(self.port());
        let until = Instant::now() + Duration::from_secs(5);
        while folder.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl State {
    fn answer(&mut self, number: u32, status: i32, length: usize, data: &[u8]) -> io::Result<()> {
        const RETURN: u32 = 3;
        let mut reply = Vec::with_capacity(48 + data.len());
        for field in [RETURN, number, 0, 0, 0, status as u32, length as u32] {
            reply.extend(field.to_be_bytes());
        }
        reply.resize(48, 0);
        reply.extend(data);
        self.socket.write_all(&reply)
    }

    fn flush(&mut self, endpoint: u8) -> io::Result<()> {
        loop {
            if self.waiting.get(&endpoint).is_none_or(VecDeque::is_empty) {
                return Ok(());
            }
            let data = match self.ready.get_mut(&endpoint).and_then(VecDeque::pop_front) {
                Some(data) => data,
                None if self.flood == Some(endpoint) => {
                    let mut data = vec![0xf1; 32];
                    data[..8].copy_from_slice(&self.sent.to_le_bytes());
                    data
                }
                None => return Ok(()),
            };
            let waiting = self.waiting.get_mut(&endpoint);
            let number = waiting.and_then(VecDeque::pop_front).expect("sprawdzone");
            self.sent += 1;
            self.answer(number, 0, data.len(), &data)?;
        }
    }
}

fn serve(
    mut socket: UnixStream,
    state: &Mutex<State>,
    model: (u16, u16),
    shape: Shape,
) -> io::Result<()> {
    const SUBMIT: u32 = 1;
    const UNLINK: u32 = 2;
    const UNLINKED: u32 = 4;
    const RESET: i32 = -104;
    const STALL: i32 = -32;
    loop {
        let mut head = [0; 48];
        socket.read_exact(&mut head)?;
        let field = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
        let (command, number, incoming) = (field(0), field(4), field(12) == 1);
        let endpoint = field(16) as u8 | if incoming { 0x80 } else { 0 };
        if command == UNLINK {
            let mut state = state.lock().unwrap();
            let target = field(20);
            let mut found = false;
            for waiting in state.waiting.values_mut() {
                let before = waiting.len();
                waiting.retain(|&number| number != target);
                found |= waiting.len() != before;
            }
            let mut reply = Vec::new();
            let status = if found { RESET } else { 0 };
            for value in [UNLINKED, number, 0, 0, 0, status as u32] {
                reply.extend(value.to_be_bytes());
            }
            reply.resize(48, 0);
            state.socket.write_all(&reply)?;
            continue;
        }
        assert_eq!(command, SUBMIT);
        let length = field(24) as usize;
        let mut data = vec![0; if incoming { 0 } else { length }];
        socket.read_exact(&mut data)?;
        let mut state = state.lock().unwrap();
        if endpoint & 0x7f == 0 {
            let setup: [u8; 8] = head[40..48].try_into().unwrap();
            match control(setup, &data, model, shape, &mut state) {
                Some(mut reply) => {
                    reply.truncate(length);
                    let length = if incoming { reply.len() } else { length };
                    state.answer(number, 0, length, &reply)?;
                }
                None => state.answer(number, STALL, 0, &[])?,
            }
            // Zdarzenia wywołane poleceniem idą po jego potwierdzeniu.
            for endpoint in [0x81, 0x82, 0x83, 0x85] {
                state.flush(endpoint)?;
            }
        } else if incoming {
            state.waiting.entry(endpoint).or_default().push_back(number);
            state.flush(endpoint)?;
        } else {
            state.answer(number, 0, length, &[])?;
            let reply = answer(&data);
            state.ready.entry(0x83).or_default().push_back(reply);
            state.flush(0x83)?;
        }
    }
}

fn control(
    setup: [u8; 8],
    data: &[u8],
    model: (u16, u16),
    shape: Shape,
    state: &mut State,
) -> Option<Vec<u8>> {
    let [kind, request, low, high, index, ..] = setup;
    let parts = match shape {
        Shape::Composite => COMPOSITE,
        Shape::Empty => &[],
    };
    match (kind, request, high) {
        (0x80, 6, 1) => Some(device_descriptor(model)),
        (0x80, 6, 2) => Some(configuration(parts)),
        (0x80, 6, 3) => Some(match low {
            0 => vec![4, 3, 9, 4],
            1 => text("NGineHub test"),
            2 => text("Virtual device"),
            _ => text(SERIAL),
        }),
        (0x81, 6, 0x22) => parts.get(usize::from(index)).map(|part| part.2.to_vec()),
        // Raport ustawień producenta w interfejsie myszy.
        (0xa1, 1, 3) if index == MOUSE => Some((0..90).map(|n| n ^ 0x55).collect()),
        // Polecenie dla kanału, który dzieli endpoint z klawiaturą. Użytkownik
        // naciska klawisz, zanim urządzenie zdąży odpowiedzieć.
        (0x21, 9, 2) if index == MIXED && data.first() == Some(&0x10) => {
            let ready = state.ready.entry(0x85).or_default();
            ready.push_back(KEY.to_vec());
            ready.push_back(answer(data));
            ready.push_back(vec![2, 0, 0, 0, 0, 0, 0, 0]);
            Some(Vec::new())
        }
        (0x80, 0, _) => Some(vec![0, 0]),
        (kind, ..) if kind & 0x80 == 0 => Some(Vec::new()),
        _ => None,
    }
}

fn device_descriptor(model: (u16, u16)) -> Vec<u8> {
    let mut data = vec![18, 1, 0, 2, 0, 0, 0, 64];
    data.extend(model.0.to_le_bytes());
    data.extend(model.1.to_le_bytes());
    data.extend([2, 1, 1, 2, 3, 1]);
    data
}

fn configuration(parts: &[Part]) -> Vec<u8> {
    let mut data = vec![9, 2, 0, 0, parts.len() as u8, 1, 0, 0xa0, 50];
    for (number, (subclass, protocol, reports, ends)) in parts.iter().enumerate() {
        let count = ends.len() as u8;
        data.extend([9, 4, number as u8, 0, count, 3, *subclass, *protocol, 0]);
        let length = (reports.len() as u16).to_le_bytes();
        data.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, length[0], length[1]]);
        for end in *ends {
            // Odpytywanie co mikroramkę: najszybciej, jak pozwala USB 2.0.
            data.extend([7, 5, *end, 3, 64, 0, 1]);
        }
    }
    let total = (data.len() as u16).to_le_bytes();
    data[2..4].copy_from_slice(&total);
    data
}

fn text(value: &str) -> Vec<u8> {
    let units: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [&[units.len() as u8 + 2, 3], &units[..]].concat()
}
