//! Glorious Model I 22d4:1503. Numbered feature reports on interface one.
//! The stage colour records in commands are wider than in profile snapshots.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    config::Rgb,
    device::{Battery, Choice, Error, Input, Profiles, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;
pub struct ModelI;

fn command(op: u8, bank: u8) -> [u8; 64] {
    let mut p = [0u8; 64];
    p[..3].copy_from_slice(&[0xa1, 11, op]);
    p[5] = bank;
    p
}
fn exchange(port: &mut dyn Port, r: &[u8], bulk: bool) -> Result<Vec<u8>, Error> {
    if port.feature_size(0xa0) != Some(1041) || port.feature_size(0xa1) != Some(64) {
        return Err(Error::OtherModel);
    }
    port.send_feature(r)?;
    let (id, size) = if bulk { (0xa0, 1041) } else { (0xa1, 64) };
    for _ in 0..10 {
        port.pause(Duration::from_millis(25));
        let ans = port.feature(id, size)?;
        if ans.len() != size || ans[0] != 0xa0 {
            return Err(Error::UnexpectedReply);
        }
        match ans[1] {
            1 => return Ok(ans),
            3 | 4 => continue,
            _ => return Err(Error::NotConfirmed),
        }
    }
    Err(Error::NotConfirmed)
}
fn active(port: &mut dyn Port) -> Result<u8, Error> {
    match exchange(port, &command(3, 0), false)?[16] {
        bank @ 1..=3 => Ok(bank),
        _ => Err(Error::UnexpectedReply),
    }
}
fn load(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let bank = active(port)?;
    let p = exchange(port, &command(7, bank), true)?;
    if p[16] != bank
        || !(1..=6).contains(&p[21])
        || p[22] > p[21]
        || !matches!(p[17], 1 | 2 | 4 | 8)
        || p[18] > 16
        || p[18] % 2 != 0
        || p[19] > 1
        || p[20] > 1
    {
        return Err(Error::UnexpectedReply);
    }
    Ok(p)
}
fn lighting(code: u8) -> Input {
    Input::choice(
        code.into(),
        &Choice::list(&[
            (0, t!("device.light.off")),
            (1, t!("device.light.static")),
            (2, t!("device.light.waves")),
            (4, t!("device.light.breathing")),
        ]),
    )
}
fn describe(p: &[u8]) -> Result<Settings, Error> {
    let mut s = sheet(None);
    s.profiles = Some(Profiles {
        active: p[16],
        count: 3,
    });
    if p[22] != 0 {
        let mut valid = 0u32;
        for i in 0..6 {
            let read = |a| u16::from_le_bytes([p[a], p[a + 1]]) as u32;
            let x = read(23 + 4 * i);
            let y = read(25 + 4 * i);
            if !(50..=19000).contains(&x) || !(50..=19000).contains(&y) {
                if i < p[21] as usize {
                    return Err(Error::UnexpectedReply);
                }
                break;
            }
            valid += 1;
            let n = valid as u8;
            let c = 48 + 3 * i;
            s = s
                .with(S::DpiStage(n), mouse::dpi(x, 100..=19000, 50))
                .with(S::DpiStageVertical(n), mouse::dpi(y, 100..=19000, 50))
                .with(
                    S::DpiStageColour(n),
                    Input::Colour(Rgb(p[c], p[c + 1], p[c + 2])),
                );
            if x == y {
                s.linked_axes.push(n)
            }
        }
        s = s
            .with(
                S::PollingRate,
                mouse::polling_rate(1000 / u32::from(p[17]), 1000),
            )
            .with(
                S::Debounce,
                Input::range(p[18].into(), 0..=16, 2, Unit::Milliseconds),
            )
            .with(S::LiftOff, mouse::lift_off(p[20] + 1))
            .with(
                S::DpiStageCount,
                Input::range(p[21].into(), 1..=valid, 1, Unit::Level),
            )
            .with(
                S::ActiveDpiStage,
                Input::range(p[22].into(), 1..=valid, 1, Unit::Level),
            );
    }
    if matches!(p[147], 0 | 1 | 2 | 4 | 6 | 16 | 17 | 19 | 21)
        && p[187] <= 100
        && p[189] <= 100
        && p[191] <= 13
    {
        s = s
            .with(S::Effect, lighting(p[147]))
            .with(S::Colour(1), Input::Colour(Rgb(p[148], p[149], p[150])))
            .with(
                S::Brightness,
                Input::range(p[187].into(), 0..=100, 1, Unit::Percent),
            )
            .with(
                S::Speed,
                Input::range(p[189].into(), 0..=100, 1, Unit::Percent),
            );
    }
    Ok(s)
}
fn performance(p: &[u8]) -> [u8; 1041] {
    let mut cmd = [0; 1041];
    cmd[..3].copy_from_slice(&[0xa0, 13, 31]);
    cmd[5] = p[16];
    cmd[16..46].copy_from_slice(&p[17..47]);
    for (n, (src, dst)) in p[48..66]
        .as_chunks::<3>()
        .0
        .iter()
        .zip(cmd[50..80].as_chunks_mut::<5>().0)
        .enumerate()
    {
        dst[..3].copy_from_slice(src);
        dst[3] = 1;
        dst[4] = n as u8 + 1;
    }
    cmd
}
impl Family for ModelI {
    fn place(&self) -> Place {
        Place {
            interface: Some(1),
            usages: &[(0xff01, Some(2))],
        }
    }
    fn battery(&self, _: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        describe(&load(port)?)
    }
    fn reshape(&self, k: S, s: Settings) -> Settings {
        mouse::keep_active_stage(k, s)
    }
    fn select_profile(&self, port: &mut dyn Port, shown: &Settings, num: u8) -> Result<(), Error> {
        if !(1..=3).contains(&num) || Some(active(port)?) != shown.profiles.map(|p| p.active) {
            return Err(Error::ChangedMeanwhile);
        }
        exchange(port, &command(4, num), false).map(drop)
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let old = load(port)?;
        let mut p = old.clone();
        for key in verified_edits(&describe(&old)?, before, draft)? {
            let n = draft.number(key).unwrap_or_default();
            let b = n as u8;
            match key {
                S::PollingRate => p[17] = (1000 / n) as u8,
                S::Debounce => p[18] = b,
                S::LiftOff => p[20] = b - 1,
                S::DpiStageCount => p[21] = b,
                S::ActiveDpiStage => p[22] = b,
                S::DpiStage(k) | S::DpiStageVertical(k) => {
                    let at = 23
                        + 4 * (k as usize - 1)
                        + if matches!(key, S::DpiStageVertical(_)) {
                            2
                        } else {
                            0
                        };
                    p[at..at + 2].copy_from_slice(&(n as u16).to_le_bytes());
                }
                S::DpiStageColour(_) | S::Colour(1) => {
                    let c = draft.colour(key).ok_or(Error::UnexpectedReply)?;
                    let at = if let S::DpiStageColour(k) = key {
                        48 + 3 * (k as usize - 1)
                    } else {
                        148
                    };
                    p[at..at + 3].copy_from_slice(&[c.0, c.1, c.2]);
                }
                S::Effect => p[147] = b,
                S::Brightness => p[187] = b,
                S::Speed => p[189] = b,
                _ => return Err(Error::Unavailable),
            }
        }
        if p[22] > p[21] {
            return Err(Error::UnexpectedReply);
        }
        if p[17..66] != old[17..66] {
            let cmd = performance(&p);
            exchange(port, &cmd, true)?;
        }
        if p[147..192] != old[147..192] {
            if active(port)? != p[16] {
                return Err(Error::ChangedMeanwhile);
            }
            let mut cmd = command(0, p[16]);
            cmd[1] = 12;
            cmd[16..61].copy_from_slice(&p[147..192]);
            cmd[57] = 0;
            exchange(port, &cmd, false)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_and_packed_colour_records_keep_disabled_slots() {
        let mut profile = vec![0; 1041];
        profile[16..23].copy_from_slice(&[2, 2, 8, 1, 0, 1, 1]);
        profile[23..27].copy_from_slice(&[0x20, 3, 0x20, 3]);
        profile[27..31].copy_from_slice(&[0, 0, 0x25, 0xf1]);
        profile[48..54].copy_from_slice(&[10, 20, 30, 40, 50, 60]);
        let s = describe(&profile).unwrap();
        assert_eq!(s.number(S::PollingRate), Some(500));
        assert_eq!(s.number(S::DpiStage(2)), None);
        let wire = performance(&profile);
        assert_eq!(wire[50..60], [10, 20, 30, 1, 1, 40, 50, 60, 1, 2]);
        assert_eq!(wire[26..30], profile[27..31]);
        assert_eq!(wire[18], 1);
    }
}
