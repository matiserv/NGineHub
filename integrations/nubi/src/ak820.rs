//! Two incompatible stock AK820 controllers. The Pro has a write-only group.
//! EVision is enabled only on the documented, checksum-bearing 64-byte revision.
use super::ajazz;
use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription, UsbInstance},
    config::Rgb,
    device::{Battery, Choice, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::lent,
    protocols::reports::{Place, Port},
    t,
};
use ngine_ui::catalogue::{Qualifier, UsbModel};
use std::time::Duration;

pub const NAME: &str = "AJAZZ AK820";
const NAMES: &[&str] = &[
    "AK820",
    "AJAZZ AK820",
    "AK820 Keyboard",
    "AJAZZ AK820 Keyboard",
];
const EVISION: Place = Place {
    interface: Some(1),
    usages: &[(0xff1c, Some(0x92))],
};

pub fn models() -> impl Iterator<Item = UsbModel> {
    NAMES
        .iter()
        .map(|name| UsbModel::new(0x320f, 0x505b).matching(Qualifier::Product(name)))
}
pub fn matches(device: &UsbDescription) -> bool {
    let usb = &device.usb;
    (usb.vid, usb.pid) == (0x320f, 0x505b)
        && !usb.id.is_empty()
        && NAMES.contains(&device.product.as_str())
        && ajazz::interface(usb, 0xff1c, 1, 64, false)
}
fn checksum(bytes: &[u8]) -> u16 {
    bytes.iter().copied().map(u16::from).sum()
}
fn bit(settings: &Settings, key: Setting) -> Result<u8, Error> {
    settings
        .is_on(key)
        .map(u8::from)
        .ok_or(Error::UnexpectedReply)
}
fn level(settings: &Settings, key: Setting, lo: u8, hi: u8) -> Result<u8, Error> {
    settings
        .number(key)
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| (lo..=hi).contains(n))
        .ok_or(Error::UnexpectedReply)
}

pub struct Pro(pub String);
fn group(settings: &Settings) -> Result<[u8; 65], Error> {
    let mut packet = [0; 65];
    packet[2] = 1;
    for (field, key) in packet[3..7].iter_mut().zip([
        Setting::LockWindowsKey,
        Setting::LockAltF4,
        Setting::LockAltTab,
        Setting::ToggleFn,
    ]) {
        *field = bit(settings, key)?;
    }
    packet[7] = level(settings, Setting::SleepTime, 0, 3)?;
    packet[9] = level(settings, Setting::ResponseLevel, 1, 5)?;
    packet[63..].copy_from_slice(&[0xaa, 0x55]);
    Ok(packet)
}
fn apply_group(port: &mut dyn Port, packet: &[u8; 65]) -> Result<(), Error> {
    ajazz::command(port, 0x18, 0, 0, 35)?;
    ajazz::command(port, 0x17, 1, 1, 35)?;
    port.pause(Duration::from_millis(35));
    port.send_feature(packet)?;
    let mut commit = [0; 65];
    commit[1..3].copy_from_slice(&[4, 2]);
    port.pause(Duration::from_millis(35));
    port.send_feature(&commit)?;
    port.pause(Duration::from_millis(35));
    let ack = port.feature(0, 65)?;
    if ack.len() != 65 || ack[0] != 0 || ack[5..7] != checksum(packet).to_le_bytes() {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}
impl Connection for Pro {
    fn read(&self) -> Result<Settings, Error> {
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Assumed);
        for key in [
            Setting::LockWindowsKey,
            Setting::LockAltF4,
            Setting::LockAltTab,
            Setting::ToggleFn,
        ] {
            settings = settings.with(key, Input::Toggle(false));
        }
        let sleep = Choice::list(&[
            (0, t!("device.off")),
            (1, "1 min"),
            (2, "5 min"),
            (3, "30 min"),
        ]);
        Ok(settings
            .with(Setting::SleepTime, Input::choice(2, &sleep))
            .with(
                Setting::ResponseLevel,
                Input::range(2, 1..=5, 1, Unit::Level),
            ))
    }
    fn battery(&self) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let packet = group(after)?;
        if group(before)? == packet {
            return Ok(before.clone());
        }
        let bus = ajazz::turn(&self.0);
        let _lock = bus.lock().map_err(|_| Error::Unavailable)?;
        let _busy = lent::enter(&self.0).map_err(|_| Error::Recorded)?;
        let usb = ajazz::current(&self.0, ajazz::Link::Cable)?;
        let mut port = ajazz::control(&usb)?;
        apply_group(&mut *port, &packet)?;
        let mut state = after.clone();
        state.origin = Origin::Remembered;
        Ok(state)
    }
}

pub struct Wired(pub UsbInstance);
type Config = [u8; 29];
fn exchange(port: &mut dyn Port, op: u8, payload: Option<&Config>) -> Result<Config, Error> {
    let mut tx = [0u8; 64];
    tx[0] = 4;
    tx[3] = op;
    if matches!(op, 5 | 6) {
        tx[4] = 29;
    }
    if let Some(data) = payload {
        tx[8..37].copy_from_slice(data);
    }
    let hash = checksum(&tx[3..]);
    tx[1..3].copy_from_slice(&hash.to_le_bytes());
    port.send_output(&tx)?;
    let rx = port
        .input(4, Duration::from_secs(1))?
        .ok_or(Error::Unavailable)?;
    if rx.len() != 64
        || rx[0] != 4
        || rx[3..7] != tx[3..7]
        || rx[7] != 0
        || rx[1..3] != checksum(&rx[3..]).to_le_bytes()
    {
        return Err(Error::UnexpectedReply);
    }
    rx[8..37].try_into().map_err(|_| Error::UnexpectedReply)
}
const RATES: [u32; 4] = [125, 250, 500, 1000];
fn settings(data: &Config) -> Result<Settings, Error> {
    if data[2] > 4
        || data[3] > 4
        || data[22] > 3
        || data[26] > 3
        || [5, 20, 27].iter().any(|&i| data[i] > 1)
    {
        return Err(Error::OtherModel);
    }
    let rates = Choice::list(&[
        (125, "125 Hz"),
        (250, "250 Hz"),
        (500, "500 Hz"),
        (1000, "1000 Hz"),
    ]);
    Ok(Settings::new(Storage::Device, Origin::Device)
        .with(Setting::LockWindowsKey, Input::Toggle(data[20] != 0))
        .with(Setting::ToggleFn, Input::Toggle(data[27] != 0))
        .with(
            Setting::ResponseLevel,
            Input::range(u32::from(data[26]) + 1, 1..=4, 1, Unit::Level),
        )
        .with(
            Setting::PollingRate,
            Input::choice(RATES[data[22] as usize], &rates),
        )
        .with(
            Setting::Brightness,
            Input::range(data[2].into(), 0..=4, 1, Unit::Level),
        )
        .with(
            Setting::Speed,
            Input::range(4 - u32::from(data[3]), 0..=4, 1, Unit::Level),
        )
        .with(Setting::RandomColour, Input::Toggle(data[5] != 0))
        .with(
            Setting::Colour(1),
            Input::Colour(Rgb(data[6], data[7], data[8])),
        ))
}
fn patch(data: &mut Config, before: &Settings, after: &Settings) -> Result<(), Error> {
    let actual = settings(data)?;
    for key in after.changed_from(before) {
        if actual.value(key) != before.value(key) {
            return Err(Error::ChangedMeanwhile);
        }
        match key {
            Setting::Brightness => data[2] = level(after, key, 0, 4)?,
            Setting::Speed => data[3] = 4 - level(after, key, 0, 4)?,
            Setting::RandomColour => data[5] = bit(after, key)?,
            Setting::Colour(1) => {
                let Rgb(r, g, b) = after.colour(key).ok_or(Error::UnexpectedReply)?;
                data[6..9].copy_from_slice(&[r, g, b]);
            }
            Setting::LockWindowsKey => data[20] = bit(after, key)?,
            Setting::ToggleFn => data[27] = bit(after, key)?,
            Setting::ResponseLevel => data[26] = level(after, key, 1, 4)? - 1,
            Setting::PollingRate => {
                data[22] = RATES
                    .iter()
                    .position(|v| Some(*v) == after.number(key))
                    .ok_or(Error::UnexpectedReply)? as u8
            }
            _ => return Err(Error::Unavailable),
        }
    }
    Ok(())
}
impl Wired {
    fn access(&self, change: Option<(&Settings, &Settings)>) -> Result<Settings, Error> {
        let bus = ajazz::turn(&self.0.id);
        let _lock = bus.lock().map_err(|_| Error::Unavailable)?;
        let _busy = lent::enter(&self.0.id).map_err(|_| Error::Recorded)?;
        if !HardwareSnapshot::default()
            .usb_descriptions()
            .iter()
            .any(|d| d.usb == self.0 && matches(d))
        {
            return Err(Error::OtherModel);
        }
        let mut port = EVISION.open(&self.0)?;
        let raw = exchange(&mut port, 5, None)?;
        if let Some((before, after)) = change {
            let mut next = raw;
            patch(&mut next, before, after)?;
            if raw != next {
                exchange(&mut port, 1, None)?;
                exchange(&mut port, 6, Some(&next))?;
                port.pause(Duration::from_millis(100));
                exchange(&mut port, 2, None)?;
                port.pause(Duration::from_millis(150));
                if exchange(&mut port, 5, None)? != next {
                    return Err(Error::NotConfirmed);
                }
                return settings(&next);
            }
        }
        settings(&raw)
    }
}
impl Connection for Wired {
    fn read(&self) -> Result<Settings, Error> {
        self.access(None)
    }
    fn battery(&self) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.access(Some((before, after)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    #[derive(Default)]
    struct Mock {
        sent: Vec<Vec<u8>>,
        corrupt: bool,
    }

    impl Port for Mock {
        fn pause(&mut self, _: Duration) {}
        fn send_feature(&mut self, packet: &[u8]) -> Result<(), Error> {
            self.sent.push(packet.to_vec());
            Ok(())
        }
        fn feature(&mut self, id: u8, size: usize) -> Result<Vec<u8>, Error> {
            assert_eq!((id, size), (0, 65));
            let mut r = vec![0; 65];
            if self.sent.last().unwrap()[2] == 2 {
                let sum = checksum(&self.sent[self.sent.len() - 2]) + u16::from(self.corrupt);
                r[5..7].copy_from_slice(&sum.to_le_bytes());
            }
            Ok(r)
        }
        fn send_output(&mut self, packet: &[u8]) -> Result<(), Error> {
            self.sent.push(packet.to_vec());
            Ok(())
        }
        fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            assert_eq!(id, 4);
            let mut bytes = self.sent.last().unwrap().clone();
            assert_eq!(bytes.len(), 64);
            bytes[36] ^= u8::from(self.corrupt);
            Ok(Some(bytes))
        }
    }

    #[test]
    fn wired_ignores_corrupt_echo_and_verifies_the_full_payload() {
        let mut bus = Mock::default();
        let data = [0xff; 29];
        assert_eq!(exchange(&mut bus, 6, Some(&data)).unwrap(), data);
        assert_eq!(bus.sent[0][..8], [4, 6, 29, 6, 29, 0, 0, 0]);
        bus.corrupt = true;
        assert!(exchange(&mut bus, 5, None).is_err());
    }

    #[test]
    fn wired_patch_keeps_opaque_and_concurrent_fields() {
        let mut config = [0; 29];
        config[24] = 0xb7;
        let old = settings(&config).unwrap();
        let mut draft = old.clone();
        assert!(draft.set(Setting::PollingRate, Value::Number(500)));
        config[2] = 3;
        let mut expected = config;
        expected[22] = 2;
        patch(&mut config, &old, &draft).unwrap();
        assert_eq!(config, expected);
        assert!(matches!(
            patch(&mut config, &old, &draft),
            Err(Error::ChangedMeanwhile)
        ));
    }
    #[test]
    fn pro_sleep_never_writes_a_flash_command() {
        let old = Pro("test".into()).read().unwrap();
        let data = group(&old).unwrap();
        assert_eq!((data[7], data[9]), (2, 2));
        assert_eq!(checksum(&data), 260);
        assert_eq!(data[63..], [0xaa, 0x55]);
        for corrupt in [false, true] {
            let mut bus = Mock {
                corrupt,
                ..Default::default()
            };
            assert_eq!(apply_group(&mut bus, &data).is_err(), corrupt);
            assert_eq!(bus.sent.len(), 4);
            assert_eq!(&bus.sent[0][1..3], &[4, 0x18]);
            assert_eq!(&bus.sent[1][1..4], &[4, 0x17, 1]);
            assert_eq!(bus.sent[2], data);
            assert_eq!(&bus.sent[3][1..3], &[4, 2]);
        }
    }
}
