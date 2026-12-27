//! Glorious Classic and 4K/8K. Only telemetry comes back from these mice.
//! Keep the proposed values local to this connection and mark the UI accordingly.
use super::{Family, glorious::Wireless, verified_edits};
use ngine_core::{
    config::Rgb,
    device::{
        Battery, Choice, Error, Input, Origin, Profiles, Setting as S, Settings, Storage, Unit,
    },
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::{sync::Mutex, time::Duration};
type Frame = [u8; 65];
fn packet(group: u8, reg: u8, args: &[u8]) -> Frame {
    let mut frame = [0; 65];
    frame[3..7].copy_from_slice(&[2, args.len() as u8, group, reg]);
    frame[7..7 + args.len()].copy_from_slice(args);
    frame
}

#[derive(Default)]
struct Session {
    selected: usize,
    sent: [Option<Settings>; 3],
}
pub struct Glorious {
    pid: u16,
    session: Mutex<Session>,
}
impl Glorious {
    pub fn new(pid: u16) -> Self {
        Self {
            pid,
            session: Mutex::default(),
        }
    }
    fn core2(&self) -> Option<u16> {
        match self.pid {
            0x201b | 0x2035 => Some(0x201b),
            0x201c | 0x2036 => Some(0x201c),
            _ => None,
        }
    }
    fn lighting(&self) -> bool {
        matches!(self.pid,0x2011..=0x2014|0x2022..=0x2025)
    }
    fn validate(&self, port: &mut dyn Port) -> Result<(), Error> {
        if port.feature_size(0) != Some(65) {
            return Err(Error::OtherModel);
        }
        if let Some(pid) = self.core2() {
            let mut query = packet(0, 0x81, &[]);
            query[4] = 3;
            port.send_feature(&query)?;
            port.pause(Duration::from_millis(60));
            let reply = port.feature(0, 65)?;
            if reply.len() < 13
                || reply[1] != 0xa1
                || reply[4] < 6
                || reply[5..7] != [0, 0x81]
                || reply[11..13] != pid.to_be_bytes()
            {
                return Err(Error::OtherModel);
            }
        }
        Ok(())
    }
    fn defaults(&self, bank: u8) -> Settings {
        let high = self.core2().is_some();
        let limit = if high {
            if self.pid >= 0x2035 { 4000 } else { 8000 }
        } else {
            1000
        };
        let count = if high { 6 } else { 4 };
        let mut s = Settings::new(Storage::Device, Origin::Assumed)
            .with(S::PollingRate, mouse::polling_rate(1000, limit))
            .with(
                S::ActiveDpiStage,
                Input::range(2, 1..=count, 1, Unit::Level),
            );
        s.notice = Some(t!("aim.notice.write_only"));
        if high {
            s.profiles = Some(Profiles {
                active: bank,
                count: 3,
            });
            s = s
                .with(S::DpiStageCount, Input::range(4, 1..=6, 1, Unit::Level))
                .with(S::Debounce, Input::range(10, 4..=16, 1, Unit::Milliseconds))
                .with(S::MotionSync, Input::Toggle(true));
        } else {
            s = s
                .with(S::LiftOff, mouse::lift_off(1))
                .with(S::Debounce, Input::range(10, 0..=32, 1, Unit::Milliseconds));
        }
        let colours = [
            Rgb(220, 30, 30),
            Rgb(20, 180, 60),
            Rgb(45, 90, 240),
            Rgb(220, 185, 20),
            Rgb(10, 220, 220),
            Rgb(200, 20, 190),
        ];
        for i in 1..=count as u8 {
            s = s.with(
                S::DpiStage(i),
                mouse::dpi(400 << (i - 1), 100..=if high { 26000 } else { 19000 }, 50),
            );
            if high {
                s = s.with(S::DpiStageColour(i), Input::Colour(colours[i as usize - 1]))
            }
        }
        if self.lighting() {
            s = s
                .with(
                    S::Effect,
                    Input::choice(
                        1,
                        &Choice::list(&[
                            (0, t!("device.light.off")),
                            (1, "Glorious"),
                            (2, t!("device.light.spectrum")),
                            (4, t!("device.light.static")),
                            (5, t!("device.light.breathing")),
                        ]),
                    ),
                )
                .with(S::Speed, Input::range(50, 0..=100, 1, Unit::Percent))
                .with(S::Colour(1), Input::Colour(Rgb(255, 255, 255)));
        }
        s
    }
    fn encode(&self, before: &Settings, draft: &Settings) -> Result<Vec<Frame>, Error> {
        let bank = before.profiles.map_or(1, |p| p.active);
        let high = self.core2().is_some();
        let mut writes = Vec::new();
        let mut stages = false;
        let mut colours = false;
        let mut active = false;
        let mut light = false;
        let number = |key| {
            draft
                .number(key)
                .map(|v| v as u8)
                .ok_or(Error::UnexpectedReply)
        };
        for key in draft.changed_from(before) {
            match key {
                S::DpiStage(_) | S::DpiStageCount => stages = true,
                S::DpiStageColour(_) => colours = true,
                S::ActiveDpiStage => active = true,
                S::PollingRate => {
                    let rate = draft.number(key).ok_or(Error::UnexpectedReply)?;
                    let code = match rate {
                        125 | 250 | 500 | 1000 => (1000 / rate) as u8,
                        2000 | 4000 | 8000 if high => (rate / 1000 * 16) as u8,
                        _ => return Err(Error::UnexpectedReply),
                    };
                    writes.push(if high {
                        packet(1, 10, &[bank, code, code.min(64)])
                    } else {
                        packet(1, 0, &[code])
                    })
                }
                S::LiftOff if !high => writes.push(packet(1, 7, &[number(key)? - 1])),
                S::Debounce => {
                    let ms = number(key)?;
                    if high {
                        writes.push(packet(0, 8, &[bank, ms, 0, 0, 0, 0, 0]))
                    } else {
                        let mut p = packet(0, 8, &[bank, ms]);
                        p[4] = 1;
                        writes.push(p)
                    }
                }
                S::MotionSync if high => writes.push(packet(
                    1,
                    9,
                    &[bank, u8::from(draft.is_on(key) == Some(true))],
                )),
                S::Colour(1) | S::Speed | S::Effect if self.lighting() => light = true,
                _ => return Err(Error::Unavailable),
            }
        }
        let count = if high { number(S::DpiStageCount)? } else { 4 };
        let selected = number(S::ActiveDpiStage)?;
        if selected > count {
            return Err(Error::UnexpectedReply);
        }
        if stages {
            let mut args = vec![bank, count];
            for i in 1..=count {
                let dpi = draft.number(S::DpiStage(i)).ok_or(Error::UnexpectedReply)? as u16;
                args.extend(dpi.to_be_bytes().repeat(2));
            }
            writes.push(packet(1, 1, &args));
        }
        if high && colours {
            let mut args = vec![bank];
            for i in 1..=6 {
                let Rgb(r, g, b) = draft
                    .colour(S::DpiStageColour(i))
                    .ok_or(Error::UnexpectedReply)?;
                args.extend([r, g, b]);
            }
            writes.push(packet(2, 1, &args));
        }
        if active || stages {
            writes.push(packet(1, 2, &[bank, selected]))
        }
        if light {
            let effect = number(S::Effect)?;
            let speed = if matches!(effect, 0 | 4) {
                0
            } else {
                (105 - number(S::Speed)?) / 5
            };
            let mut args = vec![bank, 255, effect, 0, speed];
            if matches!(effect, 4 | 5) {
                let Rgb(r, g, b) = draft.colour(S::Colour(1)).ok_or(Error::UnexpectedReply)?;
                args.extend([r, g, b]);
            }
            let mut frame = packet(2, 0, &args);
            if effect == 2 {
                frame[12] = 255
            }
            writes.push(frame);
        }
        Ok(writes)
    }
}
impl Family for Glorious {
    fn place(&self) -> Place {
        if self.core2().is_some() {
            Place {
                interface: None,
                usages: &[(0xffff, Some(0))],
            }
        } else {
            Wireless.place()
        }
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Wireless.battery(port)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let telemetry = Wireless.read(port)?;
        if self.validate(port).is_err() {
            return Ok(telemetry);
        }
        let state = self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut s = state.sent[state.selected]
            .clone()
            .unwrap_or_else(|| self.defaults(state.selected as u8 + 1));
        s.battery_percent = telemetry.battery_percent;
        s.charging = telemetry.charging;
        Ok(s)
    }
    fn select_profile(&self, port: &mut dyn Port, shown: &Settings, num: u8) -> Result<(), Error> {
        if self.core2().is_none() || !(1..=3).contains(&num) {
            return Err(Error::Unavailable);
        }
        self.validate(port)?;
        let mut state = self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if shown.profiles.map(|p| p.active) != Some(state.selected as u8 + 1) {
            return Err(Error::ChangedMeanwhile);
        }
        port.send_feature(&packet(0, 5, &[num]))?;
        port.pause(Duration::from_millis(120));
        state.selected = num as usize - 1;
        Ok(())
    }
    fn reshape(&self, k: S, s: Settings) -> Settings {
        mouse::keep_active_stage(k, s)
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let mut now = self.read(port)?;
        if now.origin == Origin::Device {
            return Err(Error::OtherModel);
        }
        let edits = verified_edits(&now, before, draft)?;
        if !now.changed_from(before).is_empty() || !before.changed_from(&now).is_empty() {
            return Err(Error::ChangedMeanwhile);
        }
        for k in edits {
            if !now.set(k, draft.value(k).ok_or(Error::UnexpectedReply)?) {
                return Err(Error::UnexpectedReply);
            }
        }
        let frames = self.encode(before, &now)?;
        for frame in frames {
            port.send_feature(&frame)?;
            port.pause(Duration::from_millis(if frame[5..7] == [1, 2] {
                120
            } else {
                30
            }));
        }
        now.origin = Origin::Remembered;
        let mut state = self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let bank = state.selected;
        state.sent[bank] = Some(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    #[test]
    fn only_a_high_speed_cable_can_request_eight_k() {
        for pid in [0x201b, 0x201c, 0x2035, 0x2036] {
            let device = Glorious::new(pid);
            let start = device.defaults(3);
            let mut next = start.clone();
            let cable = pid < 0x2035;
            assert_eq!(next.set(S::PollingRate, Value::Number(8000)), cable);
            if !cable {
                assert!(next.set(S::PollingRate, Value::Number(4000)))
            }
            let frames = device.encode(&start, &next).unwrap();
            assert_eq!(frames.len(), 1);
            assert_eq!(
                &frames[0][4..10],
                &[3, 1, 10, 3, if cable { 128 } else { 64 }, 64]
            );
        }
    }
    #[test]
    fn classic_edits_never_include_untouched_groups() {
        let device = Glorious::new(0x2024);
        let start = device.defaults(1);
        let mut next = start.clone();
        assert!(next.set(S::Debounce, Value::Number(6)));
        let frames = device.encode(&start, &next).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(&frames[0][4..9], &[1, 0, 8, 1, 6]);
        let mut stages = start.clone();
        stages.set(S::DpiStage(2), Value::Number(900));
        let frames = device.encode(&start, &stages).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(&frames[0][13..17], &[3, 132, 3, 132]);
        assert_eq!(&frames[1][5..9], &[1, 2, 1, 2]);
    }
}
