//! Myszy HID++ 1.0, odbiornik C531 i niezależny protokół G400.
//! Nie ruszamy pamięci profili, parowania ani trybu myszy. Zob.
//! docs/logitech-coverage.md.
use lifengine_core::{VENDOR, controls::rate_input};
use ngine_core::{
    device::{Choice, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    dpi_shift::{Held, Source},
    hid::{self, Collection, HidDevice},
    t,
};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

mod g400s;
mod profile;
mod receiver;
#[cfg(test)]
mod tests;

const G400: u16 = 0xc245;
const G5: u16 = 0xc041;
const G9: u16 = 0xc048;
const G500S: u16 = 0xc24e;
const G700S: u16 = 0xc07c;
const C531: u16 = 0xc531;
const DPI: Setting = Setting::DpiStage(1);
const SAMPLES: [u16; 4] = [400, 800, 1800, 3600];
const HZ: [u16; 4] = [1000, 500, 250, 125];
static BUS: Mutex<()> = Mutex::new(());

pub struct Mouse {
    pid: u16,
    id: String,
}
impl Mouse {
    pub fn new(pid: u16, id: String) -> Option<Self> {
        matches!(
            pid,
            G5 | G9 | 0xc066 | 0xc249 | 0xc068 | 0xc06b | G500S | G700S | G400 | 0xc24c | C531
        )
        .then_some(Self { pid, id })
    }

    fn connect(
        &self,
        change: Option<(&Settings, &Settings)>,
        switch: Option<(Option<&Settings>, u8)>,
    ) -> Result<Settings, Error> {
        let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if crate::system::hub_running() || self.id.is_empty() {
            return Err(Error::Unavailable);
        }
        if (switch.is_some() && matches!(self.pid, G400 | 0xc24c | C531))
            || (self.pid == C531 && change.is_some())
        {
            return Err(Error::Unavailable);
        }
        if self.pid == 0xc24c {
            return g400s::connect(&self.id, change);
        }
        if self.pid == G400 {
            return g400(&self.id, change);
        }
        let mut link = self.open()?;
        if self.pid == C531 {
            return receiver::read(&mut link);
        }
        if let Some((shown, number)) = switch {
            profile::select(&mut link, self.pid, shown, number)?;
        }
        if let Some((before, after)) = change {
            write_dpi(&mut link, self.pid, before, after)?;
        }
        let state = read(&mut link, self.pid)?;
        if switch.is_some_and(|(_, number)| state.profiles.map(|p| p.active) != Some(number)) {
            return Err(Error::NotConfirmed);
        }
        match change {
            Some((before, after)) => state.confirm(before, after),
            None => Ok(state),
        }
    }

    fn open(&self) -> Result<Usb, Error> {
        let collection = |usage| {
            Collection {
                vid: VENDOR,
                pid: self.pid,
                interface: Some(1),
                usage_page: 0xff00,
                usage,
            }
            .open(&self.id)
        };
        Ok(Usb {
            short: collection(1)?,
            long: collection(2)?,
        })
    }

    pub fn dpi_shift(self) -> Option<Source> {
        match self.pid {
            G400 => Some(Source::live(400..=3600, std::sync::Arc::new(self))),
            G500S | G700S => Some(Source::new(50..=8200, move |dpi, held| {
                self.shift(dpi, held)
            })),
            _ => None,
        }
    }

    fn shift(&self, dpi: u16, held: &Held) -> Result<(), Error> {
        // Keep the original USB handles for release. No EEPROM directory reads
        // or switching profiles on a key press, only two short register queries.
        let (mut link, profile, old, target) = {
            let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
            if crate::system::hub_running() {
                return Err(Error::Unavailable);
            }
            let mut link = self.open()?;
            let (profile, old) = live_resolution(&mut link, self.pid)?;
            let target = ((dpi + 25) / 50) * 50;
            if !held.down() || old == target {
                return Ok(());
            }
            // A timed-out acknowledgement can still mean the device changed.
            if let Err(error) = set_live(&mut link, target)
                && live_resolution(&mut link, self.pid)? != (profile, target)
            {
                return Err(error);
            }
            (link, profile, old, target)
        };
        if !held.wait() {
            return Ok(());
        }
        let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if !crate::system::hub_running()
            && live_resolution(&mut link, self.pid)? == (profile, target)
        {
            set_live(&mut link, old)?;
            if current(&mut link, self.pid)? != (old, old) {
                return Err(Error::NotConfirmed);
            }
        }
        Ok(())
    }
}

impl Connection for Mouse {
    fn read(&self) -> Result<Settings, Error> {
        self.connect(None, None)
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.connect(Some((before, after)), None)
    }
    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.connect(None, Some((None, number)))
    }
    fn select_profile_from(&self, shown: &Settings, number: u8) -> Result<Settings, Error> {
        self.connect(None, Some((Some(shown), number)))
    }
}

trait Port {
    fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error>;
    fn get(&mut self, long: bool, key: u8, a: u8, b: u8) -> Result<Vec<u8>, Error> {
        self.request(&[16, 0, if long { 0x83 } else { 0x81 }, key, a, b, 0])
    }
}
struct Usb {
    short: HidDevice,
    long: HidDevice,
}

fn matches_answer(sent: &[u8], r: &[u8]) -> Option<Result<Vec<u8>, Error>> {
    if r.starts_with(&[16, sent[1], 0x8f, sent[2], sent[3]]) {
        return Some(Err(Error::UnexpectedReply));
    }
    let (id, needed) = if sent[2] == 0x83 { (17, 20) } else { (16, 7) };
    if !r.starts_with(&[id, sent[1], sent[2], sent[3]]) {
        return None;
    }
    Some(
        r.get(4..needed)
            .map(|p| p.to_vec())
            .ok_or(Error::UnexpectedReply),
    )
}

impl Port for Usb {
    fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
        let target = if frame[0] == 16 {
            &self.short
        } else {
            &self.long
        };
        hid::send(target, frame, false).map_err(|_| Error::Unavailable)?;
        let started = Instant::now();
        let mut data = [0; 20];
        let (first, second) = if frame[2] == 0x83 {
            (&self.long, &self.short)
        } else {
            (&self.short, &self.long)
        };
        while started.elapsed() < Duration::from_millis(220) {
            for (device, timeout) in [(first, 8), (second, 0)] {
                let n = device
                    .read_timeout(&mut data, timeout)
                    .map_err(|_| Error::Unavailable)?;
                if let Some(answer) = matches_answer(frame, &data[..n]) {
                    return answer;
                }
            }
        }
        Err(Error::Unavailable)
    }
}

fn dpi(pid: u16, code: u16) -> Option<u16> {
    match (pid, code) {
        (G5, 0x80..=0x83) => Some([400, 800, 1600, 2000][usize::from(code - 0x80)]),
        (G9, 0x80..=0x8f) => Some((code - 0x7f) * 200),
        (G500S | G700S, 1..=164) => Some(code * 50),
        (0xc066, 1..=110) => Some(200 + code * 50),
        (0xc068 | 0xc06b | 0xc249, 1..=242) => {
            Some(((u32::from(code) * 2353 + 1250) / 2500 * 25) as u16)
        }
        _ => None,
    }
}

fn current(link: &mut dyn Port, pid: u16) -> Result<(u16, u16), Error> {
    let d = link.get(pid != G9, 0x63, 0, 0)?;
    let (x, y) = match d.as_slice() {
        [v, ..] if pid == G9 => (u16::from(*v), u16::from(*v)),
        [a, b, c, d, ..] => (u16::from_le_bytes([*a, *b]), u16::from_le_bytes([*c, *d])),
        _ => return Err(Error::UnexpectedReply),
    };
    let x = dpi(pid, x).ok_or(Error::UnexpectedReply)?;
    let y = if y == 0 && !matches!(pid, G500S | G700S) {
        x
    } else {
        dpi(pid, y).ok_or(Error::UnexpectedReply)?
    };
    Ok((x, y))
}

fn read(link: &mut dyn Port, pid: u16) -> Result<Settings, Error> {
    let mut state = Settings::new(Storage::UntilReconnected, Origin::Device);
    if let Ok((x, y)) = current(link, pid) {
        if matches!(pid, G500S | G700S) && x == y {
            state = state.with(DPI, Input::range(x.into(), 50..=8200, 50, Unit::Dpi));
            state.notice = Some(t!("life.live_dpi"));
        } else {
            state.details.push(("DPI".into(), format!("{x} × {y}")));
        }
    }
    if let Ok(rate) = link.get(false, 0x64, 0, 0)
        && let Some(ms @ 1..=8) = rate.first().copied()
    {
        state.details.push((
            Setting::PollingRate.label(),
            format!("{} Hz", 1000 / u16::from(ms)),
        ));
    }
    if matches!(pid, 0xc06b | G700S) {
        receiver::add_battery(link, &mut state);
    }
    if pid != G5 {
        profile::append(link, pid, &mut state);
    }
    if state.details.is_empty() && state.is_empty() {
        return Err(Error::UnexpectedReply);
    }
    Ok(state)
}

fn write_dpi(
    link: &mut dyn Port,
    pid: u16,
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    if !matches!(pid, G500S | G700S) || after.changed_from(before) != [DPI] {
        return Err(Error::Unavailable);
    }
    let wanted = after
        .number(DPI)
        .filter(|n| (50..=8200).contains(n) && n % 50 == 0)
        .ok_or(Error::UnexpectedReply)?;
    let (x, y) = current(link, pid)?;
    if x != y || Some(u32::from(x)) != before.number(DPI) {
        return Err(Error::ChangedMeanwhile);
    }
    set_live(link, wanted as u16)
}

fn live_resolution(link: &mut dyn Port, pid: u16) -> Result<([u8; 3], u16), Error> {
    let profile = link.get(false, 0x0f, 0, 0)?;
    if !matches!(profile.as_slice(), [0, 0..=4, 0] | [1, 2..=31, 0]) {
        return Err(Error::EmptyProfile);
    }
    let (x, y) = current(link, pid)?;
    if x != y {
        return Err(Error::Unavailable);
    }
    Ok(([profile[0], profile[1], profile[2]], x))
}

fn set_live(link: &mut dyn Port, dpi: u16) -> Result<(), Error> {
    let code = (dpi / 50) as u8;
    let mut packet = [0; 20];
    packet[..8].copy_from_slice(&[17, 0, 0x82, 0x63, code, 0, code, 0]);
    link.request(&packet)?;
    Ok(())
}

fn g400(id: &str, change: Option<(&Settings, &Settings)>) -> Result<Settings, Error> {
    let mut found = hid::survey().into_iter().filter(|i| {
        i.vid == VENDOR
            && i.pid == G400
            && i.number == 1
            && i.instance.as_deref() == Some(id)
            && [0x20, 0x8e]
                .iter()
                .all(|n| i.shape.reports.contains(&('f', *n)))
    });
    let i = found.next().ok_or(Error::Unavailable)?;
    if found.next().is_some() {
        return Err(Error::Ambiguous);
    }
    let device = hid::open_instance_path(&i.path, id).map_err(|_| Error::Unavailable)?;
    let feature = |key| -> Result<u8, Error> {
        let mut r = [key, 0];
        let n = device
            .get_feature_report(&mut r)
            .map_err(|_| Error::Unavailable)?;
        if n != 2 || r[0] != key {
            return Err(Error::UnexpectedReply);
        }
        Ok(r[1])
    };
    let read = || g400_state(feature(0x20)?, feature(0x8e)?);
    let state = read()?;
    let Some((before, after)) = change else {
        return Ok(state);
    };
    if state != *before {
        return Err(Error::ChangedMeanwhile);
    }
    let packets = after
        .changed_from(before)
        .into_iter()
        .map(|key| g400_packet(key, after))
        .collect::<Result<Vec<_>, _>>()?;
    for packet in packets {
        hid::send(&device, &packet, true).map_err(|_| Error::Unavailable)?;
    }
    read()?.confirm(before, after)
}

fn g400_packet(setting: Setting, s: &Settings) -> Result<[u8; 2], Error> {
    let (id, base, options) = match setting {
        DPI => (0x8e, 3, &SAMPLES),
        Setting::PollingRate => (0x20, 0, &HZ),
        _ => return Err(Error::Unavailable),
    };
    let pos = options
        .iter()
        .position(|v| Some(u32::from(*v)) == s.number(setting))
        .ok_or(Error::UnexpectedReply)?;
    Ok([id, base + pos as u8])
}

fn g400_state(rate: u8, code: u8) -> Result<Settings, Error> {
    let hz = HZ.get(rate as usize).ok_or(Error::UnexpectedReply)?;
    let mut s = Settings::new(Storage::UntilReconnected, Origin::Device)
        .with(Setting::PollingRate, rate_input(&HZ, *hz));
    if code == 7 {
        s.details.push(("DPI".into(), "3600 🔒".into()));
    } else {
        let dpi = SAMPLES
            .get(code.wrapping_sub(3) as usize)
            .ok_or(Error::UnexpectedReply)?;
        let options = Choice::list(&[
            (400, "400 DPI"),
            (800, "800 DPI"),
            (1800, "1800 DPI"),
            (3600, "3600 DPI"),
        ]);
        s = s.with(DPI, Input::choice((*dpi).into(), &options));
    }
    Ok(s)
}
