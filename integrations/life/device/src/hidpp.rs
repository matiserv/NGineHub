//! Łącze HID++: które urządzenia Logitech są podłączone i rozmowa z nimi.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use lifengine_core::Model;
use lifengine_core::hidpp::{Answer, Call, WIRED};
use ngine_core::hid::HidDevice;

use crate::gadget::Talk;
use crate::wheel::HID;
use crate::{interface, ps4};

const TIMEOUT: Duration = Duration::from_millis(700);
/// Odbiorniki LIGHTSPEED. Urządzenia za nimi mają numery od jednego.
const RECEIVERS: [u16; 9] = [
    0xc539, 0xc53a, 0xc53d, 0xc53f, 0xc541, 0xc543, 0xc545, 0xc547, 0xc54d,
];
const SLOTS: u8 = 6;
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
    )
}

fn group(paths: Vec<String>, parent: impl Fn(&str) -> Option<String>) -> Vec<Port> {
    let mut ports: Vec<Port> = Vec::new();
    for path in paths {
        let Some(product) = ps4::product(&path).filter(|p| Model::of(*p).is_none()) else {
            continue;
        };
        let key = parent(&path).unwrap_or_else(|| fallback_key(&path));
        match ports
            .iter_mut()
            .find(|port| port.product == product && port.key == key)
        {
            Some(port) => port.paths.push(path),
            None => ports.push(Port {
                key,
                product,
                paths: vec![path],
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

/// W razie braku nadrzędnego wpisu USB rozróżniamy kanały po ścieżce
/// konkretnego HID. Nie wolno przechodzić na dopasowanie według modelu.
fn fallback_key(path: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let lower = path.to_lowercase();
    let mut parts = lower.split('#').skip(1);
    let device = parts.next().unwrap_or_default();
    let device = device.split("&col").next().unwrap_or_default();
    let instance = parts.next().unwrap_or_default();
    let instance = instance
        .rsplit_once('&')
        .filter(|(_, suffix)| suffix.len() == 4 && suffix.bytes().all(|c| c.is_ascii_hexdigit()))
        .map_or(instance, |(start, _)| start);
    let mut hash = DefaultHasher::new();
    (device, instance).hash(&mut hash);
    format!("hid{:016x}", hash.finish())
}

/// Otwarte kanały HID++. Krótkie i długie pakiety mają w Windows osobne
/// uchwyty, a odpowiedź może przyjść każdym z nich.
pub struct Channel {
    handles: Vec<HidDevice>,
    /// Pakiety, które przyszły w trakcie czekania na odpowiedź.
    events: RefCell<Vec<Vec<u8>>>,
}

impl Channel {
    /// `None`, gdy urządzenie nie ma kanału HID++.
    pub fn open(port: &Port) -> Option<Self> {
        let open = |path: &String| {
            let handle = ngine_core::hid::open_path(path).ok()?;
            let page = handle.get_device_info().ok()?.usage_page();
            // Na tych stronach są kanały HID++. Reszta to zwykłe klawisze i osie.
            matches!(page, 0xff00 | 0xff43).then_some(handle)
        };
        let handles: Vec<HidDevice> = port.paths.iter().filter_map(open).collect();
        (!handles.is_empty()).then(|| Self {
            handles,
            events: RefCell::default(),
        })
    }

    fn call(&self, call: Call, parameters: &[u8]) -> Result<[u8; 16]> {
        let packet = call.packet(parameters);
        if !self
            .handles
            .iter()
            .any(|handle| ngine_core::hid::send(handle, &packet, false).is_ok())
        {
            bail!(ngine_core::t!("life.error.no_channel"));
        }
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            for handle in &self.handles {
                let Some(packet) = receive(handle, 5)? else {
                    continue;
                };
                match call.answer(&packet) {
                    Some(Answer::Data(data)) => return Ok(data),
                    Some(Answer::Refused(code)) => {
                        bail!("{}", ngine_core::t!("life.error.rejected"))
                    }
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
        if RECEIVERS.contains(&port.product) {
            (1..=SLOTS).map(line).collect()
        } else {
            vec![line(WIRED)]
        }
    }
}

impl Talk for Line {
    fn call(&self, index: u8, function: u8, parameters: &[u8]) -> Result<[u8; 16]> {
        self.channel.call(
            Call {
                device: self.device,
                index,
                function,
            },
            parameters,
        )
    }

    fn wireless(&self) -> bool {
        self.device != WIRED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lightspeed_receivers_use_device_slots_and_wired_devices_do_not() {
        let channel = Rc::new(Channel {
            handles: Vec::new(),
            events: RefCell::default(),
        });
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
        assert_eq!(slots(0xc543), [1, 2, 3, 4, 5, 6]);
        assert_eq!(slots(0xc08b), [WIRED]);
    }

    #[test]
    fn channels_of_one_device_belong_together() {
        let path = |device: &str, instance: &str| {
            format!(r"\\?\HID#VID_046D&PID_{device}#{instance}#{{4d1e55b2}}")
        };
        let ports = group(
            vec![
                path("C08B&MI_01&Col01", "8&aaaa&0&0000"),
                path("C08B&MI_01&Col02", "8&aaaa&0&0001"),
                path("C08B&MI_01&Col01", "8&bbbb&0&0000"),
                path("C24F&MI_01&Col01", "8&cccc&0&0000"),
                r"\\?\HID#VID_1038&PID_C08B&MI_01#8&dddd&0&0000#{4d1e55b2}".into(),
            ],
            |_| None,
        );
        let mut shape: Vec<_> = ports.iter().map(|p| (p.product, p.paths.len())).collect();
        shape.sort_unstable();
        assert_eq!(shape, [(0xc08b, 1), (0xc08b, 2)]);
        assert_ne!(ports[0].instance(), ports[1].instance());
    }
}
