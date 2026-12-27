//! Odbiorniki Avnera i kontrolery Kraken. Rozmiary raportów są częścią
//! protokołu, klasa 04/05 dopuszcza wyłącznie odsłuch kontrolera 0520.
use super::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Avnera,
    Tournament,
    Kraken { zone: Option<u8>, len: usize },
}
impl Mode {
    pub fn for_pid(pid: u16) -> Option<Self> {
        let (zone, len) = match pid {
            0x051a | 0x051c | 0x051e | 0x0528 | 0x0536 => return Some(Self::Avnera),
            0x0520 => return Some(Self::Tournament),
            0x0521 => (Some(4), 37),
            0x0526 => (None, 37),
            0x0537 => (Some(15), 9),
            0x0554 => (Some(1), 15),
            0x0533 | 0x0549 | 0x056d => (Some(1), 13),
            _ => return None,
        };
        Some(Self::Kraken { zone, len })
    }
    pub fn open(self, pid: u16, id: &str) -> Result<Device, Error> {
        let number = if matches!(pid, 0x051a | 0x051c | 0x0520 | 0x0536) {
            5
        } else {
            3
        };
        let mut bytes = 64;
        let device = endpoint(pid, id, |i| {
            if pid == 0x0536 {
                return i.interface_number() == 5 && i.usage_page() == 0xff00 && i.usage() == 1;
            }
            i.interface_number() == number
                && (self == Self::Avnera || (i.usage_page(), i.usage()) == (12, 1))
        })?;
        #[cfg(windows)]
        if self == Self::Avnera {
            let infos = hid::instance_collections(0x1532, pid, id)?;
            let mut candidates = infos
                .iter()
                .filter(|i| i.interface_number() == number)
                .filter_map(|i| i.path().to_str().ok().and_then(hid::feature_length))
                .filter(|n| matches!(n, 64 | 65));
            bytes = candidates.next().ok_or(Error::Unavailable)?;
            if candidates.any(|n| n != bytes) {
                return Err(Error::Ambiguous);
            }
        }
        #[cfg(not(windows))]
        if pid == 0x0536 {
            let mut descriptor = [0; 4096];
            let n = device
                .get_report_descriptor(&mut descriptor)
                .map_err(|_| Error::Unavailable)?;
            if !descriptor[..n].windows(2).any(|p| p == [0x85, 255]) {
                return Err(Error::UnexpectedReply);
            }
            bytes = 65;
        }
        Ok(Device {
            bytes,
            pid,
            mode: self,
            device,
        })
    }
}

pub(super) struct Device {
    bytes: usize,
    pid: u16,
    mode: Mode,
    device: HidDevice,
}
impl Device {
    fn avnera(&self, request: &[u8], prefix: &[u8]) -> Result<[u8; 64], Error> {
        let mut frame = [0; 65];
        frame[0] = 255;
        frame[1] = 10;
        frame[3..3 + request.len()].copy_from_slice(request);
        send(&self.device, &frame[..self.bytes], true)?;
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(100));
            if prefix.is_empty() {
                return Ok([0; 64]);
            }
            frame.fill(0);
            frame[0] = 255;
            let n = self
                .device
                .get_feature_report(&mut frame[..self.bytes])
                .map_err(|_| Error::Unavailable)?;
            if (n == 64 || n == self.bytes) && frame[0] == 255 && frame[3..].starts_with(prefix) {
                let mut payload = [0; 64];
                let data = &frame[3 + prefix.len()..n];
                payload[..data.len()].copy_from_slice(data);
                return Ok(payload);
            }
        }
        Err(Error::UnexpectedReply)
    }
    fn online(&self) -> Result<(), Error> {
        let reply = self.avnera(
            &[253, 4, 0, 0, 5, 129, 170, 198, 1],
            &[254, 0, 4, 15, 5, 129, 170, 198],
        )?;
        if reply[0] != 1 {
            return Err(Error::Asleep);
        }
        Ok(())
    }
    pub fn battery(&self) -> Result<Option<Battery>, Error> {
        if self.mode != Mode::Avnera {
            return Ok(None);
        }
        if self.pid != 0x0536 {
            self.online()?;
        }
        let data = self.avnera(&[253, 4, 18, 241, 2, 5], &[254, 18, 4, 31, 8, 5])?;
        if self.pid == 0x0536 {
            return barracuda_level(&data).map(Some);
        }
        if data[5] > 100 {
            return Err(Error::UnexpectedReply);
        }
        self.online()?;
        Ok(Some(Battery {
            percent: data[5],
            charging: Some(data[0] == 5 || data[2] & 8 != 0),
        }))
    }
    fn request(&self, report: &[u8], len: usize) -> Result<[u8; 64], Error> {
        let mut data = [0; 64];
        if self
            .device
            .read_timeout(&mut data, 0)
            .map_err(|_| Error::Unavailable)?
            != 0
        {
            return Err(Error::ChangedMeanwhile);
        }
        send(&self.device, report, false)?;
        if len == 0 {
            std::thread::sleep(Duration::from_millis(30));
            return Ok(data);
        }
        let n = self
            .device
            .read_timeout(&mut data, 150)
            .map_err(|_| Error::Unavailable)?;
        if n < len
            || n > data.len()
            || data[0] != report[0] + 1
            || data[len..n].iter().any(|b| *b != 0)
        {
            return Err(Error::UnexpectedReply);
        }
        Ok(data)
    }
    fn monitor(&self) -> Result<u8, Error> {
        let read = || self.request(&inline(None), 33).map(|d| d[1]);
        let value = read()?;
        if value > 16 || read()? != value {
            return Err(Error::ChangedMeanwhile);
        }
        Ok(value)
    }
    pub fn read(&self) -> Result<Settings, Error> {
        let mut s = settings();
        match self.mode {
            Mode::Tournament => {
                s = s.with(
                    Setting::Sidetone,
                    Input::range(self.monitor()?.into(), 0..=16, 1, Unit::Level),
                )
            }
            Mode::Avnera => {
                if self.pid == 0x0536 {
                    return Ok(with_battery(s, self.battery()?.ok_or(Error::Unavailable)?));
                }
                if let Ok(Some(b)) = self.battery() {
                    s = with_battery(s, b);
                } else {
                    self.online()?;
                }
                if let Ok(response) = self.avnera(
                    &[253, 4, 0, 241, 5, 129, 96, 180, 1],
                    &[254, 0, 4, 31, 5, 129, 96, 180],
                ) && let Some(n) = response[0].checked_sub(192)
                    && n <= side_limit(self.pid)
                {
                    s = s.with(
                        Setting::Sidetone,
                        Input::range(
                            n.into(),
                            0..=u32::from(side_limit(self.pid)),
                            1,
                            Unit::Level,
                        ),
                    );
                }
                if matches!(self.pid, 0x051a | 0x051c) {
                    let n = self.avnera(&[253, 4, 18, 241, 2, 113], &[254, 18, 4, 31, 3, 113])?[0];
                    s = s.with(
                        Setting::Brightness,
                        Input::range(n.into(), 0..=255, 1, Unit::Level),
                    );
                }
                if self.pid == 0x051a {
                    let data = self.avnera(&[253, 4, 2, 241, 3, 32, 0], &[254, 2, 4, 31, 6, 32])?;
                    let [on @ 0..=1, n @ 20..=100, 0] = data[..3] else {
                        return Err(Error::UnexpectedReply);
                    };
                    s = s.with(Setting::Haptics, Input::Toggle(on == 1)).with(
                        Setting::HapticsLevel,
                        Input::range(n.into(), 20..=100, 10, Unit::Percent),
                    );
                }
                let state = self.power()?;
                if state[0] == 1 {
                    let seconds = u16::from_le_bytes([state[1], state[2]]);
                    if (900..=3600).contains(&seconds) && seconds % 60 == 0 {
                        s = s.with(
                            Setting::SleepTime,
                            Input::range(seconds.into(), 900..=3600, 60, Unit::SecondsOrOff),
                        );
                    }
                }
            }
            Mode::Kraken { zone, len } => {
                let mut packet = [0; 37];
                packet[..3].copy_from_slice(&[64, 130, zone.unwrap_or(0)]);
                let data = self.request(&packet[..len], if len == 37 { 33 } else { len })?;
                if data[1] != 130 || zone.is_some_and(|id| data[3] != id) {
                    return Err(Error::UnexpectedReply);
                }
                let n = data[if zone.is_some() { 4 } else { 3 }];
                s = s.with(
                    Setting::Brightness,
                    Input::range(n.into(), 0..=255, 1, Unit::Level),
                );
                if self.pid == 0x0533 {
                    let data = self.request(&haptic(None), 37)?;
                    let [139, _, _, on @ 0..=1, n @ 1..=3] = data[1..6] else {
                        return Err(Error::UnexpectedReply);
                    };
                    s = s.with(Setting::Haptics, Input::Toggle(on == 1)).with(
                        Setting::HapticsLevel,
                        Input::range(n.into(), 1..=3, 1, Unit::Level),
                    );
                }
            }
        }
        Ok(s)
    }
    fn power(&self) -> Result<[u8; 64], Error> {
        self.avnera(&[253, 4, 18, 241, 2, 65], &[254, 18, 4, 31, 5, 65])
    }
    pub fn change(&self, s: &Settings, key: Setting) -> Result<(), Error> {
        use Setting::*;
        if self.pid == 0x0536 {
            return Err(Error::OtherModel);
        }
        let haptics = || s.is_on(Haptics).map(u8::from).ok_or(Error::UnexpectedReply);
        if self.mode == Mode::Avnera {
            self.online()?;
        }
        match (self.mode, key) {
            (Mode::Avnera, Sidetone) => {
                let n = level(s, key, side_limit(self.pid))?;
                self.avnera(&[255, 4, 14, 241, 5, 1, 4, 0, 192 + n], &[])?;
            }
            (Mode::Tournament, Sidetone) => {
                self.request(&inline(Some(level(s, key, 16)?)), 0)?;
            }
            (Mode::Avnera, Haptics | HapticsLevel) if self.pid == 0x051a => {
                let n = level(s, HapticsLevel, 100)?;
                if n < 20 || n % 10 != 0 {
                    return Err(Error::UnexpectedReply);
                }
                self.avnera(&[255, 4, 2, 241, 6, 32, haptics()?, n, 0], &[])?;
            }
            (Mode::Avnera, Brightness) if matches!(self.pid, 0x051a | 0x051c) => {
                self.avnera(&[255, 4, 18, 241, 3, 113, level(s, key, 255)?], &[])?;
            }
            (Mode::Avnera, SleepTime) => {
                let sec = s
                    .number(key)
                    .filter(|n| (900..=3600).contains(n) && n % 60 == 0)
                    .ok_or(Error::UnexpectedReply)?;
                let [lo, hi] = (sec as u16).to_le_bytes();
                if self.power()?[0] != 1 {
                    return Err(Error::ChangedMeanwhile);
                }
                self.avnera(&[255, 4, 18, 241, 5, 65, 1, lo, hi], &[])?;
            }
            (Mode::Kraken { zone, len }, Brightness) => {
                let mut p = [0; 37];
                p[..2].copy_from_slice(&[64, 2]);
                if let Some(id) = zone {
                    p[3] = id;
                }
                p[if zone.is_some() { 4 } else { 3 }] = level(s, key, 255)?;
                self.request(&p[..len], 0)?;
            }
            (Mode::Kraken { .. }, Haptics | HapticsLevel) if self.pid == 0x0533 => {
                let n = level(s, HapticsLevel, 3)?;
                if n == 0 {
                    return Err(Error::UnexpectedReply);
                }
                let reply = self.request(&haptic(Some((haptics()?, n))), 37)?;
                if reply[1] != 138 {
                    return Err(Error::NotConfirmed);
                }
            }
            _ => return Err(Error::OtherModel),
        }
        Ok(())
    }
}

fn barracuda_level(payload: &[u8; 64]) -> Result<Battery, Error> {
    if payload[3..5] == [0, 0] {
        return Err(Error::Asleep);
    }
    // The percentage field is not valid while this radio reports charging.
    if payload[2] == 9 || payload[5] > 100 {
        return Err(Error::Unavailable);
    }
    Ok(Battery {
        percent: payload[5],
        charging: Some(false),
    })
}

#[test]
fn original_barracuda_distinguishes_empty_from_off_and_charging() {
    let mut packet = [0; 64];
    assert_eq!(barracuda_level(&packet), Err(Error::Asleep));
    packet[3..5].copy_from_slice(&3700u16.to_be_bytes());
    assert_eq!(barracuda_level(&packet).unwrap().percent, 0);
    packet[2] = 9;
    assert_eq!(barracuda_level(&packet), Err(Error::Unavailable));
}

fn side_limit(pid: u16) -> u8 {
    if pid == 0x0528 { 46 } else { 44 }
}
fn inline(value: Option<u8>) -> [u8; 37] {
    let mut report = [0; 37];
    report[..5].copy_from_slice(&[4, 0, 1, 0x12, 0x77]);
    if let Some(n) = value {
        report[1] = 64;
        report[5] = n;
    }
    report
}
fn haptic(value: Option<(u8, u8)>) -> [u8; 37] {
    let mut report = [0; 37];
    report[..2].copy_from_slice(&[96, 139]);
    if let Some((on, n)) = value {
        report[1..5].copy_from_slice(&[138, 1, on, n]);
    }
    report[36] = report[1..36]
        .iter()
        .fold(0u8, |total, &n| total.wrapping_sub(n));
    report
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_and_hypersense_are_different_transports() {
        assert_eq!(inline(Some(16))[..6], [4, 64, 1, 18, 119, 16]);
        assert_eq!(inline(None)[1], 0);
        let packet = haptic(Some((1, 2)));
        assert_eq!(packet[..5], [96, 138, 1, 1, 2]);
        assert_eq!(packet[1..].iter().copied().fold(0, u8::wrapping_add), 0);
    }
}
