//! ROCCAT Air, Elo, Torch i stacja dokująca. Rozróżniamy protokoły
//! z oddaniem trybu oraz te, w których można jedynie zgasić ostatnią klatkę.
mod live;
#[cfg(test)]
mod tests;

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    lights::{Output, Shape, Spot},
    protocols::reports::{Place, Port},
    t,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use super::{Family, locked, xp_air};
use crate::talk_to;

const AIR_DELAY: Duration = Duration::from_millis(75);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    XpCable,
    XpReceiver,
    BurstCable,
    BurstReceiver,
    Dock,
    EloUsb,
    EloAir,
    SynAir,
    Torch,
}

const fn vendor_pages(usage: Option<u16>) -> [(u16, Option<u16>); 256] {
    let mut list = [(0, usage); 256];
    let mut i = 0;
    while i < list.len() {
        list[i].0 = 0xff00 + i as u16;
        i += 1;
    }
    list
}

const VENDOR: [(u16, Option<u16>); 256] = vendor_pages(None);
const DOCK: [(u16, Option<u16>); 256] = vendor_pages(Some(1));
const BURST: [(u16, Option<u16>); 256] = vendor_pages(Some(0xff00));

impl Product {
    pub fn shape(self) -> Shape {
        let points: &[(f32, f32)] = match self {
            Self::XpCable | Self::XpReceiver => &[
                (0.5, 0.2),
                (0.2, 0.35),
                (0.8, 0.35),
                (0.2, 0.77),
                (0.8, 0.77),
            ],
            Self::BurstCable | Self::BurstReceiver => {
                &[(0.5, 0.2), (0.2, 0.3), (0.8, 0.3), (0.5, 0.8)]
            }
            Self::Dock => &[(0.18, 0.8), (0.18, 0.2), (0.82, 0.2), (0.82, 0.8)],
            Self::SynAir => &[(0.5, 0.25), (0.5, 0.75)],
            _ => &[(0.5, 0.5)],
        };
        Shape::zones(points.iter().map(|&(x, y)| Spot::new(x, y)))
    }

    pub fn note(self) -> &'static str {
        match self {
            Self::XpReceiver => t!("roccat.xp_receiver"),
            Self::XpCable => t!("roccat.xp_cable"),
            Self::BurstCable | Self::BurstReceiver => t!("roccat.burst"),
            _ => t!("roccat.off_on_release"),
        }
    }

    fn place(self) -> Place {
        match self {
            Self::XpCable | Self::XpReceiver => xp_air::PLACE,
            Self::BurstCable | Self::BurstReceiver => Place {
                interface: Some(2),
                usages: &BURST,
            },
            Self::EloUsb | Self::Torch => Place {
                interface: Some(3),
                usages: &VENDOR,
            },
            Self::Dock => Place {
                interface: Some(0),
                usages: &DOCK,
            },
            Self::SynAir | Self::EloAir => Place {
                interface: Some(0),
                usages: &VENDOR,
            },
        }
    }

    pub fn connection(self, usb: &UsbInstance) -> Option<Arc<dyn Connection>> {
        Some(match self {
            Self::XpCable | Self::XpReceiver => talk_to(
                xp_air::Air {
                    receiver: self == Self::XpReceiver,
                    instance: usb.id.clone(),
                },
                usb,
            ),
            Self::EloAir | Self::SynAir => talk_to(
                Headset {
                    model: self,
                    minutes: Mutex::new(None),
                },
                usb,
            ),
            _ => return None,
        })
    }

    pub fn output(self, usb: &UsbInstance) -> Result<Box<dyn Output>, Error> {
        if ngine_core::openrgb::external_active() {
            return Err(Error::Unavailable);
        }
        let port = Box::new(self.place().open(usb)?);
        Ok(Box::new(live::Live::new(
            self,
            port,
            &usb.id,
            ngine_core::openrgb::external_active,
        )))
    }

    fn power(self, port: &mut dyn Port) -> Result<Battery, Error> {
        let (prefix, at) = match self {
            Self::EloAir => (&[0x8a, 7, 6][..], 4),
            Self::SynAir => (&[0xa1, 7, 6, 0x20][..], 10),
            _ => return Err(Error::Unavailable),
        };
        // Pierwsze 5–7 odpowiedzi po ponownym połączeniu może mieć
        // nieprawidłowy poziom. Nie przechowujemy ostatniego procentu.
        for _ in 0..8 {
            let mut query = [0; 65];
            query[1..1 + prefix.len()].copy_from_slice(prefix);
            port.send_output(&query)?;
            port.pause(AIR_DELAY);
            for _ in 0..4 {
                let Some(raw) = port.input(0, Duration::from_millis(90))? else {
                    break;
                };
                let data = raw.strip_prefix(&[0]).unwrap_or(&raw);
                match data {
                    [0xe6, 6, 4, _, 0, ..] => return Err(Error::Asleep),
                    [0xe6, 6, 4, ..] | [0xe0, 6, 3, ..] => continue,
                    _ => {}
                }
                if !data.starts_with(&prefix[..3]) {
                    continue;
                }
                let Some(&v) = data.get(at) else {
                    return Err(Error::UnexpectedReply);
                };
                let level = match (self, v) {
                    (Self::EloAir, 0..=4) => v,
                    (Self::SynAir, 1..=5) => v - 1,
                    _ => break,
                };
                return Ok(Battery {
                    percent: level * 25,
                    charging: None,
                });
            }
        }
        Err(Error::Asleep)
    }
}

struct Headset {
    model: Product,
    minutes: Mutex<Option<u32>>,
}

impl Family for Headset {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(self.model.place().open(usb)?))
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        self.model.power(port).map(Some)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let battery = self.model.power(port)?;
        let mut sheet = Settings::new(Storage::UntilReconnected, Origin::Device);
        sheet.battery_percent = Some(battery.percent);
        if self.model == Product::EloAir {
            let last = *locked(&self.minutes);
            sheet.origin = if last.is_some() {
                Origin::Remembered
            } else {
                Origin::Assumed
            };
            sheet.not_reported.push(Setting::SleepTime);
            sheet = sheet.with(
                Setting::SleepTime,
                Input::range(last.unwrap_or(0), 0..=60, 1, Unit::MinutesOrOff),
            );
        }
        Ok(sheet)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        if self.model != Product::EloAir || after.changed_from(before) != [Setting::SleepTime] {
            return Err(Error::NotConfirmed);
        }
        let minutes = after
            .number(Setting::SleepTime)
            .filter(|n| *n <= 60)
            .ok_or(Error::NotConfirmed)?;
        self.model.power(port)?;
        let [hi, lo] = (minutes as u16 * 60).to_be_bytes();
        let mut command = [0; 65];
        command[1..7].copy_from_slice(&[0xa1, 4, 6, 0x54, hi, lo]);
        port.send_output(&command)?;
        port.pause(AIR_DELAY);
        let raw = port
            .input(0, Duration::from_millis(400))?
            .ok_or(Error::NotConfirmed)?;
        if !raw
            .strip_prefix(&[0])
            .unwrap_or(&raw)
            .starts_with(&[0xa1, 4, 6])
        {
            return Err(Error::NotConfirmed);
        }
        *locked(&self.minutes) = Some(minutes);
        Ok(())
    }
}
