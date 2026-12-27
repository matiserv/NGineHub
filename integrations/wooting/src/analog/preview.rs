//! The separate analogue endpoint only pushes input reports. Reading it never
//! needs a firmware command, profile edit or exclusive RGB ownership.
use super::{BAD, matrix};
use ngine_core::{
    adapters::UsbInstance,
    device::{Error, KeyTravel},
    hid::{self, HidDevice},
};

enum Sensor {
    Physical(u8),
    Usage(u16),
}

impl Sensor {
    fn sample(&self, report: &[u8]) -> Result<u8, Error> {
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
        Ok(((raw * 100 + scale / 2) / scale) as u8)
    }
}

struct Stream {
    device: HidDevice,
    sensor: Sensor,
}

impl KeyTravel for Stream {
    fn percent(&mut self) -> Result<Option<u8>, Error> {
        let mut sample = None;
        // Discard older samples queued between UI frames. Bound work for a
        // keyboard producing continuous input at high polling rates.
        for n in 0..64 {
            let mut report = [0; 65];
            let size = self
                .device
                .read_key_travel(&mut report, if n == 0 { 16 } else { 0 })
                .map_err(|_| Error::Unavailable)?;
            if size == 0 {
                break;
            }
            sample = Some(self.sensor.sample(&report[..size])?);
        }
        Ok(sample)
    }
}

pub(crate) fn open(usb: &UsbInstance, key: u16) -> Result<Box<dyn KeyTravel>, Error> {
    let address = *matrix(usb.pid)?.get(&key).ok_or(Error::OtherModel)?;
    let list = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
    for page in [0xff53, 0xff54] {
        let mut hits = list.iter().filter(|info| info.usage_page() == page);
        let Some(info) = hits.next() else { continue };
        if hits.next().is_some() {
            return Err(Error::Ambiguous);
        }
        let path = info.path().to_str().map_err(|_| BAD)?;
        let device = hid::open_instance_path(path, &usb.id).map_err(|_| Error::Unavailable)?;
        let sensor = if page == 0xff53 {
            Sensor::Physical(address as u8)
        } else {
            Sensor::Usage(key)
        };
        return Ok(Box::new(Stream { device, sensor }));
    }
    Err(Error::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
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
