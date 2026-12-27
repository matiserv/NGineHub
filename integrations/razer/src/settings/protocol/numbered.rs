//! Raporty Feature ze zmiennym rozmiarem i numerem HID. Każda rodzina
//! potwierdza własny nagłówek i sumę przed zamianą na raport 90-bajtowy.
use super::{Fault, Report, Session, Transport, checksum};
use crate::settings::connection::endpoint;
use ngine_core::{
    device::{Battery, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::{self, HidDevice},
};
use std::time::Duration;
mod eight;
mod speakers;

#[derive(Clone, Copy)]
pub(crate) struct Route {
    pid: u16,
    interface: i32,
    report: u8,
    size: usize,
    check_start: usize,
}

impl Route {
    pub fn for_pid(pid: u16) -> Option<Self> {
        let (interface, report, size, check_start) = match pid {
            0x0532 => (2, 8, 65, 2),
            0x0548 => (4, 8, 65, 2),
            0x05a3 => (0, 8, 64, 2),
            0x054a | 0x055a | 0x055c | 0x055e => (0, 7, 91, 2),
            0x056a => (2, 7, 65, 0),
            // The PID alone cannot identify the audio feature collection.
            0x058c => (-1, 7, 65, 0),
            0x056f | 0x058e | 0x05a6 => (3, 7, 65, 0),
            0x0570 | 0x05a2 => (0, 7, 65, 0),
            0x057c | 0x057d | 0x0a54 | 0x0a5b | 0x1021 | 0x1022 | 0x05b2 | 0x05b3 | 0x05a4
            | 0x05b6 => (0, 7, 64, 2),
            _ => return None,
        };
        Some(Self {
            pid,
            interface,
            report,
            size,
            check_start,
        })
    }
    fn sequence(self) -> bool {
        matches!(self.pid, 0x0532 | 0x0548 | 0x054a | 0x05a3)
    }
    fn clio(self) -> bool {
        matches!(self.pid, 0x0570 | 0x05a2)
    }
    fn valkyrie(self) -> bool {
        matches!(
            self.pid,
            0x057c | 0x057d | 0x0a54 | 0x0a5b | 0x1021 | 0x1022 | 0x05b2 | 0x05b3 | 0x05a4
        )
    }
    fn receiver(self) -> bool {
        matches!(self.pid, 0x057d | 0x0a5b | 0x1021 | 0x05b2)
    }
    pub fn open(self, id: &str) -> Result<Device, Error> {
        let h = if self.pid == 0x058c {
            crate::settings::connection::feature_endpoint(
                self.pid,
                id,
                None,
                self.report,
                self.size,
            )?
        } else {
            endpoint(self.pid, id, |i| {
                i.interface_number() == self.interface
                    && match self.pid {
                        0x055a | 0x055c | 0x055e => (i.usage_page(), i.usage()) == (12, 1),
                        0x057c | 0x057d | 0x0a54 | 0x0a5b | 0x1021 | 0x1022 if cfg!(windows) => {
                            (i.usage_page(), i.usage()) == (0xff82, 1)
                        }
                        _ => true,
                    }
            })?
        };
        Ok(Device {
            route: self,
            h,
            seq: 0,
        })
    }
    fn sum(self, data: &[u8]) -> u8 {
        data[1 + self.check_start..self.size - 2]
            .iter()
            .fold(0, |v, n| v ^ n)
    }
    fn packet(self, query: &Report, seq: u8) -> Result<Vec<u8>, Error> {
        let end = self.size - 3;
        if query[end..88].iter().any(|b| *b != 0) || query[1] != 31 {
            return Err(Error::UnexpectedReply);
        }
        let mut bytes = vec![0; self.size];
        bytes[0] = self.report;
        bytes[1..=end].copy_from_slice(&query[..end]);
        if self.sequence() || (eight::supported(self.pid) && query[6] == 8) {
            bytes[2] = seq;
        } else if self.pid == 0x055e && query[6] == 8 {
            bytes[2] = 63;
        }
        bytes[end + 1] = self.sum(&bytes);
        Ok(bytes)
    }
    fn decode(self, sent: &[u8], bytes: &[u8]) -> Result<Report, Error> {
        let end = self.size - 3;
        if bytes.len() != self.size
            || bytes[0] != self.report
            || bytes[2] != sent[2]
            || bytes[7..9] != sent[7..9]
            || (eight::supported(self.pid) && bytes[6] != sent[6])
            || usize::from(bytes[6]) + 8 > end
        {
            return Err(Error::UnexpectedReply);
        }
        let sum = self.sum(bytes);
        if bytes[end + 1] != sum && !(self.pid == 0x055a && bytes[end + 1] == sum ^ bytes[2]) {
            return Err(Error::UnexpectedReply);
        }
        let mut report = [0; 90];
        report[..end].copy_from_slice(&bytes[1..=end]);
        report[1] = 31;
        report[88] = checksum(&report);
        Ok(report)
    }
}

pub(crate) struct Device {
    route: Route,
    h: HidDevice,
    seq: u8,
}
impl Transport for Device {
    fn exchange(&mut self, query: &Report) -> Result<Report, Error> {
        let bytes = self.route.packet(query, self.seq)?;
        self.seq = (self.seq + 1) & 31;
        hid::send(&self.h, &bytes, true).map_err(|_| Error::Unavailable)?;
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(if self.route.valkyrie() {
                50
            } else {
                10
            }));
            let mut answer = vec![0; self.route.size];
            answer[0] = self.route.report;
            let n = self
                .h
                .get_feature_report(&mut answer)
                .map_err(|_| Error::Unavailable)?;
            if let Ok(data) = self.route.decode(&bytes, &answer[..n]) {
                return Ok(data);
            }
        }
        Err(Error::UnexpectedReply)
    }
}

fn err(f: Fault) -> Error {
    match f {
        Fault::Refused => Error::UnexpectedReply,
        Fault::Broken(e) => e,
    }
}
/// Wartość jest ostatnim bajtem argumentów. Żądamy echa wszystkich
/// poprzedzających selektorów, także profilu subwoofera.
#[derive(Clone, Copy)]
struct Control {
    key: Setting,
    class: u8,
    op: u8,
    selector: &'static [u8],
    min: u8,
    max: u8,
}
#[cfg(test)]
pub(crate) fn features(pid: u16) -> Vec<String> {
    let mut list = Vec::new();
    if let Some(route) = Route::for_pid(pid) {
        if route.clio() || route.valkyrie() {
            list.push("battery".into());
        }
        if speakers::timeout(pid) {
            list.push("sleep".into());
        }
        if eight::supported(pid) {
            list.push("8-band EQ".into());
        }
        if speakers::eq(pid) {
            list.push(
                if route.clio() {
                    "EQ presets"
                } else {
                    "EQ presets + custom 10 bands"
                }
                .into(),
            );
        }
        list.extend(controls(pid).into_iter().map(|c| format!("{:?}", c.key)));
    }
    list
}

fn controls(pid: u16) -> Vec<Control> {
    use Setting::*;
    let mut list = Vec::new();
    let mut add = |key, class, op, selector, min, max| {
        list.push(Control {
            key,
            class,
            op,
            selector,
            min,
            max,
        })
    };
    if matches!(pid, 0x0532 | 0x0548 | 0x05a3 | 0x055a | 0x055c) {
        add(
            SubwooferLevel,
            8,
            7,
            if pid == 0x0548 { &[1] } else { &[0] },
            1,
            7,
        );
    }
    if matches!(pid, 0x0532 | 0x05a3 | 0x055a | 0x055c | 0x05b6) {
        add(Brightness, 15, 4, &[1, 0], 0, 255);
    }
    match pid {
        0x056a => add(MicrophoneMute, 8, 8, &[1], 0, 1),
        _ if eight::supported(pid) => {
            add(MicrophoneMute, 8, 8, &[0], 0, 1);
            add(MicrophoneVolume, 8, 0x17, &[0], 0, 100);
        }
        0x056f => add(MicrophoneGate, 8, 22, &[1, 2], 0, 1),
        0x057c | 0x057d | 0x0a54 | 0x0a5b | 0x1021 | 0x1022 | 0x05b2 | 0x05b3 | 0x05a4 | 0x05b6 => {
            if !matches!(pid, 0x05a4 | 0x05b6) {
                add(Sidetone, 24, 3, &[0, 3], 0, 15);
            }
            add(MicrophoneNoiseReduction, 24, 15, &[0], 0, 1);
        }
        _ => {}
    }
    list
}
impl Device {
    fn get(&mut self, class: u8, op: u8, prefix: &[u8]) -> Result<u8, Error> {
        let mut args = prefix.to_vec();
        args.push(0);
        let b = Session { device: self }
            .get(31, (class, op | 128), &args, args.len())
            .map_err(err)?;
        if !b.starts_with(prefix) {
            return Err(Error::UnexpectedReply);
        }
        Ok(b[prefix.len()])
    }
    fn check(&mut self) -> Result<(), Error> {
        if self.route.receiver() && self.get(0, 0x38, &[])? != 1 {
            return Err(Error::Asleep);
        }
        Ok(())
    }
    pub fn battery(&mut self) -> Result<Option<Battery>, Error> {
        if !self.route.valkyrie() && !self.route.clio() {
            return Ok(None);
        }
        self.check()?;
        let n = self.get(7, 0, &[0])?;
        let percent = if self.route.clio() {
            (u16::from(n) * 100 / 255) as u8
        } else {
            n
        };
        if percent > 100 {
            return Err(Error::UnexpectedReply);
        }
        let charging = match self.get(7, 4, &[0]) {
            Ok(0) => Some(false),
            Ok(1 | 4 | 5) => Some(true),
            _ => None,
        };
        self.check()?;
        Ok(Some(Battery { percent, charging }))
    }
    pub fn read(&mut self) -> Result<Settings, Error> {
        let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
        if let Some(b) = self.battery()? {
            s.battery_percent = Some(b.percent);
            s.charging = b.charging;
        }
        for c in controls(self.route.pid) {
            let v = self.get(c.class, c.op, c.selector)?;
            if !(c.min..=c.max).contains(&v) {
                return Err(Error::UnexpectedReply);
            }
            s = s.with(
                c.key,
                if c.max == 1 {
                    Input::Toggle(v == 1)
                } else {
                    Input::range(
                        v.into(),
                        c.min.into()..=c.max.into(),
                        1,
                        if c.max == 100 {
                            Unit::Percent
                        } else {
                            Unit::Level
                        },
                    )
                },
            );
        }
        if eight::supported(self.route.pid) {
            return eight::read(self, s);
        }
        speakers::read(self, s)
    }
    pub fn change(&mut self, s: &Settings, key: Setting) -> Result<(), Error> {
        if let Setting::EqualiserBand(hz) = key
            && eight::supported(self.route.pid)
        {
            return eight::change(self, s, hz);
        }
        if matches!(
            key,
            Setting::EqualiserPreset | Setting::EqualiserBand(_) | Setting::SleepTime
        ) {
            return speakers::change(self, s, key);
        }
        let c = controls(self.route.pid)
            .into_iter()
            .find(|c| c.key == key)
            .ok_or(Error::OtherModel)?;
        let value = if c.max == 1 {
            s.is_on(key).map(u8::from)
        } else {
            s.number(key).and_then(|v| u8::try_from(v).ok())
        }
        .filter(|v| (c.min..=c.max).contains(v))
        .ok_or(Error::UnexpectedReply)?;
        self.check()?;
        let mut data = c.selector.to_vec();
        data.push(value);
        Session { device: self }
            .set(31, (c.class, c.op), &data)
            .map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbered_report_must_match_size_id_counter_opcode_and_checksum() {
        for pid in [
            0x056a, 0x057c, 0x0548, 0x05a3, 0x055a, 0x056f, 0x058c, 0x058e, 0x05a6,
        ] {
            let r = Route::for_pid(pid).unwrap();
            let mut q = [0; 90];
            q[1] = 31;
            q[5..10].copy_from_slice(&[2, 8, 136, 1, 0]);
            let sent = r.packet(&q, 7).unwrap();
            assert_eq!(
                sent[2],
                if r.sequence() || eight::supported(pid) {
                    7
                } else {
                    31
                }
            );
            let mut response = sent.clone();
            response[1] = 2;
            response[10] = 1;
            response[r.size - 2] = r.sum(&response);
            assert_eq!(r.decode(&sent, &response).unwrap()[9], 1);
            for offset in [0, 2, 7, 8, 10, r.size - 2] {
                let mut bad = response.clone();
                bad[offset] ^= 1;
                assert!(r.decode(&sent, &bad).is_err());
            }
        }
        assert_eq!(controls(0x056a)[0].key, Setting::MicrophoneMute);
        assert_eq!(controls(0x0548)[0].selector, [1]);
        assert_eq!(controls(0x055a)[0].selector, [0]);
    }
}
