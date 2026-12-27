//! R36 Ultra transient sensitivity. Never unlock or update onboard memory.
use super::{Family, verified_edits};
use ngine_core::{
    device::{Battery, Choice, Error, Input, Origin, Setting as S, Settings, Storage, Unit},
    protocols::reports::{Place, Port},
};
use std::time::Duration;
pub struct R36;
fn cmd(op: u8, args: &[u8]) -> [u8; 64] {
    let mut out = [0; 64];
    out[0] = 7;
    out[1] = op;
    out[8..8 + args.len()].copy_from_slice(args);
    out
}
fn status(port: &mut dyn Port) -> Result<[u8; 6], Error> {
    if port.feature_size(7) != Some(64) {
        return Err(Error::OtherModel);
    }
    port.send_feature(&cmd(31, &[]))?;
    let id = port.feature(7, 64)?;
    if id.get(10..12) != Some(&[0x38, 4]) || id[..2] != [7, 31] {
        return Err(Error::OtherModel);
    }
    port.send_feature(&cmd(9, &[1]))?;
    let live = (|| {
        port.send_feature(&cmd(6, &[]))?;
        for _ in 0..5 {
            let Some(r) = port.input(7, Duration::from_millis(100))? else {
                continue;
            };
            if r.len() >= 14 && r[..2] == [7, 1] {
                return r[8..14].try_into().map_err(|_| Error::UnexpectedReply);
            }
        }
        Err(Error::Asleep)
    })();
    let closed = port.send_feature(&cmd(9, &[]));
    live.and_then(|sample| closed.map(|_| sample))
}
fn describe([last, level, x, y, cpi, rate]: [u8; 6]) -> Result<Settings, Error> {
    if last > 7 || level == 0 || level > last + 1 || !matches!(rate, 1 | 17) {
        return Err(Error::UnexpectedReply);
    }
    let mut s = Settings::new(Storage::UntilReconnected, Origin::Device)
        .with(
            S::ActiveDpiStage,
            Input::range(level.into(), 1..=u32::from(last) + 1, 1, Unit::Level),
        )
        .with(
            S::PollingRate,
            Input::choice(
                if rate == 17 { 2000 } else { 1000 },
                &Choice::list(&[(1000, "1000 Hz"), (2000, "2000 Hz")]),
            ),
        );
    if x == 64 && y == 64 && cpi >= 2 {
        // Exact representable values. No rounded presets or invented DPI table.
        s = s.with(
            S::DpiStage(level),
            Input::range((u32::from(cpi) + 1) * 44, 132..=11264, 44, Unit::Dpi),
        );
    }
    Ok(s)
}
impl Family for R36 {
    fn place(&self) -> Place {
        Place {
            interface: Some(2),
            usages: &[(0xff32, Some(0x438))],
        }
    }
    fn battery(&self, _: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        describe(status(port)?)
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let mut bytes = status(port)?;
        let now = describe(bytes)?;
        if now.number(S::ActiveDpiStage) != before.number(S::ActiveDpiStage) {
            return Err(Error::ChangedMeanwhile);
        }
        let edits = verified_edits(&now, before, draft)?;
        if edits.is_empty() {
            return Ok(());
        }
        if edits.contains(&S::ActiveDpiStage) && edits.iter().any(|k| matches!(k, S::DpiStage(_))) {
            return Err(Error::UnexpectedReply);
        }
        bytes[1] -= 1;
        for key in edits {
            let n = draft.number(key).ok_or(Error::UnexpectedReply)?;
            match key {
                S::DpiStage(_) => bytes[4] = (n / 44 - 1) as u8,
                S::PollingRate => bytes[5] = if n == 2000 { 17 } else { 1 },
                S::ActiveDpiStage => bytes[1] = n as u8 - 1,
                _ => return Err(Error::Unavailable),
            }
        }
        port.send_feature(&cmd(13, &bytes))?;
        port.pause(Duration::from_millis(40));
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_linked_live_value_is_editable() {
        let mut sample = [4, 5, 64, 64, 19, 17];
        let s = describe(sample).unwrap();
        assert_eq!(s.number(S::DpiStage(5)), Some(880));
        assert_eq!(s.number(S::PollingRate), Some(2000));
        sample[2] = 32;
        assert!(describe(sample).unwrap().number(S::DpiStage(5)).is_none());
        sample[1] = 6;
        assert!(describe(sample).is_err())
    }
}
