//! Endgame Gear 4K. Distinct from the 8K wired protocol: only write the
//! changed blocks, using a fresh read and the actual paired mouse identity.
use super::{
    Family,
    endgame::{Sensor, action},
    sheet,
};
use ngine_core::{
    device::{
        Battery, Choice, Error, Identity, Input, MouseButton as B, Setting as S, Settings, Unit,
    },
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;

pub struct Wireless4k(pub u16);
const RADIO: u16 = 0x1970;
const BUTTONS: [B; 8] = [
    B::Left,
    B::Right,
    B::Middle,
    B::Back,
    B::Forward,
    B::Dpi,
    B::WheelUp,
    B::WheelDown,
];
const TABLE: usize = 0x37;
type Blob = [u8; 1024];

fn exchange(port: &mut dyn Port, command: u8, chunk: u8, payload: &[u8]) -> Result<Vec<u8>, Error> {
    let mut request = [0; 64];
    request[0] = 0xa1;
    request[1] = command;
    request[2] = match command {
        0x0f => 1,
        0x14..=0x16 => 15,
        0x0e | 0x12 | 0xb4 => 0,
        _ => return Err(Error::UnexpectedReply),
    };
    request[3] = if command == 0x15 {
        10
    } else {
        payload.len() as u8
    };
    request[6] = chunk;
    request[16..16 + payload.len()].copy_from_slice(payload);
    port.send_feature(&request)?;
    let (id, n) = if command == 0x12 {
        (0xa0, 1041)
    } else {
        (0xa1, 64)
    };
    for wait in [150, 200, 400, 600] {
        port.pause(Duration::from_millis(wait));
        let answer = port.feature(id, n)?;
        if answer.len() < n - 1 || answer[0] != 0xa1 {
            return Err(Error::UnexpectedReply);
        }
        match answer[1] {
            1 => return Ok(answer[16..].to_vec()),
            3 => continue,
            8 | 17 => return Err(Error::Asleep),
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::Asleep)
}

#[derive(Clone, Copy)]
struct Model {
    pid: u16,
    radio: bool,
}
impl Model {
    fn second(self) -> bool {
        matches!(self.pid, 0x1982 | 0x1984)
    }
    fn name(self) -> Result<&'static str, Error> {
        match self.pid {
            0x1968 => Ok("Endgame Gear XM2w 4K"),
            0x1972 => Ok("Endgame Gear OP1w 4K"),
            0x1982 => Ok("Endgame Gear XM2w 4K v2"),
            0x1984 => Ok("Endgame Gear OP1w 4K v2"),
            _ => Err(Error::OtherModel),
        }
    }

    fn describe(self, b: &Blob) -> Result<Settings, Error> {
        let second = self.second();
        if !(1..=4).contains(&b[14])
            || b[13] >= b[14]
            || !matches!(b[5], 2 | 4 | 8 | 64 | 128)
            || b[8..=12].iter().enumerate().any(|(i, &n)| i != 1 && n > 1)
            || (second && b[111] > 1)
        {
            return Err(Error::UnexpectedReply);
        }
        let mut s = sheet(None);
        s.identity = Identity::Own(format!("3367:{:04x}", self.pid));
        s.own_name = Some(self.name()?);
        let levels = if second && b[111] == 0 {
            Sensor::Second.heights(false)
        } else {
            &[(1, "1 mm"), (2, "2 mm")]
        };
        s = s
            .with(
                S::LiftOff,
                Input::choice(b[9].into(), &Choice::list(levels)),
            )
            .with(
                S::DpiStageCount,
                // V1 has no verified active-stage command. Keep the active
                // slot in the cycle until the user moves it on the mouse.
                Input::range(
                    b[14].into(),
                    if second { 1 } else { 1 + u32::from(b[13]) }..=4,
                    1,
                    Unit::Level,
                ),
            )
            .with(S::AngleSnapping, Input::Toggle(b[10] != 0))
            .with(S::RippleControl, Input::Toggle(b[11] != 0))
            .with(S::MotionSync, Input::Toggle(b[12] != 0))
            .with(S::SlamClick, Input::Toggle(b[6] & 1 != 0));
        if second {
            s = s
                .with(
                    S::ActiveDpiStage,
                    Input::range(u32::from(b[13]) + 1, 1..=4, 1, Unit::Level),
                )
                .with(S::MultiClick, Input::Toggle(b[6] & 32 != 0))
                .with(S::MaxSensorFps, Input::Toggle(b[6] & 64 != 0));
        } else {
            s = s.with(S::MotionJitter, Input::Toggle(b[6] & 16 != 0));
        }
        for (i, cpi) in b[35..55].as_chunks::<5>().0.iter().enumerate() {
            let stage = i as u8 + 1;
            let dpi = |a, c| {
                let n = u16::from_le_bytes([a, c]).into();
                if second {
                    mouse::dpi(n, 10..=30_000, 10)
                } else {
                    mouse::dpi(n, 50..=26_000, 50)
                }
            };
            s = s
                .with(S::DpiStage(stage), dpi(cpi[1], cpi[2]))
                .with(S::DpiStageVertical(stage), dpi(cpi[3], cpi[4]));
            if cpi[0] == 0 {
                s.linked_axes.push(stage);
            }
        }
        if self.radio {
            let modes = [
                (8, "1000 Hz"),
                (4, "2000 Hz"),
                (2, "4000 Hz"),
                (64, "125 Hz · Office"),
                (128, "1000 Hz · Eco"),
            ];
            s = s.with(
                S::PollingRate,
                Input::choice(
                    b[5].into(),
                    &Choice::list(&modes[..if second { 5 } else { 3 }]),
                ),
            );
        } else {
            s.notice = Some(t!("egg.wired"));
        }
        for (id, pos) in [(S::SleepTime, 3), (S::PowerSaveMinutes, 4)] {
            let n = if b[pos] & 128 != 0 { 0 } else { b[pos].into() };
            s = s.with(id, Input::range(n, 0..=120, 1, Unit::MinutesOrOff));
        }
        let actions = action::list();
        for (i, button) in BUTTONS.into_iter().enumerate() {
            let record = &b[TABLE + i * 7..][..7];
            // Retain the main click and the reserved CPI button unconditionally.
            if i != 0 && i != 5 {
                s = s.with(
                    S::Button(button),
                    Input::choice(action::read(record), &actions),
                );
            }
            if i < 5 {
                let mut options: Vec<_> = (1..=15)
                    .zip([
                        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14",
                        "15",
                    ])
                    .collect();
                if i < 2 {
                    options.extend([(240, "GX Safe"), (241, "GX Speed")]);
                }
                s = s.with(
                    S::ClickFilter(button),
                    Input::choice(record[6].into(), &Choice::list(&options)),
                );
            }
        }
        Ok(s)
    }

    fn edit(self, b: &mut Blob, before: &Settings, after: &Settings) -> Result<(), Error> {
        let mut current = self.describe(b)?;
        if current.identity != before.identity || current.identity != after.identity {
            return Err(Error::ChangedMeanwhile);
        }
        let live = current.clone();
        for key in after.changed_from(before) {
            if live.value(key) != before.value(key) {
                return Err(Error::ChangedMeanwhile);
            }
            let value = after.value(key).ok_or(Error::UnexpectedReply)?;
            if !current.set(key, value) {
                return Err(Error::UnexpectedReply);
            }
            let n = after.number(key).unwrap_or_default();
            let flag = after.is_on(key) == Some(true);
            match key {
                S::DpiStageCount => b[14] = n as u8,
                S::ActiveDpiStage => b[13] = (n - 1) as u8,
                S::DpiStage(stage) | S::DpiStageVertical(stage) => {
                    let offset = 35 + (stage as usize - 1) * 5;
                    if matches!(key, S::DpiStageVertical(_)) {
                        b[offset + 3..offset + 5].copy_from_slice(&(n as u16).to_le_bytes());
                    } else {
                        b[offset + 1..offset + 3].copy_from_slice(&(n as u16).to_le_bytes());
                    }
                    b[offset] = u8::from(b[offset + 1..offset + 3] != b[offset + 3..offset + 5]);
                }
                S::LiftOff => b[9] = n as u8,
                S::AngleSnapping => b[10] = flag.into(),
                S::RippleControl => b[11] = flag.into(),
                S::MotionSync => b[12] = flag.into(),
                S::PollingRate => b[5] = n as u8,
                S::PowerSaveMinutes | S::SleepTime => {
                    let index = if key == S::SleepTime { 3 } else { 4 };
                    b[index] = if n == 0 { b[index] | 128 } else { n as u8 };
                }
                S::SlamClick | S::MotionJitter | S::MultiClick | S::MaxSensorFps => {
                    let bit = match key {
                        S::SlamClick => 1,
                        S::MotionJitter => 16,
                        S::MultiClick => 32,
                        _ => 64,
                    };
                    b[6] = (b[6] & !bit) | if flag { bit } else { 0 };
                }
                S::Button(button) | S::ClickFilter(button) => {
                    let idx = BUTTONS
                        .iter()
                        .position(|&b| b == button)
                        .ok_or(Error::UnexpectedReply)?;
                    let record = &mut b[TABLE + idx * 7..][..7];
                    if matches!(key, S::Button(_)) {
                        action::write(n, record);
                    } else {
                        record[6] = n as u8;
                    }
                }
                _ => return Err(Error::UnexpectedReply),
            }
        }
        if b[13] >= b[14] {
            if !self.second() {
                return Err(Error::UnexpectedReply);
            }
            b[13] = b[14] - 1;
        }
        Ok(())
    }

    fn blocks(self, b: &Blob) -> ([u8; 28], Vec<u8>) {
        let mut sensor = [0; 28];
        sensor[..8].copy_from_slice(&[b[7], b[8], b[9], b[10], b[11], b[1], b[14], b[13]]);
        sensor[8..].copy_from_slice(&b[35..55]);
        let mut power = vec![b[12], b[5], b[6], b[4]];
        power.extend((0..5).map(|i| b[TABLE + 7 * i + 6]));
        power.push(b[3]);
        if self.second() {
            power.push(b[111]);
        }
        (sensor, power)
    }
}

impl Wireless4k {
    fn identify(&self, port: &mut dyn Port) -> Result<Model, Error> {
        let radio = self.0 == RADIO;
        if radio {
            exchange(port, 15, 0, &[])?;
        }
        let info = exchange(port, 14, 0, &[])?;
        let pid = u16::from_le_bytes([info[2], info[3]]);
        if info[..2] != [0x67, 0x33] || !radio && pid != self.0 {
            return Err(Error::OtherModel);
        }
        let model = Model { pid, radio };
        model.name()?;
        Ok(model)
    }
    fn load(&self, port: &mut dyn Port) -> Result<(Model, Blob), Error> {
        let model = self.identify(port)?;
        let response = exchange(port, 0x12, 0, &[])?;
        Ok((
            model,
            response[..1024]
                .try_into()
                .map_err(|_| Error::UnexpectedReply)?,
        ))
    }
}
impl Family for Wireless4k {
    fn reshape(&self, changed: S, draft: Settings) -> Settings {
        mouse::keep_active_stage(changed, draft)
    }
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: &[(0xff01, Some(2))],
        }
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let (model, blob) = self.load(port)?;
        let mut s = model.describe(&blob)?;
        if model.radio {
            s.battery_percent = exchange(port, 0xb4, 0, &[])
                .ok()
                .map(|d| d[0])
                .filter(|n| *n <= 100);
        }
        Ok(s)
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        if self.0 != RADIO {
            return Ok(None);
        }
        self.identify(port)?;
        let percent = exchange(port, 0xb4, 0, &[])?[0];
        if percent > 100 {
            return Err(Error::UnexpectedReply);
        }
        Ok(Some(Battery {
            percent,
            charging: None,
        }))
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let (model, old) = self.load(port)?;
        let mut new = old;
        model.edit(&mut new, before, after)?;
        let (a, b) = model.blocks(&new);
        let (old_a, old_b) = model.blocks(&old);
        if a != old_a {
            exchange(port, 0x14, 0, &a)?;
        }
        if b != old_b {
            exchange(port, 0x15, 0, &b)?;
        }
        if (0..8).any(|i| {
            let a = TABLE + 7 * i;
            old[a..a + 6] != new[a..a + 6]
        }) {
            for i in 0..2 {
                let a = TABLE + 28 * i;
                exchange(port, 0x16, i as u8 + 1, &new[a..a + 28])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    fn blob() -> Blob {
        let mut b = [0; 1024];
        b[3..15].copy_from_slice(&[15, 5, 4, 0x80, 0, 1, 2, 0, 0, 1, 0, 4]);
        for row in b[35..55].as_chunks_mut::<5>().0 {
            row.copy_from_slice(&[0, 0x90, 1, 0x90, 1]);
        }
        b[111] = 1;
        b[61] = 0xf1;
        b
    }
    #[test]
    fn reducing_the_cycle_never_strands_an_active_stage() {
        let mut b = blob();
        b[13] = 3;
        let v1 = Model {
            pid: 0x1972,
            radio: true,
        };
        assert!(
            !v1.describe(&b)
                .unwrap()
                .set(S::DpiStageCount, Value::Number(2))
        );
        let v2 = Model {
            pid: 0x1984,
            radio: true,
        };
        let before = v2.describe(&b).unwrap();
        let mut after = before.clone();
        assert!(after.set(S::DpiStageCount, Value::Number(2)));
        let after = Wireless4k(RADIO).reshape(S::DpiStageCount, after);
        assert_eq!(after.number(S::ActiveDpiStage), Some(2));
        v2.edit(&mut b, &before, &after).unwrap();
        assert_eq!(&b[13..=14], &[1, 2]);
    }
    #[test]
    fn both_generations_preserve_reserved_bytes_and_filter_modes() {
        for pid in [0x1968, 0x1972, 0x1982, 0x1984] {
            let m = Model { pid, radio: true };
            let mut b = blob();
            let before = m.describe(&b).unwrap();
            let mut after = before.clone();
            assert!(after.set(S::DpiStage(2), Value::Number(1200)));
            assert!(after.set(S::SleepTime, Value::Number(0)));
            m.edit(&mut b, &before, &after).unwrap();
            let (sensor, power) = m.blocks(&b);
            assert_eq!(sensor[13..18], [0, 176, 4, 176, 4]);
            assert_eq!(power.len(), if m.second() { 11 } else { 10 });
            assert_eq!(power[2], 128);
            assert_eq!(power[4], 241);
            assert_eq!(power[9], 143);
            if m.second() {
                assert_eq!(power[10], 1);
            }
        }
    }
    #[test]
    fn cable_preserves_radio_mode_and_identity_is_rechecked() {
        let m = Model {
            pid: 0x1972,
            radio: false,
        };
        let mut b = blob();
        let wired = m.describe(&b).unwrap();
        assert_eq!(wired.value(S::PollingRate), None);
        assert!(wired.battery_percent.is_none());
        let other = Model {
            pid: 0x1984,
            radio: true,
        }
        .describe(&b)
        .unwrap();
        assert_eq!(m.edit(&mut b, &other, &other), Err(Error::ChangedMeanwhile));
    }
    #[derive(Default)]
    struct Transport {
        pid: u16,
        busy: bool,
        sent: Vec<Vec<u8>>,
    }
    impl Port for Transport {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), 64);
            self.sent.push(report.to_vec());
            Ok(())
        }
        fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
            let command = self.sent.last().unwrap()[1];
            let mut answer = vec![0; length];
            answer[0] = 0xa1;
            answer[1] = if std::mem::take(&mut self.busy) { 3 } else { 1 };
            match command {
                14 => {
                    answer[16..18].copy_from_slice(&0x3367u16.to_le_bytes());
                    answer[18..20].copy_from_slice(&self.pid.to_le_bytes());
                }
                0x12 => {
                    assert_eq!((id, length), (0xa0, 1041));
                    answer[16..1040].copy_from_slice(&blob());
                }
                _ => assert_eq!((id, length), (0xa1, 64)),
            }
            Ok(answer)
        }
        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }
        fn pause(&mut self, _: Duration) {}
    }
    #[test]
    fn receiver_negotiates_identity_before_reads_and_stops_before_a_mismatched_write() {
        let mut t = Transport {
            pid: 0x1984,
            busy: true,
            ..Default::default()
        };
        let r = Wireless4k(RADIO);
        let before = r.read(&mut t).unwrap();
        assert_eq!(before.battery_percent, Some(0));
        assert_eq!(
            t.sent.iter().map(|r| r[1]).collect::<Vec<_>>(),
            [15, 14, 18, 0xb4]
        );
        let mut after = before.clone();
        assert!(after.set(S::SleepTime, Value::Number(0)));
        r.write(&mut t, &before, &after).unwrap();
        let write = t.sent.last().unwrap();
        assert_eq!(&write[..4], &[0xa1, 0x15, 15, 10]);
        assert_eq!(write[26], 1);
        t.pid = 0x1972;
        t.sent.clear();
        assert_eq!(
            r.write(&mut t, &before, &after),
            Err(Error::ChangedMeanwhile)
        );
        assert!(t.sent.iter().all(|report| report[1] < 0x14));
        assert!(matches!(
            Wireless4k(0x1968).read(&mut t),
            Err(Error::OtherModel)
        ));
    }
}
