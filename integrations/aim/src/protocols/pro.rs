//! Pulsar Pro output/input transport. Query only the battery for background
//! telemetry. The receiver needs a separate commit and the cable forbids it.
use super::{Family, battery::Pro, sheet, verified_edits};
use ngine_core::{
    device::{Battery, Choice, Error, Input, Profiles, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;

pub struct Pulsar {
    pub radio: bool,
}
const SLEEP: &[(u32, &str)] = &[
    (10, "10 s"),
    (30, "30 s"),
    (60, "1 min"),
    (120, "2 min"),
    (300, "5 min"),
    (600, "10 min"),
    (1800, "30 min"),
];
const TOGGLES: &[(S, u8)] = &[
    (S::MotionSync, 0xb5),
    (S::RippleControl, 0xb6),
    (S::AngleSnapping, 0xb7),
    (S::WheelAcceleration, 0xb9),
    (S::PerformanceMode, 0xc4),
];

fn query(port: &mut dyn Port, op: u8, args: &[u8]) -> Result<Vec<u8>, Error> {
    let mut packet = [0; 65];
    packet[1] = op;
    packet[2..2 + args.len()].copy_from_slice(args);
    port.send_output(&packet)?;
    for _ in 0..6 {
        let Some(reply) = port.input(0, Duration::from_millis(250))? else {
            break;
        };
        match reply.first().copied() {
            Some(0xa6) => return Err(Error::Unavailable),
            Some(code) if code == op && reply.len() >= 3 => return Ok(reply),
            _ => {}
        }
    }
    Err(Error::Asleep)
}

fn dpi(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let mut p = query(port, 0xb1, &[0])?;
    if !(1..=6).contains(&p[2]) || p.len() < 4 + 4 * p[2] as usize || p[3] >= p[2] {
        return Err(Error::UnexpectedReply);
    }
    p.truncate(4 + 4 * p[2] as usize);
    Ok(p)
}

fn bank(port: &mut dyn Port) -> Option<Profiles> {
    let index = query(port, 0xc6, &[0]).ok()?[2];
    (index < 6).then(|| Profiles {
        active: index + 1,
        count: 6,
    })
}

impl Pulsar {
    fn fetch(&self, port: &mut dyn Port) -> Result<(Settings, Vec<u8>), Error> {
        let mut s = sheet(self.battery(port).ok().flatten());
        let d = match dpi(port) {
            Ok(d) => d,
            Err(_) if s.battery_percent.is_some() => return Ok((s, vec![])),
            Err(e) => return Err(e),
        };
        s = s.with(
            S::ActiveDpiStage,
            Input::range(d[3] as u32 + 1, 1..=u32::from(d[2]), 1, Unit::Level),
        );
        for (row, n) in d[4..].as_chunks::<4>().0.iter().zip(1..) {
            let axis = |a, b| mouse::dpi(u16::from_le_bytes([a, b]).into(), 50..=32000, 50);
            s = s
                .with(S::DpiStage(n), axis(row[0], row[1]))
                .with(S::DpiStageVertical(n), axis(row[2], row[3]));
            if row[..2] == row[2..] {
                s.linked_axes.push(n)
            }
        }
        if let Ok(p) = query(port, 0xb2, &[0])
            && p.len() >= 4
        {
            s = s.with(
                S::PollingRate,
                mouse::polling_rate(u16::from_le_bytes([p[2], p[3]]).into(), 8000),
            );
        }
        if let Ok(p) = query(port, 0xb3, &[0])
            && (1..=3).contains(&p[2])
        {
            s = s.with(
                S::LiftOff,
                Input::choice(
                    p[2].into(),
                    &Choice::list(&[
                        (1, t!("aim.low")),
                        (2, t!("aim.medium")),
                        (3, t!("aim.high")),
                    ]),
                ),
            );
        }
        for &(key, op) in TOGGLES {
            if let Ok(p) = query(port, op, &[0])
                && p[2] <= 1
            {
                s = s.with(key, Input::Toggle(p[2] != 0))
            }
        }
        for (key, op, max, unit) in [
            (S::Debounce, 0xc5, 20, Unit::Milliseconds),
            (S::LowBatteryWarning, 0xbe, 30, Unit::Percent),
        ] {
            if let Ok(p) = query(port, op, &[0])
                && p[2] <= max
            {
                s = s.with(key, Input::range(p[2].into(), 0..=u32::from(max), 1, unit))
            }
        }
        if let Ok(p) = query(port, 0xb8, &[0])
            && (-30..=30).contains(&(p[2] as i8))
        {
            s = s.with(
                S::SensorAngle,
                Input::range(
                    (p[2] as i8 + 30) as u32,
                    0..=60,
                    1,
                    Unit::Degrees { zero: 30 },
                ),
            );
        }
        if let Ok(p) = query(port, 0xc2, &[0])
            && p.len() >= 6
        {
            let ms = u32::from_le_bytes(p[2..6].try_into().unwrap());
            if SLEEP.iter().any(|(seconds, _)| seconds * 1000 == ms) {
                s = s.with(S::SleepTime, Input::choice(ms / 1000, &Choice::list(SLEEP)));
            }
        }
        if let Ok(p) = query(port, 0xc1, &[0])
            && p.len() >= 5
            && p[2] <= 4
            && p[4] <= 20
        {
            s = s
                .with(S::Effect, Input::range(p[2].into(), 0..=4, 1, Unit::Level))
                .with(
                    S::Brightness,
                    Input::range(p[3].into(), 0..=255, 1, Unit::Level),
                )
                .with(S::Speed, Input::range(p[4].into(), 0..=20, 1, Unit::Level));
        }
        if self.radio {
            for ch in [0, 1] {
                if let Ok(p) = query(port, 0xc0, &[ch, 0])
                    && p.len() >= 4
                    && p[1] == ch
                    && p[3] <= 4
                {
                    s = s.with(
                        S::IndicatorMode(ch + 1),
                        Input::range(p[3].into(), 0..=4, 1, Unit::Level),
                    );
                }
            }
        }
        s.profiles = bank(port);
        Ok((s, d))
    }
    fn send(&self, port: &mut dyn Port, op: u8, args: &[u8]) -> Result<(), Error> {
        query(port, op, args)?;
        if self.radio {
            query(port, 0xc3, &[1])?;
        }
        Ok(())
    }
}

impl Family for Pulsar {
    fn place(&self) -> Place {
        Pro.place()
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Pro.battery(port)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        self.fetch(port).map(|p| p.0)
    }
    fn select_profile(&self, port: &mut dyn Port, shown: &Settings, num: u8) -> Result<(), Error> {
        if !(1..=6).contains(&num) || shown.profiles.is_none() || shown.profiles != bank(port) {
            return Err(Error::ChangedMeanwhile);
        }
        self.send(port, 0xc6, &[1, num - 1])?;
        port.pause(Duration::from_secs(1));
        Ok(())
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let (now, mut table) = self.fetch(port)?;
        let mut packets = Vec::new();
        let mut update_dpi = false;
        let mut update_led = false;
        for key in verified_edits(&now, before, draft)? {
            let n = draft.number(key).unwrap_or_default();
            let byte = n as u8;
            let (op, values) = match key {
                S::DpiStage(stage) | S::DpiStageVertical(stage) => {
                    let offset = 4 * stage as usize
                        + if matches!(key, S::DpiStageVertical(_)) {
                            2
                        } else {
                            0
                        };
                    table[offset..offset + 2].copy_from_slice(&(n as u16).to_le_bytes());
                    update_dpi = true;
                    continue;
                }
                S::ActiveDpiStage => {
                    table[3] = byte - 1;
                    update_dpi = true;
                    continue;
                }
                S::Effect | S::Brightness | S::Speed => {
                    update_led = true;
                    continue;
                }
                S::IndicatorMode(ch) => (0xc0, vec![ch - 1, 1, byte]),
                S::PollingRate => (0xb2, vec![1, byte, (n >> 8) as u8]),
                S::Debounce => (0xc5, vec![1, byte]),
                S::LowBatteryWarning => (0xbe, vec![1, byte]),
                S::LiftOff => (0xb3, vec![1, byte]),
                S::SensorAngle => (0xb8, vec![1, byte.wrapping_sub(30)]),
                S::SleepTime => (0xc2, [&[1][..], &(n * 1000).to_le_bytes()].concat()),
                _ => {
                    let &(_, op) = TOGGLES
                        .iter()
                        .find(|(k, _)| *k == key)
                        .ok_or(Error::Unavailable)?;
                    (op, vec![1, u8::from(draft.is_on(key) == Some(true))])
                }
            };
            packets.push((op, values));
        }
        if update_dpi {
            table[1] = 1;
            packets.push((0xb1, table[1..].to_vec()));
        }
        if update_led {
            let mut args = vec![1];
            for key in [S::Effect, S::Brightness, S::Speed] {
                args.push(
                    draft
                        .number(key)
                        .filter(|_| now.value(key) == before.value(key))
                        .ok_or(Error::ChangedMeanwhile)? as u8,
                );
            }
            packets.push((0xc1, args));
        }
        for (op, data) in packets {
            self.send(port, op, &data)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    #[derive(Default)]
    struct Mock {
        commands: Vec<Vec<u8>>,
        value: u16,
    }
    impl Port for Mock {
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }
        fn send_output(&mut self, r: &[u8]) -> Result<(), Error> {
            assert_eq!(r.len(), 65);
            assert_eq!(r[0], 0);
            if r[1..3] == [0xb1, 1] {
                self.value = u16::from_le_bytes([r[5], r[6]]);
            }
            self.commands.push(r.to_vec());
            Ok(())
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            let c = self.commands.last().unwrap()[1];
            let [a, b] = self.value.to_le_bytes();
            Ok(Some(match c {
                0xb1 => vec![c, 0, 1, 0, a, b, a, b],
                0xb4 => vec![c, 0, 0, 0, 0, 0x40, 0],
                0xc3 => vec![c, 1, 1],
                _ => vec![0xa6],
            }))
        }
        fn pause(&mut self, _: Duration) {}
    }
    #[test]
    fn separate_commit_on_receiver_only_and_unavailable_queries_stay_hidden() {
        for radio in [false, true] {
            let mut port = Mock {
                value: 800,
                ..Default::default()
            };
            let s = super::super::change(
                &Pulsar { radio },
                &mut port,
                &[(S::DpiStage(1), Value::Number(1200))],
            )
            .unwrap();
            assert_eq!(s.battery_percent, Some(0));
            assert_eq!(s.number(S::DpiStageVertical(1)), Some(1200));
            assert_eq!(s.number(S::PollingRate), None);
            assert_eq!(
                port.commands.iter().filter(|r| r[1] == 0xc3).count(),
                usize::from(radio)
            );
        }
    }
}
