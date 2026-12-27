//! Read-only P1 devices. The PID selects a possible protocol, not a feature
//! handle. No writes or serial-number requests are exposed by this connection.
use super::{Session, optional};
use crate::settings::connection::{Link, bus};
use ngine_core::{
    adapters::UsbInstance,
    device::{Connection, Error, Origin, Setting, Settings, Storage},
};
use std::{sync::Arc, time::Duration};

fn mouse(pid: u16) -> bool {
    matches!(pid, 0x002a | 0x0035 | 0x003c)
}
fn info_only(pid: u16) -> bool {
    matches!(pid, 0x0116 | 0x011d)
}
pub(crate) fn supports(pid: u16) -> bool {
    mouse(pid)
        || info_only(pid)
        || matches!(
            pid,
            0x002b | 0x0109 | 0x010b | 0x0110 | 0x0114 | 0x0119 | 0x011e | 0x020e
        )
}

pub(super) fn query(pid: u16, s: &mut Session) -> Result<Settings, Error> {
    if !supports(pid) {
        return Err(Error::OtherModel);
    }
    let mut state = Settings::new(Storage::UntilReconnected, Origin::Device);
    let fw = match optional(s.get(255, (0, 0x87), &[0; 4], 4))? {
        Some(v) if v[..2] != [0, 0] => v,
        _ => optional(s.get(255, (0, 0x81), &[0; 2], 2))?.ok_or(Error::OtherModel)?,
    };
    if fw[..2] == [0, 0] || fw[..2] == [255, 255] {
        return Err(Error::UnexpectedReply);
    }
    state
        .details
        .push(("Firmware".into(), format!("{}.{}", fw[0], fw[1])));
    if info_only(pid) {
        return Ok(state);
    }
    if mouse(pid)
        && let Some(data) = optional(s.get(255, (0, 0x85), &[0], 1))?
        && matches!(data[0], 1 | 2 | 4 | 8)
    {
        state.details.push((
            Setting::PollingRate.label(),
            format!("{} Hz", 1000 / u16::from(data[0])),
        ));
    }
    let selector: &[u8] = if mouse(pid) { &[1] } else { &[1, 5] };
    let mut args = selector.to_vec();
    args.push(0);
    if let Some(data) = optional(s.get(255, (3, 0x83), &args, args.len()))?
        && data.starts_with(selector)
    {
        state.details.push((
            Setting::Brightness.label(),
            format!("{}%", (u32::from(data[selector.len()]) * 100 + 127) / 255),
        ));
    }
    Ok(state)
}

struct Probe(UsbInstance);
pub(crate) fn connection(usb: &UsbInstance) -> Option<Arc<dyn Connection>> {
    supports(usb.pid).then(|| Arc::new(Probe(usb.clone())) as Arc<dyn Connection>)
}
impl Connection for Probe {
    fn battery(&self) -> Result<Option<ngine_core::device::Battery>, Error> {
        Ok(None)
    }

    fn read(&self) -> Result<Settings, Error> {
        let usb = &self.0;
        let _turn = bus(&usb.id)?;
        let handle = crate::settings::connection::feature_endpoint(usb.pid, &usb.id, None, 0, 91)?;
        let mut link = Link {
            handle,
            wait: Duration::from_millis(32),
        };
        query(usb.pid, &mut Session { device: &mut link })
    }
    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::OtherModel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::protocol::{Report, Transport, checksum};
    struct ProbeDevice;
    impl Transport for ProbeDevice {
        fn exchange(&mut self, query: &Report) -> Result<Report, Error> {
            assert_eq!(query[1], 255);
            let mut r = *query;
            r[0] = 2;
            match query[7] {
                0x87 => r[0] = 5,
                0x81 => r[8..10].copy_from_slice(&[1, 8]),
                0x85 => r[8] = 2,
                0x83 => r[8 + usize::from(query[5]) - 1] = 204,
                _ => panic!("unsafe command"),
            }
            r[88] = checksum(&r);
            Ok(r)
        }
    }
    #[test]
    fn legacy_queries_are_read_only_and_laptops_skip_brightness() {
        for (pid, count) in [(0x011d, 1), (0x0109, 2), (0x0035, 3)] {
            let s = query(
                pid,
                &mut Session {
                    device: &mut ProbeDevice,
                },
            )
            .unwrap();
            assert!(s.is_empty());
            assert_eq!(s.details.len(), count);
        }
    }
}
