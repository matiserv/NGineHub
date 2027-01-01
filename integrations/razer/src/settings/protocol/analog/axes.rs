//! Passive pressure reports only. Changing a Huntsman to vendor mode can
//! disable regular typing. Let Synapse activate the stream if installed.
use crate::settings::connection;
use ngine_core::{
    adapters::UsbInstance,
    analog::{Keys, Reader, Sample, Source},
    device::Error,
    hid::{self, HidDevice},
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    V2,
    V3 { maximum: u16 },
}

impl Format {
    fn for_pid(pid: u16) -> Option<Self> {
        match pid {
            0x0266 | 0x0282 => Some(Self::V2),
            0x02e6 => Some(Self::V3 { maximum: 45864 }),
            0x02d1 | 0x02e4 | 0x02ea => Some(Self::V3 { maximum: u16::MAX }),
            _ if super::supported(pid) => Some(Self::V3 { maximum: u16::MAX }),
            _ => None,
        }
    }

    fn header(self) -> (u8, usize) {
        match self {
            Self::V2 => (7, 24),
            Self::V3 { .. } => (11, 48),
        }
    }

    fn accepts(self, caps: &hid::Shape) -> bool {
        let (id, size) = self.header();
        caps.reports.contains(&('i', id))
            && (cfg!(target_os = "linux") || usize::from(caps.input) == size)
    }

    fn decode(self, packet: &[u8], addresses: &Keys) -> Result<Option<Sample>, Error> {
        let (report, length) = self.header();
        if packet.first() != Some(&report) {
            return Ok(None);
        }
        if packet.len() != length {
            return Err(Error::UnexpectedReply);
        }
        // The payload is a snapshot of active keys. Missing positions in a
        // complete report are released. Ignore padding after the terminator.
        let stride = if self == Self::V2 { 2 } else { 3 };
        let mut sample = [0; 10];
        for entry in packet[1..].chunks_exact(stride).take_while(|e| e[0] != 0) {
            if let Some(i) = addresses.iter().position(|&id| id == entry[0]) {
                sample[i] = match self {
                    Self::V2 => u16::from(entry[1]) * 257,
                    Self::V3 { maximum } => {
                        let raw = u16::from_be_bytes([entry[1], entry[2]]).min(maximum);
                        (u32::from(raw) * 65535 / u32::from(maximum)) as u16
                    }
                };
            }
        }
        Ok(Some(sample))
    }
}

struct Board {
    usb: UsbInstance,
    format: Format,
    keys: Vec<u8>,
    addresses: Vec<u8>,
}

pub(crate) fn source(usb: &UsbInstance) -> Option<Arc<dyn Source>> {
    if usb.vid != crate::catalog::VID {
        return None;
    }
    let format = Format::for_pid(usb.pid)?;
    let (keys, addresses) = super::keys(usb.pid).into_iter().unzip();
    Some(Arc::new(Board {
        usb: usb.clone(),
        format,
        keys,
        addresses,
    }))
}

impl Source for Board {
    fn note(&self) -> Option<&'static str> {
        Some(ngine_core::t!("analog.razer"))
    }

    fn keys(&self) -> &[u8] {
        &self.keys
    }

    fn open(&self, keys: Keys) -> Result<Box<dyn Reader>, Error> {
        let mut addresses = [0; 10];
        for (addr, key) in addresses.iter_mut().zip(keys) {
            if key != 0 {
                let i = self
                    .keys
                    .iter()
                    .position(|&k| k == key)
                    .ok_or(Error::OtherModel)?;
                *addr = self.addresses[i];
            }
        }
        let device = connection::endpoint(self.usb.pid, &self.usb.id, |info| {
            info.usage_page() == 1
                && info.usage() == 0
                && info
                    .path()
                    .to_str()
                    .ok()
                    .and_then(hid::report_shape)
                    .is_some_and(|caps| self.format.accepts(&caps))
        })?;
        Ok(Box::new(Stream {
            device,
            addresses,
            format: self.format,
        }))
    }
}

struct Stream {
    device: HidDevice,
    addresses: Keys,
    format: Format,
}

impl Reader for Stream {
    fn read(&mut self) -> Result<Option<Sample>, Error> {
        let mut latest = None;
        for i in 0..64 {
            let mut packet = [0; 65];
            let n = self
                .device
                .read_key_travel(&mut packet, if i == 0 { 6 } else { 0 })
                .map_err(|_| Error::Unavailable)?;
            if n == 0 {
                break;
            }
            if let Some(sample) = self.format.decode(&packet[..n], &self.addresses)? {
                latest = Some(sample);
            }
        }
        Ok(latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_combines_two_big_endian_pressures_and_clears_absent_keys() {
        let keys = [18, 31, 0, 0, 0, 0, 0, 0, 0, 0];
        let f = Format::for_pid(0x02a7).unwrap();
        let mut packet = [0; 48];
        packet[..10].copy_from_slice(&[11, 31, 0x80, 0x24, 0x7d, 0x40, 0, 18, 0xff, 0xff]);
        assert_eq!(
            &f.decode(&packet, &keys).unwrap().unwrap()[..3],
            &[65535, 0x8024, 0]
        );
        assert_eq!(f.decode(&packet[..44], &keys), Err(Error::UnexpectedReply));
        packet[1] = 0;
        assert_eq!(f.decode(&packet, &keys), Ok(Some([0; 10])));
        packet[0] = 7;
        assert_eq!(f.decode(&packet, &keys), Ok(None));
    }

    #[test]
    fn v2_uses_eight_bit_depth_and_low_profile_has_a_distinct_range() {
        let keys = [18, 31, 0, 0, 0, 0, 0, 0, 0, 0];
        let f = Format::for_pid(0x0282).unwrap();
        let mut p = [0; 24];
        p[..5].copy_from_slice(&[7, 18, 128, 31, 255]);
        assert_eq!(
            &f.decode(&p, &keys).unwrap().unwrap()[..2],
            &[128 * 257, 65535]
        );
        let mut p = [0; 48];
        p[..7].copy_from_slice(&[11, 18, 0x59, 0x94, 31, 0xff, 0xff]);
        let f = Format::for_pid(0x02e6).unwrap();
        assert_eq!(&f.decode(&p, &keys).unwrap().unwrap()[..2], &[32767, 65535]);
        let mut caps = hid::Shape {
            input: 48,
            reports: vec![('i', 7)],
            ..Default::default()
        };
        assert!(!f.accepts(&caps));
        caps.reports.push(('i', 11));
        assert!(f.accepts(&caps));
        assert_eq!(Format::for_pid(0x0244), None);
        assert_eq!(Format::for_pid(0x02b1), None);
        assert!(!super::super::keys(0x02d1).iter().any(|&(k, _)| k == 82));
    }
}
