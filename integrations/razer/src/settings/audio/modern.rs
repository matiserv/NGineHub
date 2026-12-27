//! protocolAudio, 64-bajtowe raporty OUT i IN. Wydarzenia pokrętła (rola 2)
//! nie są odpowiedziami na odczyt, nawet jeśli mają ten sam numer polecenia.
use super::*;
use ngine_core::{config::Rgb, lights::Output, live::Frame};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Route {
    pid: u16,
    interface: i32,
    radio: bool,
}
impl Route {
    pub fn for_pid(pid: u16) -> Option<Self> {
        let (interface, radio) = match pid {
            0x0567 | 0x056b | 0x0576 | 0x0579 | 0x0587 | 0x0a4e | 0x0a51 | 0x101c => (5, false),
            0x0568 => (4, true),
            0x056c | 0x0577 | 0x057a | 0x0588 | 0x0a55 | 0x0a58 | 0x101b | 0x101e => (5, true),
            0x0565 | 0x0574 => (3, true),
            0x056e => (3, false),
            _ => return None,
        };
        Some(Self {
            pid,
            interface,
            radio,
        })
    }
    pub fn mixer(self) -> bool {
        !matches!(self.pid, 0x0565 | 0x056e | 0x0574)
    }
    fn odessa(self) -> bool {
        matches!(self.pid, 0x0565 | 0x056e)
    }
    fn legacy_mix(self) -> bool {
        matches!(self.pid, 0x056b | 0x056c | 0x0587 | 0x0588)
    }
    pub fn brightness(self) -> bool {
        matches!(self.pid, 0x056b | 0x056c | 0x0574 | 0x0587 | 0x0588)
    }
    pub fn open(self, id: &str) -> Result<Headset, Error> {
        let device = endpoint(self.pid, id, |i| {
            i.interface_number() == self.interface
                && (!cfg!(windows)
                    || self.pid == 0x0574
                    || (i.usage_page(), i.usage())
                        == (if self.pid == 0x0568 { 0xff00 } else { 0xff14 }, 1))
        })?;
        Ok(Headset {
            device,
            route: self,
            sequence: 0,
        })
    }
    fn request(self, seq: u8, op: u8, value: Option<u8>) -> Packet {
        let mut p = [0; 64];
        p[0] = 2;
        p[2] = 0x60 | if self.odessa() { seq } else { 0 };
        p[6] = 4 + u8::from(value.is_some());
        p[9] = if self.radio && op != 32 { 128 } else { 0 };
        p[10] = op;
        if let Some(v) = value {
            p[10] = match op {
                0xe5 => 0xe4,
                0x55 if self.pid == 0x0574 => 0xe9,
                _ => op | 128,
            };
            p[12] = 1;
            p[13] = v;
        }
        p[62] = xor(&p[..62]);
        p
    }
    fn parse(self, query: &Packet, p: &Packet) -> Result<u8, Error> {
        let len = p[12];
        let wired = self.pid == 0x056e && p[8..10] == [128, 128];
        let count = len == 1 || (len == 2 && query[10] == 32 && p[14] <= 1);
        let sum = xor(&p[..62]);
        let valid = sum == p[62]
            || (p[8] == 128
                && (self.odessa() || self.legacy_mix() || matches!(self.pid, 0x0567 | 0x0568))
                && sum ^ p[0] == p[62]);
        if !count
            || p[..8] != [2, 2, query[2], 0, 0, 0, 4 + len, 0]
            || !matches!(p[8], 0 | 128)
            || (p[9] != query[9] && !wired)
            || p[10] != query[10]
            || p[11] != 1
            || p[63] != 0
            || !valid
        {
            return Err(Error::UnexpectedReply);
        }
        if query[6] == 5 && self.pid != 0x0574 && !self.legacy_mix() && p[13] != 0 {
            return Err(Error::NotConfirmed);
        }
        Ok(p[13])
    }
}
type Packet = [u8; 64];
pub(super) struct Headset {
    route: Route,
    device: HidDevice,
    sequence: u8,
}

impl Headset {
    fn request(&mut self, op: u8, value: Option<u8>) -> Result<u8, Error> {
        self.sequence = self.sequence % 31 + 1;
        let query = self.route.request(self.sequence, op, value);
        std::thread::sleep(Duration::from_millis(10));
        send(&self.device, &query, false)?;
        let end = Instant::now() + Duration::from_millis(400);
        for _ in 0..32 {
            let time = end.saturating_duration_since(Instant::now());
            if time.is_zero() {
                break;
            }
            let mut reply = [0; 64];
            let n = self
                .device
                .read_timeout(&mut reply, time.as_millis().max(1) as i32)
                .map_err(|_| Error::Unavailable)?;
            if n == 0 {
                break;
            }
            if reply[0] != 2 || reply[2] != query[2] || reply[10] != query[10] || reply[11] == 2 {
                continue;
            }
            if n != 64 {
                return Err(Error::UnexpectedReply);
            }
            return self.route.parse(&query, &reply);
        }
        Err(Error::Unavailable)
    }
    fn online(&mut self) -> Result<(), Error> {
        if self.route.radio {
            let ok = if self.route.pid == 0x0568 {
                self.request(33, None)? <= 100
            } else {
                self.request(32, None)? == 1
            };
            if !ok {
                return Err(Error::Asleep);
            }
        }
        Ok(())
    }
    pub fn battery(&mut self) -> Result<Battery, Error> {
        if self.route.pid != 0x0568 {
            self.online()?;
        }
        let percent = self.request(33, None)?;
        if percent > 100 {
            return Err(Error::Asleep);
        }
        let charging = match self.request(42, None) {
            Ok(0) => Some(false),
            Ok(1) => Some(true),
            _ => None,
        };
        Ok(Battery { percent, charging })
    }
    fn balance(&mut self, new: Option<u8>) -> Result<u8, Error> {
        if !self.route.mixer() {
            return Err(Error::OtherModel);
        }
        self.online()?;
        let op = if self.route.legacy_mix() { 0xe5 } else { 0x5c };
        let raw = self.request(op, new.map(|v| 20 - v))?;
        if new.is_some() {
            return Ok(0);
        }
        20u8.checked_sub(raw).ok_or(Error::UnexpectedReply)
    }
    pub fn read(&mut self) -> Result<Settings, Error> {
        let mut s = with_battery(settings(), self.battery()?);
        if self.route.mixer() {
            let v = self.balance(None)?;
            s = s.with(
                Setting::GameChatBalance,
                Input::range(v.into(), 0..=20, 1, Unit::Level),
            );
        }
        let side = self.request(25, None)?;
        if side > 15 {
            return Err(Error::UnexpectedReply);
        }
        s = s.with(
            Setting::Sidetone,
            Input::range(side.into(), 0..=15, 1, Unit::Level),
        );
        if self.route.brightness() {
            let v = self.request(65, None)?;
            s = s.with(
                Setting::Brightness,
                Input::range(v.into(), 0..=255, 1, Unit::Level),
            );
        }
        if self.route.pid == 0x0574 {
            if let Ok(muted @ 0..=1) = self.request(0x55, None) {
                s = s.with(Setting::MicrophoneMute, Input::Toggle(muted == 1));
            }
            if let Ok(minutes) = self.request(44, None)
                && let Some(input) = mabel_timeout(minutes)
            {
                s = s.with(Setting::SleepTime, input);
            }
        }
        Ok(s)
    }
    pub fn change(&mut self, s: &Settings, key: Setting) -> Result<(), Error> {
        self.online()?;
        match key {
            Setting::GameChatBalance => self.balance(Some(level(s, key, 20)?))?,
            Setting::Sidetone => self.request(25, Some(level(s, key, 15)?))?,
            Setting::MicrophoneMute if self.route.pid == 0x0574 => self.request(
                0x55,
                Some(u8::from(s.is_on(key).ok_or(Error::UnexpectedReply)?)),
            )?,
            Setting::SleepTime if self.route.pid == 0x0574 => {
                let minutes = level(s, key, 60)?;
                mabel_timeout(minutes).ok_or(Error::UnexpectedReply)?;
                self.request(44, Some(minutes))?
            }
            Setting::Brightness if self.route.brightness() => {
                self.request(65, Some(level(s, key, 255)?))?
            }
            _ => return Err(Error::OtherModel),
        };
        Ok(())
    }
}

fn mabel_timeout(minutes: u8) -> Option<Input> {
    use ngine_core::device::Choice;
    let choices = [
        (0, ngine_core::t!("device.off")),
        (5, "5 min"),
        (15, "15 min"),
        (30, "30 min"),
        (45, "45 min"),
        (60, "60 min"),
    ];
    let n = u32::from(minutes);
    choices
        .iter()
        .any(|(m, _)| *m == n)
        .then(|| Input::choice(n, &Choice::list(&choices)))
}

pub(crate) fn chatmix_sources() -> Vec<(String, String)> {
    ngine_core::hid::usb_instances()
        .iter()
        .filter_map(|usb| {
            let model = crate::detect::model(usb)?;
            if usb.pid == 0x053e {
                return Some((usb.id.clone(), format!("Razer {} · 1 / 2", model.name)));
            }
            Route::for_pid(usb.pid)?
                .mixer()
                .then(|| (usb.id.clone(), format!("Razer {}", model.name)))
        })
        .collect()
}
pub(crate) fn chatmix(instance: &str) -> Option<i16> {
    reader(instance)?()
}

pub(crate) fn reader(instance: &str) -> Option<ngine_core::device::balance::Reader> {
    let usb = ngine_core::hid::usb_instances()
        .into_iter()
        .find(|usb| usb.id == instance)?;
    crate::detect::model(&usb)?;
    let _turn = bus(instance).ok()?;
    let id = instance.to_owned();
    #[cfg(windows)]
    if usb.pid == 0x053e {
        let path = crate::settings::connection::collection_path(0x053e, instance, |info| {
            info.path()
                .to_str()
                .ok()
                .and_then(hid::report_shape)
                .is_some_and(|s| s.input == 16 && s.reports.contains(&('i', 9)))
        })
        .ok()?;
        let input = hid::Requests::open_checked(&path, Some(instance)).ok()?;
        return Some(Box::new(move || {
            let _turn = bus(&id).ok()?;
            let mut status = [0; 16];
            status[0] = 9;
            input.input(&mut status).ok()?;
            faders(&status)
        }));
    }
    let route = Route::for_pid(usb.pid)?;
    if !route.mixer() {
        return None;
    }
    let mut device = route.open(instance).ok()?;
    Some(Box::new(move || {
        let _turn = bus(&id).ok()?;
        Some((i16::from(device.balance(None).ok()?) - 10) * 10)
    }))
}

#[cfg(any(test, windows))]
fn faders(status: &[u8]) -> Option<i16> {
    if status.len() != 16 || status[0] != 9 {
        return None;
    }
    let level = |n: usize| {
        if status[2] & (1 << n) != 0 {
            0
        } else {
            i32::from(status[3 + n])
        }
    };
    let (a, b) = (level(0), level(1));
    // Relative levels avoid guessing whether the raw scale is 0–100 or
    // 0–255. Two silent channels are not a command to recenter the mix.
    ((b - a) * 100).checked_div(a.max(b)).map(|n| n as i16)
}

pub(crate) fn mabel(instance: &str) -> Option<Box<dyn Output>> {
    let _turn = bus(instance).ok()?;
    let mut device = Route::for_pid(0x0574)?.open(instance).ok()?;
    device.online().ok()?;
    if RINGS.lock().unwrap().contains(instance) {
        device.request(0x43, Some(0)).ok()?;
        RINGS.lock().unwrap().remove(instance);
    }
    Some(Box::new(Ring {
        id: instance.to_owned(),
        device,
        claimed: false,
    }))
}

static RINGS: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());
struct Ring {
    id: String,
    device: Headset,
    claimed: bool,
}
impl Drop for Ring {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
fn row(colors: &[Rgb]) -> Result<Packet, Error> {
    if colors.len() != 6 {
        return Err(Error::UnexpectedReply);
    }
    let mut p = [0; 64];
    p[..10].copy_from_slice(&[2, 0, 96, 0, 0, 0, 24, 15, 3, 128]);
    p[14] = 5;
    for (out, Rgb(r, g, b)) in p[15..33].as_chunks_mut::<3>().0.iter_mut().zip(colors) {
        out.copy_from_slice(&[*r, *g, *b]);
    }
    Ok(p)
}
impl Output for Ring {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let p = row(&frame.zones)?;
        let _turn = bus(&self.id)?;
        if !self.claimed {
            self.device.online()?;
            self.claimed = true;
            self.device.request(0x43, Some(1))?;
        }
        send(&self.device.device, &p, false)
    }
    fn release(&mut self) -> Result<(), Error> {
        if self.claimed {
            let _turn = bus(&self.id)?;
            RINGS.lock().unwrap().insert(self.id.clone());
            self.device.online()?;
            self.device.request(0x43, Some(0))?;
            RINGS.lock().unwrap().remove(&self.id);
            self.claimed = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixer_faders_respect_mutes_and_do_not_map_silence_to_center() {
        let mut status = [0; 16];
        status[0] = 9;
        assert_eq!(faders(&status), None);
        status[3..7].copy_from_slice(&[50, 50, 255, 90]);
        assert_eq!(faders(&status), Some(0));
        status[2] = 1;
        assert_eq!(faders(&status), Some(100));
        status[2] = 2;
        assert_eq!(faders(&status), Some(-100));
        status[2] = 3;
        assert_eq!(faders(&status), None);
        assert_eq!(faders(&status[..7]), None);
    }
    #[test]
    fn balance_variants_reject_events_and_bad_checksums() {
        for pid in [0x0567, 0x0568, 0x056b, 0x056c, 0x0577, 0x0588, 0x101e] {
            let m = Route::for_pid(pid).unwrap();
            let op = if matches!(pid, 0x056b | 0x056c | 0x0588) {
                0xe5
            } else {
                0x5c
            };
            let get = m.request(1, op, None);
            let set = m.request(1, op, Some(0));
            assert_eq!(set[10], if op == 0xe5 { 0xe4 } else { 0xdc });
            let mut reply = get;
            reply[1] = 2;
            reply[6] = 5;
            reply[11] = 1;
            reply[12] = 1;
            reply[13] = 10;
            reply[62] = xor(&reply[..62]);
            assert_eq!(m.parse(&get, &reply), Ok(10));
            reply[13] = 11;
            assert!(m.parse(&get, &reply).is_err());
            reply[11] = 2;
            reply[62] = xor(&reply[..62]);
            assert!(m.parse(&get, &reply).is_err());
        }
    }
    #[test]
    fn mabel_mic_and_idle_commands_are_distinct_from_volume() {
        let m = Route::for_pid(0x0574).unwrap();
        assert_eq!(m.request(1, 0x55, Some(1))[9..14], [128, 0xe9, 0, 1, 1]);
        assert_eq!(m.request(1, 44, Some(45))[9..14], [128, 0xac, 0, 1, 45]);
        for n in 0..=255 {
            assert_eq!(
                mabel_timeout(n).is_some(),
                matches!(n, 0 | 5 | 15 | 30 | 45 | 60)
            );
        }
    }

    #[test]
    fn mabel_six_leds_have_no_packet_checksum() {
        let mut rgb = [Rgb(0, 0, 0); 6];
        rgb[0] = Rgb(1, 2, 3);
        rgb[5] = Rgb(10, 11, 12);
        let p = row(&rgb).unwrap();
        assert_eq!(p[6..15], [24, 15, 3, 128, 0, 0, 0, 0, 5]);
        assert_eq!(p[15..18], [1, 2, 3]);
        assert_eq!(p[30..33], [10, 11, 12]);
        assert_eq!(p[62], 0);
        assert!(row(&rgb[..5]).is_err());
    }
}
