//! Połączenia dźwiękowe Razer. Identyfikator USB wybiera transport, bez
//! prób wysyłania komend różnych rodzin do tej samej słuchawki.
mod barracuda;
mod camy;
#[cfg(any(windows, test))]
pub(crate) mod kraken;
mod legacy;
mod manowar;
pub(crate) mod modern;
mod v4;
use super::connection::{bus, endpoint};
use super::protocol::numbered;
use ngine_core::{
    device::{Battery, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::{self, HidDevice},
};

fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, b| sum ^ b)
}
fn settings() -> Settings {
    Settings::new(Storage::UntilReconnected, Origin::Device)
}
fn with_battery(mut settings: Settings, battery: Battery) -> Settings {
    settings.battery_percent = Some(battery.percent);
    settings.charging = battery.charging;
    settings
}
fn level(s: &Settings, key: Setting, max: u8) -> Result<u8, Error> {
    s.number(key)
        .filter(|n| *n <= u32::from(max))
        .map(|n| n as u8)
        .ok_or(Error::UnexpectedReply)
}
fn send(device: &HidDevice, bytes: &[u8], feature: bool) -> Result<(), Error> {
    hid::send(device, bytes, feature).map_err(|_| Error::Unavailable)
}
pub(super) struct Audio {
    pid: u16,
    id: String,
}
#[cfg(test)]
pub(crate) fn features(pid: u16) -> Vec<String> {
    if let Some(r) = modern::Route::for_pid(pid) {
        let mut v = vec!["battery".into(), "Sidetone".into()];
        if r.mixer() {
            v.push("GameChatBalance".into());
        }
        if r.brightness() {
            v.push("Brightness".into());
        }
        if pid == 0x0574 {
            v.extend(["MicrophoneMute".to_string(), "SleepTime".to_string()]);
        }
        return v;
    }
    if numbered::Route::for_pid(pid).is_some() {
        return numbered::features(pid);
    }
    let names: &[&str] = match pid {
        0x0a02 => &["RGB effects (acknowledgement only)"],
        0x052c if cfg!(windows) => return kraken::features(),
        0x0542 | 0x0543 => &[
            "MicrophoneVolume",
            "MicrophoneMute",
            "HighPassFilter",
            "VolumeLimiter",
        ],
        0x051a => &["battery", "Brightness", "Haptics", "SleepTime", "Sidetone"],
        0x051c => &["battery", "Brightness", "SleepTime", "Sidetone"],
        0x051e | 0x0528 => &["battery", "SleepTime", "Sidetone"],
        0x0520 | 0x053b | 0x053c | 0x0584 => &["Sidetone"],
        0x0533 => &["Brightness", "Haptics"],
        0x0536 | 0x054e => &["battery"],
        0x0550 | 0x0552 => &["battery, voltage fallback"],
        0x0539 | 0x053a | 0x0555 | 0x0583 | 0x0592 | 0x0593 => &["battery", "Sidetone"],
        0x0a61 | 0x0a64 | 0x0a68 | 0x0a6c | 0x0a81 => &["earbud battery"],
        0x05b9 => &["Brightness", "Sidetone"],
        0x05ab | 0x05ad | 0x059f => &["Brightness"],
        _ if legacy::Mode::for_pid(pid).is_some() => &["Brightness"],
        _ => &[],
    };
    names.iter().map(|s| s.to_string()).collect()
}

pub(super) fn supports(pid: u16) -> bool {
    pid == 0x0a02
        || (cfg!(windows) && pid == 0x052c)
        || modern::Route::for_pid(pid).is_some()
        || camy::supports(pid)
        || bridge(pid)
        || legacy::Mode::for_pid(pid).is_some()
        || numbered::Route::for_pid(pid).is_some()
        || v4::Family::from_pid(pid).is_some()
}
fn bridge(pid: u16) -> bool {
    matches!(
        pid,
        0x054e | 0x0550 | 0x0552 | 0x0555 | 0x0583 | 0x0584 | 0x0539..=0x053c
    )
}
impl Audio {
    pub fn new(pid: u16, id: String) -> Option<Self> {
        supports(pid).then_some(Self { pid, id })
    }
    fn open(&self) -> Result<Session, Error> {
        #[cfg(windows)]
        if self.pid == 0x052c {
            return kraken::Port::open(&self.id).map(Session::Kraken);
        }
        if camy::supports(self.pid) {
            return camy::Device::open(self.pid, &self.id).map(Session::Camy);
        }
        if let Some(family) = v4::Family::from_pid(self.pid) {
            return family.open(self.pid, &self.id).map(Session::V4);
        }
        if let Some(route) = numbered::Route::for_pid(self.pid) {
            return route.open(&self.id).map(Session::Numbered);
        }
        if let Some(mode) = legacy::Mode::for_pid(self.pid) {
            return mode.open(self.pid, &self.id).map(Session::Legacy);
        }
        if bridge(self.pid) {
            return barracuda::Bridge::open(self.pid, &self.id).map(Session::Bridge);
        }
        if let Some(route) = modern::Route::for_pid(self.pid) {
            return route.open(&self.id).map(Session::Modern);
        }
        Err(Error::OtherModel)
    }
}
enum Session {
    #[cfg(windows)]
    Kraken(kraken::Port),
    Camy(camy::Device),
    V4(v4::Device),
    Legacy(legacy::Device),
    Numbered(numbered::Device),
    Bridge(barracuda::Bridge),
    Modern(modern::Headset),
}
impl Session {
    fn read(&mut self) -> Result<Settings, Error> {
        match self {
            #[cfg(windows)]
            Self::Kraken(h) => h.read(),
            Self::V4(h) => h.read(),
            Self::Camy(h) => h.read(),
            Self::Legacy(h) => h.read(),
            Self::Numbered(h) => h.read(),
            Self::Modern(h) => h.read(),
            Self::Bridge(h) => h.read(),
        }
    }
    fn change(&mut self, after: &Settings, key: Setting) -> Result<(), Error> {
        match self {
            #[cfg(windows)]
            Self::Kraken(h) => h.change(after, key),
            Self::V4(h) => h.change(after, key),
            Self::Camy(h) => h.change(after, key),
            Self::Legacy(h) => h.change(after, key),
            Self::Numbered(h) => h.change(after, key),
            Self::Modern(h) => h.change(after, key),
            Self::Bridge(h) => h.change(after, key),
        }
    }
}
impl Connection for Audio {
    fn battery(&self) -> Result<Option<Battery>, Error> {
        if self.pid == 0x0a02 {
            return Ok(None);
        }
        let _turn = bus(&self.id)?;
        match self.open()? {
            #[cfg(windows)]
            Session::Kraken(mut h) => h.battery().map(Some),
            Session::V4(mut h) => h.battery(),
            Session::Camy(_) => Ok(None),
            Session::Legacy(h) => h.battery(),
            Session::Numbered(mut h) => h.battery(),
            Session::Modern(mut h) => h.battery().map(Some),
            Session::Bridge(h) => h.battery(),
        }
    }
    fn read(&self) -> Result<Settings, Error> {
        let _turn = bus(&self.id)?;
        if self.pid == 0x0a02 {
            return manowar::read(&self.id);
        }
        self.open()?.read()
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let _local = ngine_core::device::balance::writing(&self.id, before, after);
        let _turn = bus(&self.id)?;
        if self.pid == 0x0a02 {
            return manowar::write(&self.id, before, after);
        }
        let mut io = self.open()?;
        let mut fresh = io.read()?;
        #[cfg(windows)]
        if let Session::Kraken(port) = &mut io {
            port.recall(before, &mut fresh);
        }
        if !fresh.changed_from(before).is_empty() || !before.changed_from(&fresh).is_empty() {
            return Err(Error::ChangedMeanwhile);
        }
        let changes = after.changed_from(before);
        if changes.contains(&Setting::EqualiserPreset)
            && changes
                .iter()
                .any(|k| matches!(k, Setting::EqualiserBand(_)))
        {
            return Err(Error::ChangedMeanwhile);
        }
        for key in changes {
            if fresh.value(key) == after.value(key) {
                continue;
            }
            if fresh.value(key) != before.value(key)
                || !fresh.set(key, after.value(key).ok_or(Error::UnexpectedReply)?)
            {
                return Err(Error::ChangedMeanwhile);
            }
            io.change(after, key)?;
            fresh = io.read().map_err(|_| Error::NotConfirmed)?;
            if fresh.value(key) != after.value(key) {
                return Err(Error::NotConfirmed);
            }
        }
        fresh.confirm(before, after)
    }
}
