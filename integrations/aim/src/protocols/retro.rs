//! 8BitDo Retro R8. Interface 3 is the firmware updater and is never opened.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    device::{Battery, Choice, Error, Input, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};
use std::time::Duration;

pub struct Retro;
fn packet(port: &mut dyn Port, op: u8, write: bool, payload: &[u8]) -> Result<Vec<u8>, Error> {
    let mut cmd = [0u8; 65];
    cmd[1..5].copy_from_slice(&[1, 6, op, if write { 4 } else { 1 }]);
    cmd[5..5 + payload.len()].copy_from_slice(payload);
    port.send_output(&cmd)?;
    for _ in 0..6 {
        let Some(reply) = port.input(0, Duration::from_millis(100))? else {
            continue;
        };
        if reply.len() == 64 && reply[..4] == [1, 6, op, cmd[4] | 16] {
            if op == 0x28 && !write && reply[4] != payload[0] {
                continue;
            }
            if write || reply[4..].iter().any(|b| *b != 0) {
                return Ok(reply[4..].to_vec());
            }
        }
    }
    Err(Error::Asleep)
}
fn read(port: &mut dyn Port, op: u8, arg: u8) -> Result<Vec<u8>, Error> {
    packet(port, op, false, &[arg]).or_else(|_| packet(port, op, false, &[arg]))
}
fn word(bytes: &[u8], at: usize) -> u32 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as u32
}
struct Snapshot {
    axes: [Vec<u8>; 2],
    active: usize,
    rates: Vec<u8>,
    lift: u8,
}
impl Snapshot {
    fn fetch(port: &mut dyn Port) -> Result<Self, Error> {
        let active = read(port, 0x12, 0)?;
        if active[0] != 6 {
            return Err(Error::UnexpectedReply);
        }
        let axes = [read(port, 0x28, 0)?, read(port, 0x28, 1)?];
        let rates = read(port, 0x0d, 0)?;
        let lift = read(port, 0x26, 0)?[0];
        Ok(Self {
            axes,
            active: active[1].into(),
            rates,
            lift,
        })
    }
    fn describe(&self) -> Result<Settings, Error> {
        let r = &self.rates;
        let [x, y] = &self.axes;
        if x[1] != y[1]
            || x[1] & !63 != 0
            || !(1..=6).contains(&r[0])
            || r[1] >= r[0]
            || !(1..=2).contains(&self.lift)
        {
            return Err(Error::UnexpectedReply);
        }
        let known = |n| {
            mouse::RATES
                .into_iter()
                .find(|&(hz, _)| hz == n)
                .ok_or(Error::UnexpectedReply)
        };
        let rates = (0..usize::from(r[0]))
            .map(|i| known(word(r, 4 + 2 * i)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut s = sheet(None)
            .with(
                S::PollingRate,
                Input::choice(rates[r[1] as usize].0, &Choice::list(&rates)),
            )
            .with(S::LiftOff, mouse::lift_off(self.lift));
        for i in 0..6 {
            if x[1] & (1 << i) == 0 {
                continue;
            }
            s.dpi_slots.push(i);
            let n = s.dpi_slots.len() as u8;
            let a = word(x, 2 + i * 2);
            let b = word(y, 2 + i * 2);
            if !(50..=26000).contains(&a) || !(50..=26000).contains(&b) {
                return Err(Error::UnexpectedReply);
            }
            s = s
                .with(S::DpiStage(n), mouse::dpi(a, 50..=26000, 50))
                .with(S::DpiStageVertical(n), mouse::dpi(b, 50..=26000, 50));
            if a == b {
                s.linked_axes.push(n)
            }
        }
        let active = s
            .dpi_slots
            .iter()
            .position(|&i| i == self.active)
            .ok_or(Error::UnexpectedReply)?;
        let count = s.dpi_slots.len() as u32;
        Ok(s.with(
            S::ActiveDpiStage,
            Input::range(active as u32 + 1, 1..=count, 1, Unit::Level),
        ))
    }
}
impl Family for Retro {
    fn place(&self) -> Place {
        Place {
            interface: Some(2),
            usages: &[(0xff00, Some(1))],
        }
    }
    fn battery(&self, _: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Snapshot::fetch(port)?.describe()
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let mut raw = Snapshot::fetch(port)?;
        let now = raw.describe()?;
        if now.dpi_slots != before.dpi_slots {
            return Err(Error::ChangedMeanwhile);
        }
        let mut table = false;
        let mut switch = false;
        for key in verified_edits(&now, before, draft)? {
            let value = draft.number(key).ok_or(Error::UnexpectedReply)?;
            match key {
                S::DpiStage(n) | S::DpiStageVertical(n) => {
                    table = true;
                    let axis = usize::from(matches!(key, S::DpiStageVertical(_)));
                    let a = 2 + 2 * now.dpi_slots[usize::from(n) - 1];
                    raw.axes[axis][a..a + 2].copy_from_slice(&(value as u16).to_le_bytes())
                }
                S::ActiveDpiStage => {
                    raw.active = now.dpi_slots[value as usize - 1];
                    switch = true
                }
                S::PollingRate => {
                    let r = &raw.rates;
                    let idx = (0..usize::from(r[0]))
                        .find(|&i| word(r, 4 + 2 * i) == value)
                        .ok_or(Error::UnexpectedReply)?;
                    let mut data = [0; 18];
                    data[..2].copy_from_slice(&[r[0], idx as u8]);
                    data[6..].copy_from_slice(&r[4..16]);
                    packet(port, 0x0d, true, &data)?;
                }
                S::LiftOff => {
                    packet(port, 0x26, true, &[value as u8])?;
                }
                _ => return Err(Error::Unavailable),
            }
        }
        if table {
            for axis in &raw.axes {
                packet(port, 0x28, true, &axis[..14])?;
            }
        }
        if switch {
            let a = 2 + 2 * raw.active;
            packet(
                port,
                0x12,
                true,
                &[6, raw.active as u8, raw.axes[0][a], raw.axes[0][a + 1]],
            )?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_slots_stay_at_their_physical_addresses() {
        let x = vec![0, 5, 144, 1, 0, 0, 32, 3];
        let mut raw = Snapshot {
            axes: [x.clone(), x],
            active: 2,
            rates: vec![2, 1, 0, 0, 244, 1, 232, 3],
            lift: 1,
        };
        let s = raw.describe().unwrap();
        assert_eq!(s.number(S::ActiveDpiStage), Some(2));
        assert_eq!(s.dpi_slots, [0, 2]);
        assert_eq!(s.number(S::DpiStageVertical(2)), Some(800));
        assert_eq!(s.number(S::PollingRate), Some(1000));
        raw.axes[1][1] = 1;
        assert!(raw.describe().is_err());
    }
}
