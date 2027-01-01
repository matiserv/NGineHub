//! Apex replies carry no bank number. The SteelNGine keyboard worker owns
//! the only read loop and services one whole scan between other commands.
use super::SENSORS;
use ngine_core::adapters::UsbInstance;
use ngine_core::analog::{Keys, Mapping, Reader, Sample, Source};
use ngine_core::device::Error;
use ngine_core::{hid, ipc, t};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const CHANNEL: &str = "SteelNGine.Apex.Sensors.v1";
pub const FRAME: Duration = Duration::from_millis(32);

fn model(vid: u16, pid: u16) -> bool {
    vid == 0x1038 && matches!(pid, 0x1610 | 0x1614 | 0x1640)
}

pub fn compatible(vid: u16, pid: u16, page: u16, usage: u16, caps: &hid::Shape) -> bool {
    model(vid, pid)
        && (page, usage) == (0xffc0, 1)
        && (caps.input, caps.output, caps.feature) == (65, 65, 643)
        && caps.reports.iter().all(|&(_, id)| id == 0)
}

fn keys() -> &'static [u8] {
    static USAGES: OnceLock<Vec<u8>> = OnceLock::new();
    USAGES.get_or_init(|| SENSORS.into_iter().filter(|&key| key <= 0xe7).collect())
}

pub fn source(usb: &UsbInstance) -> Option<(String, Arc<dyn Source>)> {
    if !model(usb.vid, usb.pid) || usb.id.is_empty() {
        return None;
    }
    Some((usb.id.clone(), Arc::new(Apex(usb.id.clone(), usb.pid))))
}

struct Apex(String, u16);

impl Source for Apex {
    fn keys(&self) -> &[u8] {
        keys()
    }

    fn note(&self) -> Option<&'static str> {
        Some(t!("analog.apex"))
    }

    fn open(&self, selected: Keys) -> Result<Box<dyn Reader>, Error> {
        let (mut tx, mut rx) = ipc::connect_to(CHANNEL).map_err(|_| Error::Unavailable)?;
        tx.send(&(&self.0, self.1, selected))
            .map_err(|_| Error::Unavailable)?;
        rx.recv::<Result<(), Error>>()
            .ok()
            .flatten()
            .ok_or(Error::Unavailable)??;
        Ok(Box::new(Client(tx, rx)))
    }
}

struct Client(ipc::Sender, ipc::Receiver);

impl Reader for Client {
    fn read(&mut self) -> Result<Option<Sample>, Error> {
        let start = Instant::now();
        self.0.send(&()).map_err(|_| Error::Unavailable)?;
        let result = self
            .1
            .recv::<Result<Option<Sample>, Error>>()
            .ok()
            .flatten()
            .ok_or(Error::Unavailable)??;
        // A pending IPC reply cannot make an old sample look new after a stall.
        Ok(result.filter(|_| start.elapsed() <= FRAME))
    }
}

type Request = [u8; 65];
type Reply = [u8; 64];

fn query(command: u8, arg: u8) -> Request {
    let mut report = [0; 65];
    report[1..3].copy_from_slice(&[command, arg]);
    report
}

struct Key {
    id: u8,
    slot: usize,
    sensor: usize,
    min: u16,
    max: u16,
}

impl Key {
    fn level(&self, value: u16) -> u16 {
        let travel = u32::from(value.clamp(self.min, self.max) - self.min);
        let full = u32::from(self.max - self.min);
        ((travel * 65535 + full / 2) / full) as u16
    }
}

/// Session local to one opened keyboard. No profile writes, diagnostics
/// toggles or recalibration. Only the requested switches leave this worker.
pub struct Sensors {
    selected: Vec<Key>,
    refreshed: Instant,
}

impl Sensors {
    pub fn open(
        selected: Keys,
        mut exchange: impl FnMut(&Request) -> Result<Reply, Error>,
    ) -> Result<Self, Error> {
        if !(Mapping {
            keys: selected,
            ..Mapping::default()
        })
        .supported(keys())
        {
            return Err(Error::OtherModel);
        }
        let firmware = exchange(&query(0x90, 0))?;
        if &firmware[..6] != b"4.16.8" || firmware[6..].iter().any(|&b| b != 0) {
            return Err(Error::OtherModel);
        }
        let mut sensors = Self {
            selected: selected
                .into_iter()
                .enumerate()
                .filter(|(_, key)| *key != 0)
                .map(|(slot, id)| Key {
                    slot,
                    id,
                    sensor: SENSORS.iter().position(|&k| k == id).unwrap(),
                    min: 0,
                    max: 0,
                })
                .collect(),
            refreshed: Instant::now(),
        };
        sensors.refresh(&mut exchange)?;
        Ok(sensors)
    }

    fn refresh(
        &mut self,
        exchange: &mut impl FnMut(&Request) -> Result<Reply, Error>,
    ) -> Result<(), Error> {
        let mut request = query(0xda, self.selected.len() as u8);
        for (i, key) in self.selected.iter().enumerate() {
            request[3 + i * 5] = key.id;
        }
        let response = exchange(&request)?;
        for (key, record) in self.selected.iter_mut().zip(response.as_chunks::<5>().0) {
            let max = u16::from_le_bytes([record[1], record[2]]);
            let min = u16::from_le_bytes([record[3], record[4]]);
            if record[0] != key.id || min >= max {
                return Err(Error::UnexpectedReply);
            }
            key.min = min;
            key.max = max;
        }
        self.refreshed = Instant::now();
        Ok(())
    }

    pub fn scan(
        &mut self,
        mut exchange: impl FnMut(&Request) -> Result<Reply, Error>,
    ) -> Result<Sample, Error> {
        if self.refreshed.elapsed() >= Duration::from_secs(2) {
            self.refresh(&mut exchange)?;
        }
        let mut sample = [0; 10];
        for bank in 0..5 {
            let data = exchange(&query(0xd7, bank + 1))?;
            if data[56..].iter().any(|&b| b != 0) || data[..56].iter().all(|&b| b == 0) {
                return Err(Error::UnexpectedReply);
            }
            // The first fourteen little-endian words are raw sensor data.
            // Use the second (filtered) set, normalized against its extrema.
            for key in &self.selected {
                if key.sensor / 14 == usize::from(bank) {
                    let i = 28 + key.sensor % 14 * 2;
                    sample[key.slot] = key.level(u16::from_le_bytes([data[i], data[i + 1]]));
                }
            }
        }
        Ok(sample)
    }
}

#[cfg(test)]
mod tests;
