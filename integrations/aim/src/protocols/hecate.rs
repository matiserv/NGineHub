//! HECATE G3M Pro. Use the sensor descriptor and active bank's original bytes.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    config::Rgb,
    device::{Battery, Choice, Error, Input, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;
pub struct Hecate(pub bool);
fn sum(bytes: &[u8]) -> [u8; 2] {
    bytes
        .iter()
        .map(|&b| u16::from(b))
        .sum::<u16>()
        .to_le_bytes()
}
fn query(port: &mut dyn Port, op: u8, len: u8, at: u16, data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut p = [0u8; 64];
    p[0] = 4;
    p[3] = op;
    p[4] = len;
    p[5..7].copy_from_slice(&at.to_le_bytes());
    p[8..8 + data.len()].copy_from_slice(data);
    let digest = sum(&p[3..]);
    p[1..3].copy_from_slice(&digest);
    port.send_output(&p)?;
    for _ in 0..5 {
        let Some(r) = port.input(4, Duration::from_millis(120))? else {
            continue;
        };
        if r.len() != 64 || r[0] != 4 || r[3..7] != p[3..7] {
            continue;
        }
        if r[7] != 0 {
            return Err(Error::NotConfirmed);
        }
        if r[1..3] != digest && (data.is_empty() || r[1..3] != sum(&r[3..])) {
            return Err(Error::UnexpectedReply);
        }
        return Ok(r[8..].to_vec());
    }
    Err(Error::Asleep)
}
fn read<const N: usize>(
    port: &mut dyn Port,
    op: u8,
    offset: u16,
    size: usize,
) -> Result<[u8; N], Error> {
    let mut result = [0; N];
    for (n, chunk) in result.chunks_mut(size).enumerate() {
        let bytes = query(port, op, chunk.len() as u8, offset + (n * size) as u16, &[])?;
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    Ok(result)
}
struct Profile {
    header: [u8; 34],
    bank: u8,
    raw: [u8; 84],
}
impl Profile {
    fn fetch(port: &mut dyn Port) -> Result<Self, Error> {
        let header: [u8; 34] = read(port, 3, 0, 24)?;
        if header[9..11] != 13205u16.to_le_bytes() || !(1..=56).contains(&header[6]) {
            return Err(Error::OtherModel);
        }
        let bank = query(port, 5, 1, 0, &[])?[0];
        let raw = read(port, 5, u16::from(bank) * 86, header[6].into())?;
        Ok(Self { header, bank, raw })
    }
    fn base(&self) -> u32 {
        u16::from_le_bytes([self.header[14], self.header[15]]).into()
    }
    fn describe(&self, battery: Option<Battery>) -> Result<Settings, Error> {
        let h = self.header;
        let p = self.raw;
        let base = self.base();
        let step = u32::from(h[11]);
        if !(1..=26000).contains(&base)
            || step == 0
            || !(1..=7).contains(&h[12])
            || p[12] >= h[12]
            || p[11] > 4
            || p[79] > 4
            || p[80] > 2
        {
            return Err(Error::UnexpectedReply);
        }
        let mut s = sheet(battery)
            .with(S::PollingRate, mouse::polling_rate(125 << p[11], 1000))
            .with(S::AngleSnapping, Input::Toggle(p[78] != 0))
            .with(S::RippleControl, Input::Toggle(p[82] != 0))
            .with(
                S::Debounce,
                Input::range(4 + 2 * u32::from(p[79]), 4..=12, 2, Unit::Milliseconds),
            )
            .with(
                S::LiftOff,
                Input::choice(
                    p[80].into(),
                    &Choice::list(&[
                        (0, t!("aim.low")),
                        (1, t!("aim.medium")),
                        (2, t!("aim.high")),
                    ]),
                ),
            );
        s.physical_profile = Some(self.bank.into());
        for i in 0..h[12] as usize {
            let at = 14 + i * 9;
            if p[at] == 0 {
                continue;
            }
            s.dpi_slots.push(i);
            let n = s.dpi_slots.len() as u8;
            let value = base + step * u32::from(u16::from_le_bytes([p[at + 2], p[at + 3]]));
            if value > 26000 {
                return Err(Error::UnexpectedReply);
            }
            s = s
                .with(S::DpiStage(n), mouse::dpi(value, base..=26000, step))
                .with(
                    S::DpiStageColour(n),
                    Input::Colour(Rgb(p[at + 6], p[at + 7], p[at + 8])),
                );
        }
        let active = s
            .dpi_slots
            .iter()
            .position(|&i| i == p[12] as usize)
            .ok_or(Error::UnexpectedReply)?;
        let count = s.dpi_slots.len() as u32;
        Ok(s.with(
            S::ActiveDpiStage,
            Input::range(active as u32 + 1, 1..=count, 1, Unit::Level),
        ))
    }
    fn edits(&self, before: &Settings, draft: &Settings) -> Result<[u8; 84], Error> {
        let now = self.describe(None)?;
        if now.dpi_slots != before.dpi_slots {
            return Err(Error::ChangedMeanwhile);
        }
        let slot = |i: u8| now.dpi_slots[i as usize - 1];
        let mut p = self.raw;
        for key in verified_edits(&now, before, draft)? {
            let n = draft.number(key).unwrap_or_default();
            match key {
                S::PollingRate => p[11] = (n / 125).trailing_zeros() as u8,
                S::ActiveDpiStage => p[12] = slot(n as u8) as u8,
                S::DpiStage(k) => {
                    let off = 16 + 9 * slot(k);
                    let code = (n - self.base()) / u32::from(self.header[11]);
                    p[off..off + 2].copy_from_slice(&(code as u16).to_le_bytes())
                }
                S::DpiStageColour(k) => {
                    let off = 20 + 9 * slot(k);
                    let Rgb(r, g, b) = draft.colour(key).ok_or(Error::UnexpectedReply)?;
                    p[off..off + 3].copy_from_slice(&[r, g, b])
                }
                S::AngleSnapping => p[78] = u8::from(draft.is_on(key) == Some(true)),
                S::Debounce => p[79] = (n as u8 - 4) / 2,
                S::LiftOff => p[80] = n as u8,
                S::RippleControl => p[82] = u8::from(draft.is_on(key) == Some(true)),
                _ => return Err(Error::Unavailable),
            }
        }
        Ok(p)
    }
}
impl Hecate {
    fn in_session<R>(
        &self,
        port: &mut dyn Port,
        action: impl FnOnce(&mut dyn Port) -> Result<R, Error>,
    ) -> Result<R, Error> {
        if self.0 && query(port, 170, 0, 0, &[])?[0] != 255 {
            return Err(Error::Asleep);
        }
        query(port, 1, 0, 0, &[])?;
        let result = action(port);
        port.pause(Duration::from_millis(10));
        let close = query(port, 2, 0, 0, &[]);
        result.and_then(|v| close.map(|_| v))
    }
    fn power(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        let reply = query(port, 26, 6, 0, &[])?;
        let charging = match reply[1] {
            2 => Some(reply[0] < 100),
            1 if !self.0 => Some(reply[0] < 100),
            0 if self.0 => Some(false),
            _ => None,
        };
        Ok((reply[0] <= 100).then_some(Battery {
            percent: reply[0],
            charging,
        }))
    }
}
impl Family for Hecate {
    fn place(&self) -> Place {
        Place {
            interface: Some(1),
            usages: &[(0xff1c, Some(0x92))],
        }
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        if self.0 && query(port, 170, 0, 0, &[])?[0] != 255 {
            return Err(Error::Asleep);
        }
        self.power(port)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        self.in_session(port, |port| {
            Profile::fetch(port)?.describe(self.power(port).ok().flatten())
        })
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let (bank, expected) = self.in_session(port, |port| {
            let profile = Profile::fetch(port)?;
            let p = profile.edits(before, draft)?;
            if p != profile.raw {
                for (offset, op) in [(11, 41), (12, 40)] {
                    if p[offset] != profile.raw[offset] {
                        query(port, op, 1, 0, &[p[offset]])?;
                    }
                }
                let size = profile.header[6] as usize;
                for (n, chunk) in p.chunks(size).enumerate() {
                    query(
                        port,
                        6,
                        chunk.len() as u8,
                        86 * u16::from(profile.bank) + (size * n) as u16,
                        chunk,
                    )?;
                }
            }
            Ok((profile.bank, p))
        })?;
        let check = self.in_session(port, Profile::fetch)?;
        if check.bank != bank || check.raw != expected {
            return Err(Error::NotConfirmed);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    #[test]
    fn only_enabled_slot_changes() {
        let mut body = Profile {
            header: [0; 34],
            raw: [0; 84],
            bank: 1,
        };
        body.header[11] = 50;
        body.header[12] = 3;
        body.header[14] = 100;
        body.raw[12] = 2;
        body.raw[32] = 1;
        let s = body.describe(None).unwrap();
        let mut draft = s.clone();
        assert!(draft.set(S::DpiStage(1), Value::Number(1200)));
        let written = body.edits(&s, &draft).unwrap();
        body.raw[34] = 22;
        assert_eq!(written, body.raw);
    }
}
