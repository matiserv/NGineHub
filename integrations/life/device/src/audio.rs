//! Raporty starszego G930 oraz ASTRO A50 Gen 5. A50 X ma inny protokół.
//! Zob. docs/logitech-coverage.md.
use lifengine_core::VENDOR;
use ngine_core::{
    device::{Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::{self, Collection, HidDevice},
    t,
};
use std::sync::Mutex;

const G930: u16 = 0x0a1f;
const A50: u16 = 0x0b1c;
const BANDS: [u16; 10] = [20, 50, 125, 250, 500, 1000, 2500, 5000, 10000, 20000];
type Packet = [u8; 64];

/// Jeden rozmówca dla panelu, odczytów baterii i balansu.
static BUS: Mutex<()> = Mutex::new(());
pub struct Headset {
    collection: Collection,
    instance: String,
}

impl Headset {
    pub fn new(pid: u16, instance: String) -> Option<Self> {
        let (interface, usage_page, usage) = match pid {
            G930 => (None, 0xff00, 1),
            A50 => (Some(8), 0xff32, 0x74),
            _ => return None,
        };
        Some(Self {
            collection: Collection {
                vid: VENDOR,
                pid,
                interface,
                usage_page,
                usage,
            },
            instance,
        })
    }
    fn talk<R>(&self, action: impl FnOnce(&mut dyn Port) -> Result<R, Error>) -> Result<R, Error> {
        let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if crate::system::hub_running() || self.instance.is_empty() {
            return Err(Error::Unavailable);
        }
        action(&mut self.collection.open(&self.instance)?)
    }
    pub fn battery(&self) -> Result<Settings, Error> {
        self.talk(|port| battery(port, self.collection.pid))
    }
    pub fn chatmix_reader(&self) -> Option<ngine_core::device::balance::Reader> {
        let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if self.collection.pid != A50 || crate::system::hub_running() || self.instance.is_empty() {
            return None;
        }
        let mut port = self.collection.open(&self.instance).ok()?;
        let instance = self.instance.clone();
        Some(Box::new(move || {
            let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
            if crate::system::hub_running() || hid::lent::is_leaving(&instance) {
                return None;
            }
            balance(query(&mut port, 10).ok()?[6]).ok()
        }))
    }
    pub fn chatmix(&self) -> Result<i16, Error> {
        if self.collection.pid != A50 {
            return Err(Error::OtherModel);
        }
        self.talk(|port| balance(query(port, 10)?[6]))
    }
}

trait Port {
    fn write_packet(&mut self, data: &Packet) -> Result<(), Error>;
    fn receive(&mut self, feature: bool) -> Result<Vec<u8>, Error>;
    fn wait(&self) {}
}
impl Port for HidDevice {
    fn write_packet(&mut self, data: &Packet) -> Result<(), Error> {
        hid::send(self, data, data[0] == 0xff).map_err(|_| Error::Unavailable)
    }
    fn receive(&mut self, feature: bool) -> Result<Vec<u8>, Error> {
        let mut raw = vec![0; 64];
        let n = if feature {
            raw[0] = 0xff;
            self.get_feature_report(&mut raw)
        } else {
            self.read_timeout(&mut raw, 120)
        }
        .map_err(|_| Error::Unavailable)?;
        if n == 0 {
            return Err(Error::Unavailable);
        }
        raw.truncate(n);
        Ok(raw)
    }
    fn wait(&self) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn astro(command: u8, handle: u8, data: &[u8]) -> Packet {
    let mut packet = [0; 64];
    packet[..6].copy_from_slice(&[2, 12, 3 + data.len() as u8, 0, command, handle]);
    packet[6..6 + data.len()].copy_from_slice(data);
    packet
}

fn query(port: &mut dyn Port, command: u8) -> Result<Vec<u8>, Error> {
    port.write_packet(&astro(command, 12, &[]))?;
    for _ in 0..8 {
        let r = port.receive(false)?;
        if let [2, 12, len, 0, id, 0 | 12, ..] = r.as_slice()
            && *id == command
        {
            let end = usize::from(*len) + 3;
            let need = if command == 10 { 7 } else { 9 };
            if end < need || end > r.len() {
                return Err(Error::UnexpectedReply);
            }
            return Ok(r);
        }
    }
    Err(Error::UnexpectedReply)
}
fn balance(raw: u8) -> Result<i16, Error> {
    if raw > 12 {
        return Err(Error::UnexpectedReply);
    }
    Ok((6 - i16::from(raw)) * 100 / 6)
}

fn battery(port: &mut dyn Port, pid: u16) -> Result<Settings, Error> {
    let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
    let pct = if pid == G930 {
        let mut request = [0; 64];
        request[..11].copy_from_slice(&[255, 9, 0, 253, 244, 16, 5, 177, 191, 160, 4]);
        port.write_packet(&request)?;
        for _ in 0..2 {
            port.receive(true)?;
            port.wait();
        }
        let data = port.receive(true)?;
        let raw = *data.get(13).ok_or(Error::UnexpectedReply)?;
        if data[0] != 255 || !(44..=91).contains(&raw) {
            return Err(Error::UnexpectedReply);
        }
        (u16::from(raw - 44) * 100 / 47) as u8
    } else {
        let reply = query(port, 6)?;
        s.charging = Some(reply[8] != 0);
        reply[6]
    };
    if pct > 100 {
        return Err(Error::UnexpectedReply);
    }
    s.battery_percent = Some(pct);
    Ok(s)
}

fn level(n: u32, max: u32) -> Input {
    Input::range(n, 0..=max, 1, Unit::Level)
}
fn read(port: &mut dyn Port, pid: u16) -> Result<Settings, Error> {
    let mut s = battery(port, pid)?;
    s.not_reported.push(Setting::Sidetone);
    if pid == G930 {
        s.notice = Some(t!("life.g930"));
        return Ok(s.with(Setting::Sidetone, level(0, 128)));
    }
    let volume = query(port, 8)?[8];
    if let Ok(position) = query(port, 10).and_then(|r| balance(r[6])) {
        s.details
            .push((Setting::GameChatBalance.label(), format!("{position:+}%")));
    }
    if volume > 21 {
        return Err(Error::UnexpectedReply);
    }
    s = s
        .with(Setting::Volume, level(volume.into(), 21))
        .with(Setting::Sidetone, level(0, 6))
        .with(Setting::MicrophoneGate, level(0, 2))
        .with(Setting::TransmitterLight, Input::Toggle(false));
    s.not_reported
        .extend([Setting::MicrophoneGate, Setting::TransmitterLight]);
    for hz in BANDS {
        let key = Setting::EqualiserBand(hz);
        s = s.with(
            key,
            Input::range(12, 0..=24, 1, Unit::HalfDecibels { zero: 12 }),
        );
        s.not_reported.push(key);
    }
    s.notice = Some(t!("life.a50"));
    Ok(s)
}

fn plan(pid: u16, before: &Settings, after: &Settings) -> Result<Vec<Packet>, Error> {
    let value = |key, max| {
        after
            .number(key)
            .filter(|n| *n <= max)
            .map(|n| n as u8)
            .ok_or(Error::UnexpectedReply)
    };
    let mut packets = Vec::new();
    let mut eq = false;
    for key in after.changed_from(before) {
        let packet = match (pid, key) {
            (G930, Setting::Sidetone) => {
                let mut data = [0; 64];
                data[..11].copy_from_slice(&[255, 10, 0, 255, 244, 16, 5, 218, 143, 242, 1]);
                data[11] = value(key, 128)?;
                data
            }
            (A50, Setting::Sidetone) => astro(9, 28, &[1, 255, value(key, 6)?]),
            (A50, Setting::Volume) => astro(8, 27, &[255, value(key, 21)?]),
            (A50, Setting::MicrophoneGate) => {
                astro(20, 45, &[[0, 1, 4][usize::from(value(key, 2)?)]])
            }
            (A50, Setting::TransmitterLight) => astro(
                15,
                28,
                &[u8::from(after.is_on(key).ok_or(Error::UnexpectedReply)?) * 100],
            ),
            (A50, Setting::EqualiserBand(hz)) if BANDS.contains(&hz) => {
                eq = true;
                continue;
            }
            _ => return Err(Error::OtherModel),
        };
        packets.push(packet);
    }
    if eq {
        let mut data = vec![1, 3, 0];
        for hz in BANDS {
            data.extend(hz.to_be_bytes());
            data.extend([32, 0, 10 * value(Setting::EqualiserBand(hz), 24)?]);
        }
        packets.push(astro(13, 44, &data));
    }
    Ok(packets)
}

impl Connection for Headset {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port| read(port, self.collection.pid))
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let packets = plan(self.collection.pid, before, after)?;
        self.talk(|port| {
            let volume = before.number(Setting::Volume) != after.number(Setting::Volume);
            if volume && Some(u32::from(query(port, 8)?[8])) != before.number(Setting::Volume) {
                return Err(Error::ChangedMeanwhile);
            }
            for packet in &packets {
                port.write_packet(packet)?;
            }
            if volume && Some(u32::from(query(port, 8)?[8])) != after.number(Setting::Volume) {
                return Err(Error::NotConfirmed);
            }
            Ok(after.clone())
        })
    }
}

#[cfg(test)]
mod tests;
