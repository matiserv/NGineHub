//! Starsze zestawy USB ASUS z różnymi formatami koloru i baterii.
//! Matryca PID, funkcji oraz źródła w docs/coverage-extra.md.
use super::sleep_time;
use crate::protocols::{Family, link::Link};
use ngine_core::{
    config::Rgb,
    device::{Error, Origin, Setting, Settings, Storage},
    protocols::{
        effects::{Effect, Effects, Paint},
        reports::Port,
    },
    t,
};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Legacy {
    Cetra,
    SpeedNova,
    Clavis,
    Strix,
    StrixReadOnly,
}

#[cfg(test)]
mod tests;

const OFF: Effect = Effect::off(0, || t!("device.light.off"));
const STATIC: Effect = Effect::off(1, || t!("device.light.static")).painted(Paint::Chosen(1));
const BREATH: Effect = Effect::off(2, || t!("device.light.breathing")).painted(Paint::Chosen(1));
const STROBE: Effect = Effect::off(3, || t!("device.light.flicker")).painted(Paint::Chosen(1));
const CYCLE: Effect = Effect::off(4, || t!("device.light.spectrum"));
static FULL: Effects = Effects {
    list: &[OFF, STATIC, BREATH, STROBE, CYCLE],
    brightness: 0..=1,
    speed: 0..=1,
};
static RGB: Effects = Effects {
    list: &[OFF, STATIC, BREATH, CYCLE],
    brightness: 0..=1,
    speed: 0..=1,
};
const SLEEP: &[u8] = &[2, 3, 5, 10, 15, 30];

fn strix(port: &mut dyn Port, timer: bool) -> Result<Settings, Error> {
    let mut request = [0; 64];
    request[..10].copy_from_slice(&[0xff, 8, 0, 0xfd, 4, 0x12, 0xf1, 3, 0x52, 1]);
    for _ in 0..3 {
        port.send_feature(&request)?;
        port.pause(Duration::from_millis(45));
        let reply = port.feature(0xff, 64)?;
        if reply.len() < 23 || reply[0] != 0xff || reply[3] != 0xfe {
            return Err(Error::UnexpectedReply);
        }
        if reply[1] < 0x12 {
            continue;
        }
        if reply[8] != 1 {
            return Err(Error::Asleep);
        }
        let mv = u16::from_le_bytes([reply[11], reply[12]]);
        if !(2500..=5000).contains(&mv) {
            return Err(Error::UnexpectedReply);
        }
        let charging = (1..=4).contains(&reply[10]);
        let thresholds = if charging {
            [3970, 4060, 4110]
        } else {
            [3670, 3760, 3930]
        };
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        settings.battery_percent = Some(
            25 * (1 + thresholds
                .iter()
                .filter(|&&threshold| mv > threshold)
                .count() as u8),
        );
        settings.charging = Some(charging);
        settings
            .details
            .push((t!("asus.battery_voltage").into(), format!("{mv} mV")));
        let seconds = u16::from_le_bytes([reply[21], reply[22]]);
        if timer && let Some(&minutes) = SLEEP.iter().find(|&&min| u16::from(min) * 60 == seconds) {
            settings = settings.with(Setting::SleepTime, sleep_time(minutes, SLEEP));
        }
        return Ok(settings);
    }
    Err(Error::Asleep)
}

impl Legacy {
    fn effects(self) -> &'static Effects {
        if self == Self::Cetra { &RGB } else { &FULL }
    }

    fn set_light(self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        if link.address.report != 0xcc {
            return Err(Error::OtherModel);
        }
        let look = self.effects().look(after);
        let mode = look.effect;
        self.effects().find(mode).ok_or(Error::UnexpectedReply)?;
        let Rgb(r, g, b) = if matches!(mode, 0 | 4) {
            Rgb(0, 0, 0)
        } else {
            look.colours[0]
        };
        let animated = u8::from(matches!(mode, 2 | 4));
        if self == Self::Cetra {
            // Cetra RGB nie odpowiada i nie ma osobnego przełącznika LED.
            for bytes in [
                &[
                    0xcc,
                    0x51,
                    0x28,
                    0,
                    0,
                    mode.max(1),
                    animated,
                    0,
                    255,
                    0,
                    r,
                    g,
                    b,
                ][..],
                &[0xcc, 0x50, 0x55],
            ] {
                let mut packet = [0; 32];
                packet[..bytes.len()].copy_from_slice(bytes);
                link.port.send_output(&packet)?;
            }
        } else {
            link.headset_echo(&[0x51, 0x10, 0, 0, u8::from(mode != 0)])?;
            if mode != 0 {
                match self {
                    Self::Clavis => {
                        link.headset_echo(&[0x51, 0x28, 0, 0, mode, animated, 4, 0, 0, r, g, b])?
                    }
                    Self::SpeedNova => link.headset_echo(&[0x51, 0x28, 0, 0, 1, mode, r, g, b])?,
                    _ => return Err(Error::OtherModel),
                };
                link.headset_echo(&[0x50, 0x55])?;
            }
        }
        Ok(())
    }
}

impl Family for Legacy {
    fn read(&self, link: &mut Link, shown: Option<&Settings>) -> Result<Settings, Error> {
        if matches!(self, Self::Strix | Self::StrixReadOnly) {
            if link.address.report != 0xff {
                return Err(Error::OtherModel);
            }
            return strix(link.port, *self == Self::Strix);
        }
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        if *self == Self::Cetra {
            if let Some(shown) = shown {
                return Ok(shown.clone());
            }
            settings.origin = Origin::Assumed;
            return Ok(RGB.describe(settings, &RGB.usual(1)));
        }
        if *self == Self::SpeedNova {
            let response = link.headset_echo(&[0x12, 7])?;
            let [left, right, case] = [response[5], response[6], response[7]];
            if left > 100 || right > 100 {
                return Err(Error::Asleep);
            }
            settings.battery_percent = Some(left.min(right));
            settings.charging = link.headset_echo(&[0x12, 8]).ok().map(|r| r[4] & 3 != 0);
            for (name, value) in [
                (t!("asus.bud_left"), left),
                (t!("asus.bud_right"), right),
                (t!("asus.bud_case"), case),
            ] {
                if value <= 100 {
                    settings.details.push((name.into(), format!("{value}%")));
                }
            }
        }
        let enabled = link.headset_echo(&[0x12, 0x13])?[4];
        let config = link.headset_echo(&[0x12, 3])?;
        let (mode, start) = if *self == Self::Clavis {
            (config[4], 9)
        } else {
            (config[5], 6)
        };
        let mut look = FULL.usual(if enabled == 0 { 0 } else { mode });
        look.colours[0] = Rgb(config[start], config[start + 1], config[start + 2]);
        Ok(FULL.describe(settings, &look))
    }

    fn apply(&self, link: &mut Link, after: &Settings, changes: &[Setting]) -> Result<(), Error> {
        if *self == Self::Strix && changes == [Setting::SleepTime] && link.address.report == 0xff {
            let minutes = after
                .number(Setting::SleepTime)
                .ok_or(Error::UnexpectedReply)?;
            let &duration = SLEEP
                .iter()
                .find(|&&n| u32::from(n) == minutes)
                .ok_or(Error::UnexpectedReply)?;
            let [lo, hi] = (u16::from(duration) * 60).to_le_bytes();
            let mut packet = [0; 64];
            packet[..12].copy_from_slice(&[0xff, 10, 0, 0xff, 4, 0x12, 0xf1, 5, 0x52, 11, lo, hi]);
            link.port.send_feature(&packet)?;
            link.port.pause(Duration::from_millis(45));
            return Ok(());
        }
        if matches!(self, Self::Cetra | Self::Clavis | Self::SpeedNova)
            && changes
                .iter()
                .all(|s| matches!(s, Setting::Effect | Setting::Colour(1)))
        {
            return self.set_light(link, after);
        }
        Err(Error::Unavailable)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        if matches!(self, Self::Strix | Self::StrixReadOnly) {
            draft
        } else {
            self.effects().reshape(changed, draft)
        }
    }
}
