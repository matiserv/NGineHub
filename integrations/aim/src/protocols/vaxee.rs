//! E1, direct and via VXD02. The receiver can also pair with other mice.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    device::{Battery, Error, Identity, Input, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};
use std::time::Duration;

pub struct E1;

fn reply(r: &[u8], op: u8, length: u8, write: bool) -> Result<&[u8], Error> {
    let tag = if write { 3 } else { 1 };
    if r.len() != 64 || r[..5] != [14, 165, op, tag, length] || (write && r[5] != 1) {
        return Err(Error::UnexpectedReply);
    }
    r.get(5..5 + length as usize).ok_or(Error::UnexpectedReply)
}

fn exchange(port: &mut dyn Port, op: u8, read_len: u8, args: &[u8]) -> Result<Vec<u8>, Error> {
    let mut request = [0; 64];
    let write = read_len == 0;
    request[..5].copy_from_slice(&[
        14,
        165,
        op,
        if write { 2 } else { 1 },
        if write { args.len() as u8 } else { read_len },
    ]);
    request[5..5 + args.len()].copy_from_slice(args);
    // A competing reader can leave a stale reply. Only retry reads.
    for _ in 0..if write { 1 } else { 2 } {
        port.send_feature(&request)?;
        port.pause(Duration::from_millis(100));
        let r = port.feature(14, 64)?;
        if let Ok(data) = reply(&r, op, if write { 1 } else { read_len }, write) {
            if op == 4 && !write && data.first() != args.first() {
                continue;
            }
            return Ok(data.to_vec());
        }
    }
    Err(if write {
        Error::NotConfirmed
    } else {
        Error::UnexpectedReply
    })
}
fn identify(port: &mut dyn Port) -> Result<(), Error> {
    if port.feature_size(14) != Some(64) || exchange(port, 10, 2, &[])? != [16, 16] {
        return Err(Error::OtherModel);
    }
    Ok(())
}
fn power(port: &mut dyn Port) -> Result<Option<Battery>, Error> {
    let steps = exchange(port, 11, 1, &[])?[0];
    if steps > 20 {
        return Ok(None);
    }
    let charging = match exchange(port, 16, 1, &[])
        .ok()
        .and_then(|r| r.first().copied())
    {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    };
    Ok(Some(Battery {
        percent: steps * 5,
        charging,
    }))
}
fn stage(port: &mut dyn Port, index: u8) -> Result<u32, Error> {
    let r = exchange(port, 4, 3, &[index])?;
    let dpi = u16::from_le_bytes([r[1], r[2]]) as u32;
    if !(100..=26000).contains(&dpi) || !dpi.is_multiple_of(50) {
        return Err(Error::UnexpectedReply);
    }
    Ok(dpi)
}

impl Family for E1 {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: &[(0xff05, Some(1))],
        }
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        identify(port)?;
        power(port)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        identify(port)?;
        let mut s = sheet(power(port).ok().flatten());
        s.identity = Identity::Own("vaxee:1010".into());
        s.own_name = Some("VAXEE E1 Wireless");
        let active = exchange(port, 2, 1, &[])?[0];
        let enabled = exchange(port, 3, 4, &[])?;
        if enabled != [1; 4] || !(1..=4).contains(&active) {
            return Ok(s);
        }
        for i in 1..=4 {
            s = s.with(S::DpiStage(i), mouse::dpi(stage(port, i)?, 100..=26000, 50));
        }
        Ok(s.with(
            S::ActiveDpiStage,
            Input::range(active.into(), 1..=4, 1, Unit::Level),
        ))
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let now = self.read(port)?;
        let edits = verified_edits(&now, before, draft)?;
        let active = draft.number(S::ActiveDpiStage).ok_or(Error::Unavailable)? as u8;
        let mut apply = edits.contains(&S::ActiveDpiStage);
        for key in edits {
            match key {
                S::DpiStage(i) => {
                    let value = draft.number(key).ok_or(Error::UnexpectedReply)?;
                    let [lo, hi] = (value as u16).to_le_bytes();
                    identify(port)?;
                    exchange(port, 4, 0, &[i, lo, hi])?;
                    if stage(port, i)? != value {
                        return Err(Error::NotConfirmed);
                    }
                    apply |= active == i;
                }
                S::ActiveDpiStage => {}
                _ => return Err(Error::Unavailable),
            }
        }
        if apply {
            identify(port)?;
            exchange(port, 2, 0, &[active])?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readback_rejects_stale_commands_truncation_and_negative_ack() {
        let mut packet = [0; 64];
        packet[..6].copy_from_slice(&[14, 165, 2, 1, 1, 4]);
        assert_eq!(reply(&packet, 2, 1, false).unwrap(), [4]);
        assert!(reply(&packet, 11, 1, false).is_err());
        assert!(reply(&packet[..6], 2, 1, false).is_err());
        assert!(reply(&packet, 2, 1, true).is_err());
        packet[3] = 3;
        packet[5] = 0;
        assert!(reply(&packet, 2, 1, true).is_err());
        packet[5] = 1;
        assert!(reply(&packet, 2, 1, true).is_ok());
    }
}
