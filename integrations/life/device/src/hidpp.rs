//! Łącze HID++: które urządzenia Logitech są podłączone i rozmowa z nimi.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use lifengine_core::hidpp::{Answer, Call, WIRED};
use lifengine_core::{Model, VENDOR};
use ngine_core::adapters::UsbInstance;
use ngine_core::hid::HidDevice;

use crate::gadget::{Refused, Talk};
use crate::wheel::HID;
use crate::{interface, ps4};

const TIMEOUT: Duration = Duration::from_millis(700);
/// Odbiorniki LIGHTSPEED, Unifying i Bolt z sześcioma miejscami.
const RECEIVERS: [u16; 12] = [
    0xc539, 0xc53a, 0xc53d, 0xc53f, 0xc541, 0xc543, 0xc545, 0xc547, 0xc54d, // LIGHTSPEED
    0xc52b, 0xc532, // Unifying
    0xc548, // Bolt
];
/// Małe odbiorniki sprzedawane z jednym urządzeniem.
const NANO_RECEIVERS: [u16; 11] = [
    0xc518, 0xc51a, 0xc51b, 0xc521, 0xc525, 0xc526, 0xc52e, 0xc52f, 0xc531, 0xc535, 0xc537,
];
/// Odbiornik zestawu z klawiaturą i myszą.
const COMBO_RECEIVER: u16 = 0xc534;

/// These receivers may need the engine before their paired devices are visible.
pub fn is_receiver(product: u16) -> bool {
    slots(product).is_some()
}

/// Liczba urządzeń za odbiornikiem. Mają numery od jednego.
fn slots(product: u16) -> Option<u8> {
    match product {
        COMBO_RECEIVER => Some(2),
        _ if RECEIVERS.contains(&product) => Some(6),
        _ if NANO_RECEIVERS.contains(&product) => Some(1),
        _ => None,
    }
}
/// Tyle nieodebranych zdarzeń pamiętamy.
const MOST_EVENTS: usize = 64;

/// Jedno gniazdo USB urządzenia Logitech, jeszcze nieotwarte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// Tożsamość urządzenia nadrzędnego łącząca jego kanały HID.
    key: String,
    pub product: u16,
    paths: Vec<String>,
}

impl Port {
    pub fn instance(&self) -> &str {
        &self.key
    }
}

/// Podłączone urządzenia Logitech poza kierownicami, które mają własną obsługę.
/// Niczego nie otwiera.
pub fn ports() -> Vec<Port> {
    group(
        interface::paths(&HID),
        ngine_core::adapters::usb_instance_for_hid,
        &ngine_core::adapters::usb_instances(),
    )
}

/// Jedno urządzenie USB to jedno gniazdo, z tym samym identyfikatorem, który
/// ma na liście huba. Kanał bez urządzenia USB, na przykład wirtualna mysz
/// z G HUB, nie jest osobnym sprzętem.
fn group(
    paths: Vec<String>,
    parent: impl Fn(&str) -> Option<String>,
    usb: &[UsbInstance],
) -> Vec<Port> {
    let usb: Vec<&UsbInstance> = usb
        .iter()
        .filter(|node| node.vid == VENDOR && Model::of(node.pid).is_none())
        .collect();
    let mut found = Vec::new();
    for path in paths {
        let Some(product) = ps4::product(&path).filter(|p| Model::of(*p).is_none()) else {
            continue;
        };
        use lifengine_core::catalog::{Product, Protocol};
        if Product::find(product)
            .is_some_and(|p| !matches!(p.protocol, Protocol::HidPlusPlus | Protocol::Unknown))
        {
            continue;
        }
        let id = parent(&path);
        let node = usb.iter().find(|node| Some(&node.id) == id.as_ref());
        found.push((path, product, node.copied()));
    }
    let mut ports: Vec<Port> = Vec::new();
    for (path, product, node) in &found {
        // Windows nie zawsze poda nadrzędny wpis USB. Pomaga wtedy sąsiedni
        // kanał tego samego interfejsu albo jedyne urządzenie o tym numerze.
        let sibling = || {
            let same = |other: &str| interface_of(other) == interface_of(path);
            let resolved = found.iter().filter(|(other, ..)| same(other));
            resolved.filter_map(|(.., node)| *node).next()
        };
        let only = || {
            let mut twins = usb.iter().filter(|node| node.pid == *product);
            twins.next().filter(|_| twins.next().is_none()).copied()
        };
        let Some(node) = node.or_else(sibling).or_else(only) else {
            continue;
        };
        match ports.iter_mut().find(|port| port.key == node.id) {
            Some(port) => port.paths.push(path.clone()),
            None => ports.push(Port {
                key: node.id.clone(),
                product: node.pid,
                paths: vec![path.clone()],
            }),
        }
    }
    for port in &mut ports {
        port.paths.sort_unstable();
        port.paths.dedup();
    }
    ports.sort_by(|a, b| a.key.cmp(&b.key));
    ports
}

/// Interfejs USB, z którego pochodzi ścieżka HID, wspólny dla jego kanałów.
fn interface_of(path: &str) -> (String, String) {
    let lower = path.to_lowercase();
    let mut parts = lower.split('#').skip(1);
    let device = parts.next().unwrap_or_default();
    let device = device.split("&col").next().unwrap_or_default();
    let instance = parts.next().unwrap_or_default();
    let instance = instance
        .rsplit_once('&')
        .filter(|(_, suffix)| suffix.len() == 4 && suffix.bytes().all(|c| c.is_ascii_hexdigit()))
        .map_or(instance, |(start, _)| start);
    (device.into(), instance.into())
}

/// Otwarte kanały HID++. Krótkie i długie pakiety mają w Windows osobne
/// uchwyty, a odpowiedź może przyjść każdym z nich.
pub struct Channel {
    handles: Vec<HidDevice>,
    /// Pakiety, które przyszły w trakcie czekania na odpowiedź.
    events: RefCell<Vec<Vec<u8>>>,
    /// Kanał, który przyjął już raport o danym numerze.
    routes: RefCell<BTreeMap<u8, usize>>,
    /// Kanał, którym przyszła ostatnia odpowiedź.
    heard: Cell<usize>,
}

impl Channel {
    /// `None`, gdy urządzenie nie ma kanału HID++.
    pub fn open(port: &Port) -> Option<Self> {
        let open = |path: &String| {
            let handle = ngine_core::hid::open_instance_path(path, port.instance()).ok()?;
            let page = handle.get_device_info().ok()?.usage_page();
            // Na tych stronach są kanały HID++. Reszta to zwykłe klawisze i osie.
            matches!(page, 0xff00 | 0xff43).then_some(handle)
        };
        let handles: Vec<HidDevice> = port.paths.iter().filter_map(open).collect();
        (!handles.is_empty()).then(|| Self::new(handles))
    }

    fn new(handles: Vec<HidDevice>) -> Self {
        Self {
            handles,
            events: RefCell::default(),
            routes: RefCell::default(),
            heard: Cell::default(),
        }
    }

    /// Wskazany kanał jest pierwszy, a pozostałe zachowują kolejność.
    fn starting_at(&self, first: usize) -> impl Iterator<Item = (usize, &HidDevice)> {
        let handles = || self.handles.iter().enumerate();
        let others = handles().filter(move |(n, _)| *n != first);
        handles().filter(move |(n, _)| *n == first).chain(others)
    }

    /// Czy któryś kanał przyjął pakiet tej długości. Następny taki pakiet idzie
    /// od razu właściwym kanałem.
    fn send(&self, packet: &[u8]) -> bool {
        let report = packet.first().copied().unwrap_or_default();
        let known = self.routes.borrow().get(&report).copied();
        let mut channels = self.starting_at(known.unwrap_or_default());
        let taken = channels.find(|(_, h)| ngine_core::hid::send(h, packet, false).is_ok());
        let Some((channel, _)) = taken else {
            return false;
        };
        self.routes.borrow_mut().insert(report, channel);
        true
    }

    fn call(&self, call: Call, parameters: &[u8]) -> Result<[u8; 16]> {
        if !self.send(&call.packet(parameters)) {
            bail!(ngine_core::t!("life.error.no_channel"));
        }
        self.wait(call)
    }

    /// Nie każde urządzenie ma kanał na krótkie pakiety.
    fn call_short(&self, call: Call, parameters: &[u8]) -> Result<[u8; 16]> {
        if self.send(&call.short_packet(parameters)) {
            self.wait(call)
        } else {
            self.call(call, parameters)
        }
    }

    fn wait(&self, call: Call) -> Result<[u8; 16]> {
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            let heard = self.heard.get();
            for (channel, handle) in self.starting_at(heard) {
                // Windows zaokrągla czekanie do około 15 ms, a zapis pamięci to
                // setki pytań. Czekamy więc tam, skąd przychodzą odpowiedzi.
                let wait = if channel == heard { 5 } else { 0 };
                let Some(packet) = receive(handle, wait)? else {
                    continue;
                };
                let answer = call.answer(&packet);
                if answer.is_some() {
                    self.heard.set(channel);
                }
                match answer {
                    Some(Answer::Data(data)) => return Ok(data),
                    Some(Answer::Refused(code)) => bail!(Refused(code)),
                    None => self.keep(packet),
                }
            }
        }
        bail!(ngine_core::t!("life.error.timeout"))
    }

    fn keep(&self, packet: Vec<u8>) {
        let mut events = self.events.borrow_mut();
        if events.len() < MOST_EVENTS {
            events.push(packet);
        }
    }

    /// Pakiety, które urządzenie wysłało samo z siebie. Czeka na nie chwilę.
    pub fn events(&self, wait: Duration) -> Result<Vec<Vec<u8>>> {
        let share = wait.as_millis() as i32 / self.handles.len() as i32;
        for handle in &self.handles {
            let mut wait = share.max(1);
            while let Some(packet) = receive(handle, wait)? {
                self.keep(packet);
                wait = 0;
                if self.events.borrow().len() >= MOST_EVENTS {
                    break;
                }
            }
        }
        Ok(self.events.take())
    }
}

fn receive(handle: &HidDevice, wait: i32) -> Result<Option<Vec<u8>>> {
    let mut bytes = [0; 64];
    let count = handle.read_timeout(&mut bytes, wait)?;
    Ok((count > 0).then(|| bytes[..count].to_vec()))
}

/// Rozmowa z jednym urządzeniem, na kablu albo za odbiornikiem.
#[derive(Clone)]
pub struct Line {
    pub channel: Rc<Channel>,
    pub device: u8,
}

impl Line {
    /// Możliwe urządzenia w tym gnieździe. Za odbiornikiem zwykle odpowie jedno.
    pub fn all(port: &Port, channel: &Rc<Channel>) -> Vec<Self> {
        let line = |device| Self {
            channel: channel.clone(),
            device,
        };
        match slots(port.product) {
            Some(count) => (1..=count).map(line).collect(),
            None => vec![line(WIRED)],
        }
    }
}

impl Line {
    fn at(&self, index: u8, function: u8) -> Call {
        Call {
            device: self.device,
            index,
            function,
        }
    }
}

impl Talk for Line {
    fn lighting_paused(&self) -> bool {
        ngine_core::openrgb::external_active()
    }
    fn call(&self, index: u8, function: u8, parameters: &[u8]) -> Result<[u8; 16]> {
        self.channel.call(self.at(index, function), parameters)
    }

    fn call_short(&self, index: u8, function: u8, parameters: &[u8]) -> Result<[u8; 16]> {
        self.channel
            .call_short(self.at(index, function), parameters)
    }

    fn wireless(&self) -> bool {
        self.device != WIRED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receivers_use_device_slots_and_wired_devices_do_not() {
        let channel = Rc::new(Channel::new(Vec::new()));
        let slots = |product| {
            let port = Port {
                key: String::new(),
                product,
                paths: Vec::new(),
            };
            Line::all(&port, &channel)
                .into_iter()
                .map(|line| line.device)
                .collect::<Vec<_>>()
        };
        for pid in RECEIVERS {
            assert_eq!(slots(pid), [1, 2, 3, 4, 5, 6]);
            assert!(Model::of(pid).is_none());
        }
        for pid in NANO_RECEIVERS {
            assert_eq!(slots(pid), [1]);
        }
        assert_eq!(slots(COMBO_RECEIVER), [1, 2]);
        assert_eq!(slots(0xc08b), [WIRED]);
    }

    /// Nagranie kończy test przy każdym dodatkowym pakiecie, więc drugi długi
    /// pakiet nie może już trafić do kanału krótkich.
    #[test]
    fn long_packets_go_straight_to_the_channel_that_took_the_first() {
        use ngine_core::trace::replay::Replay;
        let handle = |talk: &str| {
            let report = format!("[traffic 046D:C08B#1]\n{talk}");
            HidDevice::replay(Replay::from_report(&report, "046D:C08B").unwrap())
        };
        let ask = "> 0.1 11 FF 03 1A +16";
        let answer = "< 0.1 11 FF 03 1A 07 +15";
        let channel = Channel::new(vec![
            handle(&format!("-9 {ask} ! only sent 0 out of 20 bytes")),
            handle(&format!("-8 {ask}\n-7 {answer}\n-6 {ask}\n-5 {answer}")),
        ]);
        let call = Call {
            device: WIRED,
            index: 3,
            function: 1,
        };
        for _ in 0..2 {
            assert_eq!(channel.call(call, &[]).unwrap()[0], 7);
        }
        assert_eq!(channel.heard.get(), 1);
        assert!(channel.handles.iter().all(|handle| handle.left() == 0));
        let order = |first| {
            channel
                .starting_at(first)
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        assert_eq!((order(0), order(1)), (vec![0, 1], vec![1, 0]));
    }

    fn path(device: &str, instance: &str) -> String {
        format!(r"\\?\HID#VID_046D&PID_{device}#{instance}#{{4d1e55b2}}")
    }

    fn usb(pid: u16, id: &str) -> UsbInstance {
        UsbInstance {
            vid: VENDOR,
            pid,
            id: id.into(),
        }
    }

    /// Numer urządzenia, jego identyfikator i liczba kanałów.
    fn shape(ports: &[Port]) -> Vec<(u16, &str, usize)> {
        let ports = ports.iter();
        ports
            .map(|port| (port.product, port.instance(), port.paths.len()))
            .collect()
    }

    #[test]
    fn channels_of_one_device_belong_together() {
        let ports = group(
            vec![
                path("C08B&MI_01&Col01", "8&aaaa&0&0000"),
                path("C08B&MI_01&Col02", "8&aaaa&0&0001"),
                path("C08B&MI_01&Col01", "8&bbbb&0&0000"),
                path("C24F&MI_01&Col01", "8&cccc&0&0000"),
                r"\\?\HID#VID_1038&PID_C08B&MI_01#8&dddd&0&0000#{4d1e55b2}".into(),
            ],
            |path| Some(if path.contains("aaaa") { "a" } else { "b" }.into()),
            &[usb(0xc08b, "a"), usb(0xc08b, "b"), usb(0xc24f, "wheel")],
        );
        // Dwie prawdziwe myszy tego samego modelu to dwa gniazda.
        assert_eq!(shape(&ports), [(0xc08b, "a", 2), (0xc08b, "b", 1)]);
    }

    #[test]
    fn a_channel_without_a_known_parent_joins_its_device() {
        let paths = vec![
            path("C08B&MI_01&Col01", "8&aaaa&0&0000"),
            path("C08B&MI_01&Col02", "8&aaaa&0&0001"),
        ];
        let mouse = [usb(0xc08b, "a")];
        // Nie udało się dla wszystkich kanałów, a potem tylko dla drugiego.
        let ports = group(paths.clone(), |_| None, &mouse);
        assert_eq!(shape(&ports), [(0xc08b, "a", 2)]);
        let second = |path: &str| path.contains("Col01").then(|| "a".to_owned());
        let two = [usb(0xc08b, "a"), usb(0xc08b, "b")];
        assert_eq!(
            shape(&group(paths.clone(), second, &two)),
            [(0xc08b, "a", 2)]
        );
        // Przy dwóch myszach nie zgadujemy, która to. Następny skan spyta znowu.
        assert!(group(paths, |_| None, &two).is_empty());
    }

    #[test]
    fn virtual_and_renumbered_channels_are_not_separate_devices() {
        let paths = vec![
            path("C08B&MI_01&Col01", "8&aaaa&0&0000"),
            path("C231&Col01", "1&2d595ca7&0&0000"),
            path("C232", "1&3a5c1fc2&0&0000"),
            path("4099&MI_02&Col01", "9&bbbb&0&0000"),
        ];
        let parent = |path: &str| {
            let known = [("aaaa", "a"), ("bbbb", "a")];
            let found = known.iter().find(|(part, _)| path.contains(part));
            found.map(|(_, id)| (*id).to_owned())
        };
        let ports = group(paths, parent, &[usb(0xc08b, "a")]);
        assert_eq!(shape(&ports), [(0xc08b, "a", 2)]);
    }
}
