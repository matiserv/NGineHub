//! Wired vendor collections. A board exposing a QMK collection goes through
//! the VIA path instead. The profile commands are separate from all resets.
mod shark;
#[cfg(test)]
mod tests;
use ngine_core::{
    adapters::UsbInstance,
    device::{Choice, Connection, Error, Input, Origin, Profiles, Setting, Settings, Storage},
    protocols::reports::{Place, Port},
    t,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wire {
    Shark,
    Classic,
    Third,
    Hall,
}

pub const R82: &str = "Attack Shark R82 HE";
pub const X68: &str = "Attack Shark X68 HE";
pub const K85: &str = "Attack Shark K85";

/// Only the cable IDs from the Glorious CORE protocol notes. HE has several
/// non-contiguous revisions. The gaps include wireless dongles.
fn identify(vid: u16, pid: u16) -> Option<(Wire, &'static str)> {
    use Wire::*;
    let (hall, pro, radio) = (
        "Glorious GMMK 3 HE",
        "Glorious GMMK 3 Pro HE",
        "Glorious GMMK 3 Pro HE Wireless",
    );
    Some(match (vid, pid) {
        (0x3151, 0x502d) => (Shark, "RY5088"),
        (0x3151, 0x4015) => (Shark, "YC3121"),
        (0x320f, 0x5044 | 0x5046 | 0x5092 | 0x5093) => (Classic, "Glorious GMMK Pro"),
        (0x320f, 0x5045 | 0x504a) => (Classic, "Glorious GMMK 2 65%"),
        (0x320f, 0x504b | 0x505a) => (Classic, "Glorious GMMK 2 96%"),
        (0x320f, 0x5088) => (Classic, "Glorious GMMK Numpad"),
        (0x342d, 0xe3c5..=0xe3c7 | 0xe3ce..=0xe3d0) => (Third, "Glorious GMMK 3 Pro"),
        (0x342d, 0xe3c8..=0xe3ca | 0xe3d1..=0xe3d3) => (Third, "Glorious GMMK 3"),
        (0x342d, 0xe3cb..=0xe3cd | 0xe3d4..=0xe3d6) => (Third, "Glorious GMMK 3 Pro Wireless"),
        (0x342d, 0xe3d7..=0xe3d9 | 0xe3ec..=0xe3ee) => (Hall, radio),
        (0x342d, 0xe3da..=0xe3dc | 0xe3ef..=0xe3f1) => (Hall, pro),
        (0x342d, 0xe3dd..=0xe3df | 0xe3f2..=0xe3f4) => (Hall, hall),
        (0x3794, 0xb300..=0xb33b) => match pid & 31 {
            0..=2 | 16..=18 => (Hall, pro),
            3..=5 | 19 | 21 | 23 => (Hall, radio),
            6..=8 | 25..=27 => (Hall, hall),
            _ => return None,
        },
        _ => return None,
    })
}

pub fn models() -> impl Iterator<Item = (u16, u16, &'static str)> {
    [
        (0x320f, 0x5044..=0x5093),
        (0x342d, 0xe3c5..=0xe3f4),
        (0x3794, 0xb300..=0xb33b),
    ]
    .into_iter()
    .flat_map(|(vid, pids)| pids.filter_map(move |pid| Some((vid, pid, identify(vid, pid)?.1))))
    .chain([
        (0x3151, 0x502d, R82),
        (0x3151, 0x502d, X68),
        (0x3151, 0x4015, K85),
    ])
}

pub struct Device {
    usb: UsbInstance,
    wire: Wire,
    name: &'static str,
}

impl Device {
    pub fn for_usb(usb: &UsbInstance) -> Option<Self> {
        let (wire, name) = identify(usb.vid, usb.pid)?;
        (!usb.id.is_empty()).then(|| Self {
            usb: usb.clone(),
            wire,
            name,
        })
    }
    pub fn title(&self) -> &'static str {
        self.name
    }
    fn open(&self) -> Result<impl Port, Error> {
        let place = Place {
            interface: None,
            usages: match self.wire {
                Wire::Classic | Wire::Third => &[(0xff01, Some(1))],
                _ => &[(0xffff, Some(2))],
            },
        };
        let port = place.open(&self.usb)?;
        match self.wire {
            Wire::Classic | Wire::Third if matches!(port.feature_size(7), Some(64..=1024)) => {
                Ok(port)
            }
            Wire::Hall | Wire::Shark if port.feature_size(0) == Some(65) => Ok(port),
            _ => Err(Error::OtherModel),
        }
    }

    fn initial(&self, selected: u8) -> Settings {
        let mut s = Settings::new(Storage::Device, Origin::Assumed);
        s.own_name = Some(self.name);
        // No read command. Zero leaves every profile tile unselected.
        s.profiles = Some(Profiles {
            active: selected,
            count: 3,
        });
        s.details
            .push((t!("device.profile").into(), t!("device.layer.index", 1)));
        if self.wire == Wire::Classic || (self.wire == Wire::Hall && selected != 0) {
            let rates = Choice::list(&[
                (125, "125 Hz"),
                (250, "250 Hz"),
                (500, "500 Hz"),
                (1000, "1000 Hz"),
                (2000, "2000 Hz"),
                (4000, "4000 Hz"),
                (8000, "8000 Hz"),
            ]);
            let n = if self.wire == Wire::Hall { 7 } else { 4 };
            let choices = std::sync::Arc::from(&rates[..n]);
            s = s.with(Setting::PollingRate, Input::choice(1000, &choices));
            s.not_reported.push(Setting::PollingRate);
        }
        s
    }
    fn switch(&self, bus: &mut dyn Port, profile: u8) -> Result<Settings, Error> {
        if self.wire == Wire::Shark || !(1..=3).contains(&profile) {
            return Err(Error::Unavailable);
        }
        if self.wire == Wire::Hall {
            bus.send_feature(&packet(&[5, profile - 1, 0]))?;
        } else {
            let mut data = classic(bus)?;
            data[1..4].copy_from_slice(&[1, profile, 1]);
            bus.send_feature(&data)?;
        }
        bus.pause(Duration::from_millis(550));
        Ok(self.initial(profile))
    }
    fn polling(
        &self,
        bus: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<Settings, Error> {
        if before.own_name != Some(self.name)
            || !before.same_profile(after)
            || after.changed_from(before) != [Setting::PollingRate]
        {
            return Err(Error::ChangedMeanwhile);
        }
        let hz = after
            .number(Setting::PollingRate)
            .ok_or(Error::Unavailable)?;
        match self.wire {
            Wire::Classic => {
                let code = (0u8..=3)
                    .find(|n| hz == 1000 >> n)
                    .ok_or(Error::Unavailable)?;
                let mut data = classic(bus)?;
                data[1] = 8;
                data[8] = code;
                data[9] = 1;
                bus.send_feature(&data)?;
            }
            Wire::Hall => {
                let n = before
                    .profiles
                    .map(|p| p.active)
                    .filter(|n| (1..=3).contains(n))
                    .ok_or(Error::Unavailable)?;
                let code = (0u8..=6)
                    .find(|n| hz == 8000 >> n)
                    .ok_or(Error::Unavailable)?;
                bus.send_feature(&packet(&[4, n - 1, code]))?;
            }
            _ => return Err(Error::Unavailable),
        }
        bus.pause(Duration::from_millis(550));
        let mut result = after.clone();
        result.origin = Origin::Remembered;
        Ok(result)
    }
}

fn classic(port: &dyn Port) -> Result<Vec<u8>, Error> {
    let n = port
        .feature_size(7)
        .filter(|v| (64..=1024).contains(v))
        .ok_or(Error::Unavailable)?;
    let mut report = vec![0; n];
    report[0] = 7;
    Ok(report)
}

fn packet(header: &[u8]) -> [u8; 65] {
    let mut bytes = [0; 65];
    bytes[1..=header.len()].copy_from_slice(header);
    bytes[8] = !header.iter().copied().fold(0u8, u8::wrapping_add);
    bytes
}

impl Connection for Device {
    fn read(&self) -> Result<Settings, Error> {
        let mut bus = self.open()?;
        if self.wire == Wire::Shark {
            shark::settings(&mut bus, self.usb.pid, None)
        } else {
            Ok(self.initial(0))
        }
    }
    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let mut bus = self.open()?;
        if self.wire == Wire::Shark {
            shark::settings(&mut bus, self.usb.pid, Some((before, after)))?.confirm(before, after)
        } else {
            self.polling(&mut bus, before, after)
        }
    }
    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.switch(&mut self.open()?, number)
    }
}
