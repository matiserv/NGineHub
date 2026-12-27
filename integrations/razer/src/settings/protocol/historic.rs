//! Pre-P1 mice. A firmware request never rewrites the device state.
//! Protocol notes and operating-system requirements in docs/razer-coverage.md.
use super::{Report, Transport, checksum};
use crate::settings::connection::{Link, bus, feature_endpoint};
use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Origin, Setting, Settings, Storage},
    hid, t,
};
use std::{sync::Arc, time::Duration};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

pub(crate) fn description(pid: u16) -> Option<&'static str> {
    match pid {
        0x0005 | 0x0101 => Some("active profile (USB control, read only)"),
        0x0007 | 0x0029 | 0x000c => Some("firmware (USB control, read only)"),
        0x0016 => Some("firmware (DANew or USB control, read only)"),
        0x0017 => Some("profile, polling and DPI (legacy HID, read only)"),
        _ => None,
    }
}

struct Legacy(UsbInstance);
pub(crate) fn connection(usb: &UsbInstance) -> Option<Arc<dyn Connection>> {
    description(usb.pid).map(|_| Arc::new(Legacy(usb.clone())) as Arc<dyn Connection>)
}

impl Connection for Legacy {
    fn read(&self) -> Result<Settings, Error> {
        let usb = &self.0;
        let _turn = bus(&usb.id)?;
        if usb.pid == 0x0017 {
            let handle = feature_endpoint(usb.pid, &usb.id, Some(0), 0, 91)?;
            return imperator(&mut Link {
                handle,
                wait: Duration::from_millis(12),
            });
        }
        let _lease = hid::lent::enter(&usb.id)
            .map_err(|_| Error::Recorded)?
            .ok_or(Error::Recorded)?;
        let q = request(usb.pid).ok_or(Error::OtherModel)?;
        #[cfg(windows)]
        let result = windows::read(usb, q)?;
        #[cfg(target_os = "linux")]
        let result = linux::read(usb, q)?;
        #[cfg(not(any(windows, target_os = "linux")))]
        let result: [u8; 2] = Err(Error::Unavailable)?;
        decode(q, result)
    }
    fn battery(&self) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    kind: u8,
    value: u16,
    bytes: u16,
}

fn request(pid: u16) -> Option<Request> {
    let (kind, value, bytes) = match pid {
        0x0005 | 0x0101 => (0xa3, 1, 1),
        0x0007 | 0x0016 | 0x0029 => (0xa1, 5, 2),
        0x000c => (0xa1, 6, 2),
        _ => return None,
    };
    Some(Request { kind, value, bytes })
}

fn profile(data: &mut Settings, n: u8) -> Result<(), Error> {
    if !(1..=5).contains(&n) {
        return Err(Error::UnexpectedReply);
    }
    data.details
        .push((t!("device.profile").into(), n.to_string()));
    Ok(())
}

fn decode(request: Request, bytes: [u8; 2]) -> Result<Settings, Error> {
    let mut data = Settings::new(Storage::UntilReconnected, Origin::Device);
    match bytes {
        [slot, _] if request.bytes == 1 => profile(&mut data, slot)?,
        [0, 0] | [255, _] | [_, 255] => return Err(Error::UnexpectedReply),
        [major, minor] => data
            .details
            .push(("Firmware".into(), format!("{major}.{minor}"))),
    }
    Ok(data)
}

// Before Chroma, bytes 0 and 1 held magic and completion flags.
// The device expects an empty acknowledgement after the query. There
// is no serial number, profile name or button data in this exchange.
fn imperator(device: &mut Link) -> Result<Settings, Error> {
    let result = device.exchange(&config_query())?;
    let mut finish = [0; 91];
    finish[1] = 1;
    finish[90] = 1;
    std::thread::sleep(device.wait);
    hid::send(&device.handle, &finish, true).map_err(|_| Error::Unavailable)?;
    config(result)
}

fn config_query() -> Report {
    let mut packet = [0; 90];
    packet[0] = 1;
    packet[2..5].copy_from_slice(&[1, 5, 1]);
    packet[88] = checksum(&packet);
    packet[89] = 1;
    packet
}

fn config(response: Report) -> Result<Settings, Error> {
    if response[..5] != [1, 2, 1, 5, 5] || response[88] != checksum(&response) || response[89] != 0
    {
        return Err(Error::UnexpectedReply);
    }
    let mut data = Settings::new(Storage::UntilReconnected, Origin::Device);
    profile(&mut data, response[8])?;
    let divisor = response[9];
    if !matches!(divisor, 1 | 2 | 8) {
        return Err(Error::UnexpectedReply);
    }
    data.details.push((
        Setting::PollingRate.label(),
        format!("{} Hz", 1000 / u16::from(divisor)),
    ));
    let stage = response[10];
    if (1..=5).contains(&stage) && response[11..13].iter().all(|v| *v <= 220 && v % 4 == 0) {
        let dpi = |v: u8| 100 * (u16::from(v) / 4 + 1);
        data.details
            .push((Setting::ActiveDpiStage.label(), stage.to_string()));
        data.details.push((
            Setting::DpiStage(stage).label(),
            format!("{} × {} DPI", dpi(response[11]), dpi(response[12])),
        ));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pre_chroma_queries_have_no_configuration_payload() {
        let query = config_query();
        assert_eq!(&query[..5], &[1, 0, 1, 5, 1]);
        assert!(query[5..88].iter().all(|v| *v == 0));
        assert_eq!(query[88..], [5, 1]);
        assert!(config(query).is_err());
        let mut reply = [0; 90];
        reply[..5].copy_from_slice(&[1, 2, 1, 5, 5]);
        reply[8..13].copy_from_slice(&[2, 8, 3, 28, 60]);
        reply[88] = checksum(&reply);
        let data = config(reply).unwrap();
        assert!(data.is_empty());
        assert_eq!(data.details[1].1, "125 Hz");
        assert_eq!(data.details[3].1, "800 × 1600 DPI");
        for (index, value) in [(0, 2), (1, 0), (2, 0), (3, 6), (4, 1), (8, 0), (9, 3)] {
            let mut bad = reply;
            bad[index] = value;
            bad[88] = checksum(&bad);
            assert!(config(bad).is_err());
        }
        reply[11] ^= 4;
        assert!(config(reply).is_err());
    }
    #[test]
    fn short_control_queries_are_inbound_only_and_not_p1() {
        for pid in [0x0007, 0x0016, 0x0029, 0x000c] {
            let q = request(pid).unwrap();
            assert_eq!(q.kind, 0xa1);
            assert_eq!(q.bytes, 2);
            assert_eq!(q.value, if pid == 12 { 6 } else { 5 });
            assert!(decode(q, [0, 0]).is_err());
            assert!(decode(q, [255, 255]).is_err());
            assert_eq!(decode(q, [2, 34]).unwrap().details[0].1, "2.34");
            assert!(!super::super::probes::supports(pid));
        }
        for pid in [0x0005, 0x0101] {
            let q = request(pid).unwrap();
            assert_eq!(q.kind, 0xa3);
            assert_eq!(q.bytes, 1);
            assert!(decode(q, [0, 0]).is_err());
            assert!(decode(q, [6, 0]).is_err());
            assert_eq!(decode(q, [5, 0]).unwrap().details[0].1, "5");
        }
        for pid in [0x0003, 0x0013, 0x0017, 0x001e] {
            assert!(request(pid).is_none());
        }
    }
}
