//! ALU87A Onionite, odbiornik E411. Moduł radiowy dzieli raport Gsky na
//! 10 części po 28 bajtów. Wysyłamy jedynie oświetlenie aktywnego profilu.
use super::{Error, Port, Settings, apply_lighting, describe_lighting};
use crate::protocols::{HidPort, turn};
use ngine_core::{
    device::{Battery, Connection},
    hid,
};
use std::time::Duration;

pub struct Receiver(pub String);

fn exchange(port: &mut dyn Port, index: u8, data: &[u8]) -> Result<[u8; 28], Error> {
    if data.len() > 28 || !(1..=10).contains(&index) {
        return Err(Error::UnexpectedReply);
    }
    let mut packet = [0u8; 33];
    packet[1..5].copy_from_slice(&[5, 1, index, 10]);
    packet[5..5 + data.len()].copy_from_slice(data);
    port.send_output(&packet)?;
    for _ in 0..5 {
        let Some(reply) = port.input(Duration::from_millis(450))? else {
            return Err(Error::Asleep);
        };
        let body = match reply.as_slice() {
            [0, rest @ ..] => rest,
            rest => rest,
        };
        if body.starts_with(&[5, 164]) {
            continue;
        }
        if body.len() != 32 || body[..4] != [5, 161, index, 10] {
            return Err(Error::UnexpectedReply);
        }
        return body[4..].try_into().map_err(|_| Error::UnexpectedReply);
    }
    Err(Error::UnexpectedReply)
}
fn active(port: &mut dyn Port) -> Result<u8, Error> {
    let [7, 129, n @ 1..=3, ..] = exchange(port, 1, &[7, 129])? else {
        return Err(Error::UnexpectedReply);
    };
    Ok(n)
}
fn battery(port: &mut dyn Port) -> Result<Battery, Error> {
    let [7, 139, _, _, percent @ 0..=100, ..] = exchange(port, 1, &[7, 139])? else {
        return Err(Error::UnexpectedReply);
    };
    Ok(Battery {
        percent,
        charging: None,
    })
}
fn profile(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let n = active(port)?;
    let mut result = Vec::with_capacity(280);
    for index in 1..=10 {
        result.extend(exchange(port, index, &[7, 130, n])?);
    }
    if result[..3] != [7, 130, n] || active(port)? != n {
        return Err(Error::ChangedMeanwhile);
    }
    Ok(result[1..256].to_vec())
}
fn update(port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<Settings, Error> {
    let original = profile(port)?;
    let mut fresh = describe_lighting(&original)?;
    if !fresh.changed_from(before).is_empty() || !before.changed_from(&fresh).is_empty() {
        return Err(Error::ChangedMeanwhile);
    }
    for k in after.changed_from(before) {
        if !fresh.set(k, after.value(k).ok_or(Error::UnexpectedReply)?) {
            return Err(Error::UnexpectedReply);
        }
    }
    let mut next = original.clone();
    apply_lighting(&mut next, before, after)?;
    if next != original {
        if profile(port)? != original {
            return Err(Error::ChangedMeanwhile);
        }
        next[0] = 2;
        let mut frame = vec![7];
        frame.extend(next);
        for (index, data) in frame.chunks(28).enumerate() {
            exchange(port, index as u8 + 1, data)?;
        }
    }
    let value = profile(port)?;
    if value[1] != original[1] {
        return Err(Error::ChangedMeanwhile);
    }
    describe_lighting(&value)?.confirm(before, after)
}

impl Receiver {
    fn with<T>(&self, job: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        let _hold = turn();
        if ngine_core::openrgb::external_active() {
            return Err(Error::Unavailable);
        }
        let list = hid::instance_collections(0x342d, 0xe411, &self.0)?;
        let mut found = list
            .iter()
            .filter(|i| (i.usage_page(), i.usage()) == (0xff60, 0x61));
        let path = found
            .next()
            .and_then(|i| i.path().to_str().ok())
            .ok_or(Error::Unavailable)?;
        if found.next().is_some() {
            return Err(Error::Ambiguous);
        }
        let device = hid::open_instance_path(path, &self.0).map_err(|_| Error::Unavailable)?;
        job(&mut HidPort(device))
    }
}
impl Connection for Receiver {
    fn read(&self) -> Result<Settings, Error> {
        self.with(|port| {
            let mut s = describe_lighting(&profile(port)?)?;
            s.battery_percent = battery(port).ok().map(|b| b.percent);
            Ok(s)
        })
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.with(|port| update(port, before, after))
    }
    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.with(battery).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Mock {
        last: Vec<u8>,
        record: Vec<u8>,
        writes: u8,
    }
    impl Port for Mock {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), 33);
            assert_eq!(report[..3], [0, 5, 1]);
            self.last = report[3..].to_vec();
            Ok(())
        }
        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            let index = self.last[0];
            let mut a = vec![5, 161, index, 10];
            let start = usize::from(index - 1) * 28;
            match &self.last[2..5] {
                [7, 129, _] => a.extend([7, 129, 1]),
                [7, 139, _] => a.extend([7, 139, 15, 2, 0]),
                [7, 130, 1] => a.extend(&self.record[start..start + 28]),
                _ => {
                    self.record[start..start + 28].copy_from_slice(&self.last[2..]);
                    self.record[1] = 130;
                    self.writes += 1;
                }
            }
            a.resize(32, 0);
            Ok(Some(a))
        }
        fn pause(&mut self, _: Duration) {}
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }
    }
    #[test]
    fn ten_radio_chunks_preserve_unknown_bytes_and_confirm_brightness() {
        use ngine_core::device::{Setting, Value};
        let mut p = Mock {
            record: vec![0; 280],
            ..Mock::default()
        };
        p.record[..3].copy_from_slice(&[7, 130, 1]);
        p.record[24] = 2;
        p.record[250] = 61;
        assert_eq!(battery(&mut p).unwrap().percent, 0);
        let before = describe_lighting(&profile(&mut p).unwrap()).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Brightness, Value::Number(3)));
        update(&mut p, &before, &after).unwrap();
        assert_eq!(p.record[10], 3);
        assert_eq!(p.record[250], 61);
        assert_eq!(p.writes, 10);
        assert!(update(&mut p, &before, &after).is_err());
        assert_eq!(p.writes, 10);
    }
}
