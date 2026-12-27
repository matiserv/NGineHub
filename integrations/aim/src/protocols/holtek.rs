//! Holtek 04D9, five profiles. Operations deliberately limited to documented
//! addresses and separately observed DPI labels (the vendor grids are nonlinear).
use super::{Family, sheet, verified_edits};
use ngine_core::{
    device::{Battery, Choice, Error, Input, Profiles, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;
pub struct Holtek(pub u16);

fn send(port: &mut dyn Port, data: &[u8]) -> Result<(), Error> {
    let mut packet = [0; 16];
    packet[0] = 2;
    packet[1..=data.len()].copy_from_slice(data);
    port.send_feature(&packet)?;
    port.pause(Duration::from_millis(12));
    Ok(())
}
fn base(bank: u8) -> u16 {
    match bank {
        0 => 0x42,
        n => 0x102 + 0xb0 * u16::from(n - 1),
    }
}
fn commit(port: &mut dyn Port) -> Result<(), Error> {
    for section in [4, 1, 2, 8, 16] {
        send(port, &[0xf1, 2, section])?
    }
    Ok(())
}
impl Holtek {
    fn fetch<const N: usize>(&self, port: &mut dyn Port, addr: u16) -> Result<[u8; N], Error> {
        if port.feature_size(2) != Some(16) || N > 8 {
            return Err(Error::OtherModel);
        }
        let [lo, hi] = addr.to_le_bytes();
        let len = N as u8;
        send(port, &[0xf2, lo, hi, len])?;
        let reply = port.feature(2, 16)?;
        let page = if matches!(self.0, 0xfc61 | 0xfc7a) {
            0x32
        } else {
            0x60
        };
        if reply.len() < 8 + N || reply[..8] != [2, 8, lo, page + hi, len, 0, 250, 250] {
            return Err(Error::UnexpectedReply);
        }
        reply[8..8 + N]
            .try_into()
            .map_err(|_| Error::UnexpectedReply)
    }
    fn store(&self, port: &mut dyn Port, addr: u16, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > 8 {
            return Err(Error::UnexpectedReply);
        }
        let [lo, hi] = addr.to_le_bytes();
        let data = [&[0xf3, lo, hi, bytes.len() as u8, 0, 0, 0][..], bytes].concat();
        if addr == 0x2c {
            send(port, &data)?;
            send(port, &[0xf1, 2, 1])?;
            commit(port)
        } else {
            send(port, &[0xf5, 0])?;
            let applied = send(port, &data).and_then(|_| commit(port));
            let closed = send(port, &[0xf5, 1]);
            applied.and(closed)
        }
    }
    fn profile(&self, port: &mut dyn Port) -> Result<u8, Error> {
        match self.fetch::<1>(port, 0x2c)? {
            [p @ 0..=4] => Ok(p),
            _ => Err(Error::UnexpectedReply),
        }
    }
    fn resolutions(&self) -> Vec<(u32, &'static str, [u8; 2])> {
        if self.0 == 0xfc61 {
            return vec![
                (500, "500 DPI", [14, 0]),
                (1000, "1000 DPI", [27, 0]),
                (2000, "2000 DPI", [53, 0]),
                (3000, "3000 DPI", [79, 0]),
                (4000, "4000 DPI", [106, 0]),
                (8000, "8000 DPI", [106, 1]),
            ];
        }
        let mut values = vec![
            (400, "400 DPI", [9, 0]),
            (500, "500 DPI", [11, 0]),
            (800, "800 DPI", [18, 0]),
            (1000, "1000 DPI", [22, 0]),
            (2000, "2000 DPI", [45, 0]),
            (3000, "3000 DPI", [67, 0]),
            (3200, "3200 DPI", [72, 0]),
            (6200, "6200 DPI", [140, 0]),
        ];
        if self.0 != 0xfc5f {
            values.extend([(6400, "6400 DPI", [72, 1]), (12400, "12400 DPI", [140, 1])])
        }
        values
    }
    fn stage(&self, p: u8, n: u8) -> u16 {
        base(p) + if self.0 == 0xfc5e { 4 } else { 2 } + 6 * u16::from(n - 1)
    }
}
impl Family for Holtek {
    fn place(&self) -> Place {
        Place {
            interface: Some(2),
            usages: &[(0xffa0, Some(1))],
        }
    }
    fn battery(&self, _: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let p = self.profile(port)?;
        let [code] = self.fetch(port, 0x32 + 2 * u16::from(p))?;
        let [active] = self.fetch(port, base(p))?;
        if !matches!(code, 1 | 2 | 4 | 8) || active > 4 {
            return Err(Error::UnexpectedReply);
        }
        let mut s = sheet(None)
            .with(
                S::PollingRate,
                mouse::polling_rate(1000 / u32::from(code), 1000),
            )
            .with(
                S::ActiveDpiStage,
                Input::range(u32::from(active) + 1, 1..=5, 1, Unit::Level),
            );
        s.profiles = Some(Profiles {
            active: p + 1,
            count: 5,
        });
        let choices = self.resolutions();
        let allowed = Choice::list(
            &choices
                .iter()
                .map(|&(n, label, _)| (n, label))
                .collect::<Vec<_>>(),
        );
        for n in 1..=5 {
            let [enabled, x, bx, y, by] = self.fetch(port, self.stage(p, n))?;
            if enabled == 0 {
                s.dpi_slots.push(0);
                continue;
            }
            s.dpi_slots.push(n.into());
            if [x, bx] == [y, by]
                && let Some(&(dpi, _, _)) = choices.iter().find(|r| r.2 == [x, bx])
            {
                s = s.with(S::DpiStage(n), Input::choice(dpi, &allowed))
            }
        }
        if matches!(self.0, 0xfc5e | 0xfc7a) {
            let [height] = self.fetch(port, 0x2a)?;
            if height < 3 {
                s = s.with(
                    S::LiftOff,
                    Input::choice(
                        height.into(),
                        &Choice::list(&[
                            (0, t!("aim.low")),
                            (1, t!("aim.medium")),
                            (2, t!("aim.high")),
                        ]),
                    ),
                )
            }
        }
        if self.profile(port)? != p {
            return Err(Error::ChangedMeanwhile);
        }
        Ok(s)
    }
    fn select_profile(&self, port: &mut dyn Port, shown: &Settings, num: u8) -> Result<(), Error> {
        let [p, pad] = self.fetch(port, 0x2c)?;
        if !(1..=5).contains(&num) || Some(p) != shown.profiles.map(|x| x.active - 1) {
            return Err(Error::ChangedMeanwhile);
        }
        self.store(port, 0x2c, &[num - 1, pad])
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let now = self.read(port)?;
        let p = now.profiles.ok_or(Error::UnexpectedReply)?.active - 1;
        let mut plan = Vec::new();
        for key in verified_edits(&now, before, draft)? {
            let n = draft.number(key).ok_or(Error::UnexpectedReply)?;
            let write = match key {
                S::PollingRate | S::LiftOff => {
                    let (at, b) = if key == S::PollingRate {
                        (0x32 + 2 * u16::from(p), (1000 / n) as u8)
                    } else {
                        (0x2a, n as u8)
                    };
                    let [_, pad] = self.fetch(port, at)?;
                    (at, vec![b, pad])
                }
                S::ActiveDpiStage if now.dpi_slots[n as usize - 1] != 0 => {
                    (base(p), vec![n as u8 - 1])
                }
                S::DpiStage(i) => {
                    let addr = self.stage(p, i);
                    let [enabled] = self.fetch(port, addr)?;
                    let (.., [lo, hi]) = self
                        .resolutions()
                        .into_iter()
                        .find(|r| r.0 == n)
                        .ok_or(Error::UnexpectedReply)?;
                    (addr, vec![enabled, lo, hi, lo, hi])
                }
                _ => return Err(Error::Unavailable),
            };
            plan.push(write);
        }
        for (addr, bytes) in plan {
            if self.profile(port)? != p {
                return Err(Error::ChangedMeanwhile);
            }
            self.store(port, addr, &bytes)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_banks_use_model_specific_records() {
        let ordinary = Holtek(0xfc4d);
        assert_eq!(ordinary.stage(0, 1), 0x44);
        assert_eq!(ordinary.stage(4, 5), 0x32c);
        assert_eq!(Holtek(0xfc5e).stage(0, 1), 0x46);
        assert!(Holtek(0xfc5f).resolutions().iter().all(|r| r.0 <= 6200));
        assert!(Holtek(0xfc61).resolutions().iter().all(|r| r.0 <= 8000));
    }
}
