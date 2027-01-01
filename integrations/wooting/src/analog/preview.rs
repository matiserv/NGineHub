//! The separate analogue endpoint only pushes input reports. Reading it never
//! needs a firmware command, profile edit or exclusive RGB ownership.
use super::{BAD, matrix};
use ngine_core::{
    adapters::UsbInstance,
    analog::{Keys, Reader, Sample, Source},
    device::{Error, KeyTravel},
    hid::{self, HidDevice},
};

#[derive(Clone, Copy)]
enum Sensor {
    Physical(u8),
    Usage(u16),
}

impl Sensor {
    fn raw(&self, report: &[u8]) -> Result<(u32, u32), Error> {
        let (raw, scale) = match *self {
            Self::Physical(address) if report.len() == 64 => {
                let values = report
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|b| b[0] == address)
                    .map(|b| u32::from(b[3]) * 4 + u32::from(b[2] >> 6));
                (values.max().unwrap_or(0), 1023)
            }
            Self::Usage(key) if report.len() == 48 => {
                let values = report
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|b| u16::from_be_bytes([b[0], b[1]]) == key)
                    .map(|b| u32::from(b[2]));
                (values.max().unwrap_or(0), 255)
            }
            _ => return Err(BAD),
        };
        Ok((raw, scale))
    }

    fn sample(&self, report: &[u8]) -> Result<u8, Error> {
        let (raw, scale) = self.raw(report)?;
        Ok(((raw * 100 + scale / 2) / scale) as u8)
    }
}

struct Stream {
    device: HidDevice,
    sensor: Sensor,
}

impl KeyTravel for Stream {
    fn percent(&mut self) -> Result<Option<u8>, Error> {
        latest(&self.device, 16, |bytes| self.sensor.sample(bytes))
    }
}

pub(crate) fn open(usb: &UsbInstance, key: u16) -> Result<Box<dyn KeyTravel>, Error> {
    let address = *matrix(usb.pid)?.get(&key).ok_or(Error::OtherModel)?;
    let (device, physical) = endpoint(usb)?;
    let sensor = if physical {
        Sensor::Physical(address as u8)
    } else {
        Sensor::Usage(key)
    };
    Ok(Box::new(Stream { device, sensor }))
}

fn endpoint(usb: &UsbInstance) -> Result<(HidDevice, bool), Error> {
    let list = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
    for page in [0xff53, 0xff54] {
        let mut hits = list.iter().filter(|info| info.usage_page() == page);
        let Some(info) = hits.next() else { continue };
        if hits.next().is_some() {
            return Err(Error::Ambiguous);
        }
        let path = info.path().to_str().map_err(|_| BAD)?;
        let device = hid::open_instance_path(path, &usb.id).map_err(|_| Error::Unavailable)?;
        return Ok((device, page == 0xff53));
    }
    Err(Error::Unavailable)
}

// Read and drain once per frame, even when ten keys are mapped. Only the
// requested sensors are decoded. Reject incomplete packets, not partial axes.
fn latest<T>(
    device: &HidDevice,
    wait: i32,
    decode: impl Fn(&[u8]) -> Result<T, Error>,
) -> Result<Option<T>, Error> {
    let mut sample = None;
    for n in 0..64 {
        let mut report = [0; 65];
        let size = device
            .read_key_travel(&mut report, if n == 0 { wait } else { 0 })
            .map_err(|_| Error::Unavailable)?;
        if size == 0 {
            break;
        }
        sample = Some(decode(&report[..size])?);
    }
    Ok(sample)
}

struct Board {
    usb: UsbInstance,
    keys: Vec<u8>,
}

pub(crate) fn source(usb: &UsbInstance) -> Option<std::sync::Arc<dyn Source>> {
    if usb.vid != 0x31e3 {
        return None;
    }
    let keys = matrix(usb.pid)
        .ok()?
        .into_keys()
        .filter_map(|k| u8::try_from(k).ok())
        .filter(|&k| (4..=0xe7).contains(&k))
        .collect();
    Some(std::sync::Arc::new(Board {
        usb: usb.clone(),
        keys,
    }))
}

impl Source for Board {
    fn keys(&self) -> &[u8] {
        &self.keys
    }

    fn open(&self, keys: Keys) -> Result<Box<dyn Reader>, Error> {
        if super::super::keyboard::blocked() {
            return Err(Error::Unavailable);
        }
        let addresses = matrix(self.usb.pid)?;
        let (device, physical) = endpoint(&self.usb)?;
        let mut sensors = [None; 10];
        for (sensor, key) in sensors.iter_mut().zip(keys) {
            if key == 0 {
                continue;
            }
            let code = u16::from(key);
            let address = *addresses.get(&code).ok_or(Error::OtherModel)?;
            *sensor = Some(if physical {
                Sensor::Physical(address as u8)
            } else {
                Sensor::Usage(code)
            });
        }
        Ok(Box::new(Continuous { device, sensors }))
    }
}

struct Continuous {
    device: HidDevice,
    sensors: [Option<Sensor>; 10],
}

fn decode(sensors: &[Option<Sensor>; 10], report: &[u8]) -> Result<Sample, Error> {
    let mut sample = [0; 10];
    for (out, sensor) in sample.iter_mut().zip(sensors) {
        if let Some(sensor) = sensor {
            let (raw, scale) = sensor.raw(report)?;
            *out = ((raw * 65535 + scale / 2) / scale) as u16;
        }
    }
    Ok(sample)
}

impl Reader for Continuous {
    fn read(&mut self) -> Result<Option<Sample>, Error> {
        latest(&self.device, 4, |bytes| decode(&self.sensors, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_axes_use_one_physical_or_logical_report_and_clear_missing_keys() {
        let mut sensors = [None; 10];
        sensors[0] = Some(Sensor::Physical(0x21));
        sensors[3] = Some(Sensor::Physical(0x24));
        let mut report = [0; 64];
        report[..8].copy_from_slice(&[0x21, 0, 0xc0, 255, 0x24, 0, 0, 128]);
        let sample = decode(&sensors, &report).unwrap();
        assert_eq!((sample[0], sample[3]), (65535, 32800));
        assert_eq!(decode(&sensors, &[0; 64]), Ok([0; 10]));
        assert!(decode(&sensors, &report[..48]).is_err());
        sensors[0] = Some(Sensor::Usage(4));
        sensors[3] = Some(Sensor::Usage(26));
        report[..8].copy_from_slice(&[0, 4, 255, 0, 26, 128, 0, 0]);
        let sample = decode(&sensors, &report[..48]).unwrap();
        assert_eq!((sample[0], sample[3]), (65535, 32896));
    }

    #[test]
    fn all_known_arm_layouts_map_wasd_to_distinct_cells() {
        for pid in [0x1230, 0x1310, 0x1320, 0x1340, 0x1400, 0x1410] {
            let addresses = matrix(pid).unwrap();
            let cells = [4, 7, 22, 26].map(|key| addresses[&key]);
            assert_eq!(
                cells
                    .into_iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                4
            );
        }
    }
    #[test]
    fn samples_distinguish_release_from_bad_data_and_ignore_other_switches() {
        let mut frame = [0u8; 64];
        frame[..12].copy_from_slice(&[0x21, 4, 0, 128, 0x24, 4, 0xc0, 255, 0x21, 7, 0, 32]);
        assert_eq!(Sensor::Physical(0x21).sample(&frame), Ok(50));
        assert_eq!(Sensor::Physical(0x24).sample(&frame), Ok(100));
        assert_eq!(Sensor::Physical(0x26).sample(&frame), Ok(0));
        assert!(Sensor::Physical(0x21).sample(&frame[..63]).is_err());
        frame[..6].copy_from_slice(&[2, 4, 255, 0, 4, 64]);
        assert_eq!(Sensor::Usage(4).sample(&frame[..48]), Ok(25));
    }
}
