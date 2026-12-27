//! Klawiatury sprzed HID++ 2.0. Dostęp wyłącznie do kolekcji z raportami
//! modelu. Połączenie LED/LCD nie nasłuchuje zwykłych klawiszy.
use lifengine_core::{
    VENDOR,
    catalog::{Product, Protocol},
    gadget::{Button, Effect, Gadget, Kind},
};
use ngine_core::{
    device::{Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::{self, HidDevice},
};
use std::sync::Mutex;
mod g19;
mod keys;
mod lcd;
pub use keys::Keys;
pub use lcd::{register_screen, screens_start, screens_stop};

const G13: u16 = 0xc21c;
const G15: u16 = 0xc222;
const G11: u16 = 0xc225;
const V2: u16 = 0xc227;
const G19: u16 = g19::PID;
const G110: u16 = 0xc22b;
const G510: u16 = 0xc22d;
const G510_AUDIO: u16 = 0xc22e;
const G105: u16 = 0xc248;
const G710: u16 = 0xc24d;

#[derive(Clone)]
pub struct Board {
    pid: u16,
    id: String,
}

pub fn conflict() -> bool {
    crate::system::processes()
        .iter()
        .any(|name| crate::system::controls_devices(name) || name == "signalrgb.exe")
}

impl Board {
    pub fn new(pid: u16, id: String) -> Option<Self> {
        (Product::find(pid)?.protocol == Protocol::GamePanel && !id.is_empty())
            .then_some(Self { pid, id })
    }
    pub fn gadget(&self) -> Gadget {
        let keys = match self.pid {
            G13 => 22,
            G19 | G110 => 12,
            G105 | G710 | V2 => 6,
            _ => 18,
        };
        let mut g = Gadget {
            name: Product::find(self.pid).unwrap().name.into(),
            kind: Kind::Keyboard,
            id: format!(
                "{:04X}-gamepanel",
                if self.pid == G510_AUDIO {
                    G510
                } else {
                    self.pid
                }
            ),
            buttons: (0..keys)
                .map(|number| Button {
                    number,
                    name: format!("G{}", number + 1),
                })
                .collect(),
            banks: 3,
            ..Default::default()
        };
        if self.rgb().is_some() {
            g.volatile_rgb = true;
            g.effects = vec![Effect::Solid];
            g.zones = vec![0];
        }
        g.bind(&self.id, lifengine_core::hidpp::WIRED, 0);
        g
    }

    fn rgb(&self) -> Option<(u8, usize)> {
        match self.pid {
            G13 | G110 => Some((7, 5)),
            G19 => Some((7, 4)),
            G510 | G510_AUDIO => Some((5, 4)),
            _ => None,
        }
    }

    fn indicator(&self) -> (u8, usize) {
        match self.pid {
            G11 | G15 | V2 => (2, 4),
            G13 => (5, 5),
            G19 => (5, 2),
            G510 | G510_AUDIO => (4, 2),
            _ => (6, 2),
        }
    }

    /// Kontroler na jednym USB może udostępniać wiele kolekcji. Raporty
    /// klawiszy G, diod i LCD sprawdzamy niezależnie.
    fn open(&self, kind: char, id: u8) -> Result<HidDevice, Error> {
        self.open_among(kind, id, &hid::survey())
    }

    fn open_among(
        &self,
        kind: char,
        id: u8,
        interfaces: &[hid::Interface],
    ) -> Result<HidDevice, Error> {
        let mut found = interfaces.iter().filter(|i| {
            i.vid == VENDOR
                && i.pid == self.pid
                && i.instance.as_deref() == Some(&self.id)
                && i.usage_page >= 0xff00
                && i.shape.reports.contains(&(kind, id))
                && (kind != 'o' || i.shape.output == 992)
        });
        let one = found.next().ok_or(Error::Unavailable)?;
        if found.next().is_some() {
            return Err(Error::Ambiguous);
        }
        hid::open_instance_path(&one.path, &self.id).map_err(|_| Error::Unavailable)
    }

    pub fn screen(&self) -> bool {
        matches!(self.pid, G13 | G15 | V2 | G510 | G510_AUDIO)
    }

    fn read_settings(&self, device: &HidDevice) -> Result<Settings, Error> {
        let (id, len) = self.indicator();
        let data = report(device, id, len)?;
        let mut state = state(self.pid, &data)?;
        if self.pid == G710 {
            let white = report(device, 8, 3)?;
            add_white(&mut state, white[1], white[2])?;
        }
        if self.screen() && self.open('o', 3).is_ok() {
            state = state.with(Setting::ScreenClock, Input::Toggle(lcd::running(&self.id)));
        }
        Ok(state)
    }
}

fn report(device: &HidDevice, id: u8, length: usize) -> Result<Vec<u8>, Error> {
    let mut buffer = vec![0; length];
    buffer[0] = id;
    let n = device
        .get_feature_report(&mut buffer)
        .map_err(|_| Error::Unavailable)?;
    if n < length || buffer[0] != id {
        return Err(Error::UnexpectedReply);
    }
    Ok(buffer)
}

fn led_bit(pid: u16, i: u8) -> u8 {
    match pid {
        G19 | G510 | G510_AUDIO => 0x80 >> i,
        G710 => 0x10 << i,
        _ => 1 << i,
    }
}

fn brightness(value: u8, max: u32) -> Input {
    Input::range(value.into(), 0..=max, 1, Unit::Level)
}
fn add_white(s: &mut Settings, wasd: u8, keys: u8) -> Result<(), Error> {
    if wasd > 4 || keys > 4 {
        return Err(Error::UnexpectedReply);
    }
    *s = s
        .clone()
        .with(Setting::Brightness, brightness(keys, 4))
        .with(Setting::WasdBrightness, brightness(wasd, 4));
    Ok(())
}

fn state(pid: u16, data: &[u8]) -> Result<Settings, Error> {
    let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
    let mask = if matches!(pid, G11 | G15 | V2) {
        if data[1] > 2 || (pid != G11 && data[2] > 2) {
            return Err(Error::UnexpectedReply);
        }
        s = s.with(Setting::Brightness, brightness(data[1], 2));
        if pid != G11 {
            s = s.with(Setting::ScreenBrightness, brightness(data[2], 2));
        }
        !data[3]
    } else {
        data[1]
    };
    for i in 0..4 {
        s = s.with(
            Setting::ProfileLight(i + 1),
            Input::Toggle(mask & led_bit(pid, i) != 0),
        );
    }
    Ok(s)
}

fn changes(pid: u16, mask: u8, before: &Settings, after: &Settings) -> Result<Vec<Vec<u8>>, Error> {
    use Setting::*;
    let changed = after.changed_from(before);
    let number = |key, max| {
        after
            .number(key)
            .filter(|n| *n <= max)
            .map(|n| n as u8)
            .ok_or(Error::UnexpectedReply)
    };
    let mut orders = vec![];
    if changed.iter().any(|s| matches!(s, ProfileLight(_))) {
        let mut value = mask;
        for i in 0..4 {
            let bit = led_bit(pid, i);
            if after
                .is_on(ProfileLight(i + 1))
                .ok_or(Error::UnexpectedReply)?
            {
                value |= bit
            } else {
                value &= !bit
            }
        }
        orders.push(match pid {
            G11 | G15 | V2 => vec![2, 4, !value, 0],
            G13 => vec![5, value, 0, 0, 0],
            G19 => vec![5, value],
            G510 | G510_AUDIO => vec![4, value],
            G105 | G710 => vec![6, value],
            _ => return Err(Error::OtherModel),
        });
    }
    if pid == G710 && (changed.contains(&Brightness) || changed.contains(&WasdBrightness)) {
        orders.push(vec![8, number(WasdBrightness, 4)?, number(Brightness, 4)?]);
    }
    if matches!(pid, G11 | G15 | V2) && changed.contains(&Brightness) {
        orders.push(vec![2, 1, number(Brightness, 2)?, 0]);
    }
    if matches!(pid, G15 | V2) && changed.contains(&ScreenBrightness) {
        orders.push(vec![2, 2, number(ScreenBrightness, 2)? << 4, 0]);
    }
    Ok(orders)
}

static BUS: Mutex<()> = Mutex::new(());
impl Connection for Board {
    fn read(&self) -> Result<Settings, Error> {
        let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if self.pid == G110 || conflict() || ngine_core::openrgb::external_active() {
            return Err(Error::Unavailable);
        }
        self.read_settings(&self.open('f', self.indicator().0)?)
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let _lock = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if self.pid == G110 || conflict() || ngine_core::openrgb::external_active() {
            return Err(Error::Unavailable);
        }
        let (id, len) = self.indicator();
        let device = self.open('f', id)?;
        if &self.read_settings(&device)? != before {
            return Err(Error::ChangedMeanwhile);
        }
        let mask = if id == 2 {
            0
        } else {
            report(&device, id, len)?[1]
        };
        for order in changes(self.pid, mask, before, after)? {
            hid::send(&device, &order, true).map_err(|_| Error::Unavailable)?;
        }
        let clock = Setting::ScreenClock;
        if self.screen() && after.is_on(clock) != before.is_on(clock) {
            lcd::set(self, after.is_on(clock).ok_or(Error::UnexpectedReply)?)?;
        }
        self.read_settings(&device)?.confirm(before, after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    #[test]
    fn gamepanel_led_masks_preserve_neighbours_and_brightness() {
        for (pid, mask) in [(G13, 1), (G510, 128), (G710, 16), (G105, 1)] {
            let s = state(pid, &[0, 0]).unwrap();
            let mut next = s.clone();
            assert!(next.set(Setting::ProfileLight(1), Value::Toggle(true)));
            assert_eq!(
                changes(pid, 2, &s, &next).unwrap()[0][1],
                mask | if pid == G710 || pid == G510 { 2 } else { 0 }
            );
        }
        let s = state(G15, &[2, 1, 0, 254]).unwrap();
        let mut next = s.clone();
        assert!(next.set(Setting::ScreenBrightness, Value::Number(2)));
        assert_eq!(changes(G15, 0, &s, &next).unwrap(), [vec![2, 2, 32, 0]]);
        assert_eq!(
            state(G11, &[2, 1, 0, 254])
                .unwrap()
                .value(Setting::ScreenBrightness),
            None
        );
    }
}
