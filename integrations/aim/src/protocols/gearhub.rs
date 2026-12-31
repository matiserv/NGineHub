//! RongYuan GearHub V5 and RY6601. VID/PID selects only the transport.
//! Check the mouse's own ID and profile on every open and again before writing.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    config::Rgb,
    device::{Battery, Choice, Error, Identity, Input, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;
type Block = [u8; 64];
const RATES: [(u32, u8); 7] = [
    (125, 8),
    (250, 4),
    (500, 2),
    (1000, 1),
    (2000, 132),
    (4000, 130),
    (8000, 129),
];
pub struct Gear(pub u16);

fn block(data: &[u8]) -> Block {
    let mut b = [0; 64];
    b[..data.len()].copy_from_slice(data);
    b
}
fn checked(mut b: Block) -> Block {
    b[7] = b[..7].iter().fold(255u8, |a, n| a.wrapping_sub(*n));
    b
}
fn send(port: &mut dyn Port, data: &[u8]) -> Result<(), Error> {
    let mut p = [0; 65];
    p[1..=data.len()].copy_from_slice(data);
    port.send_feature(&p)
}
fn receive(port: &mut dyn Port) -> Result<Block, Error> {
    port.pause(Duration::from_millis(10));
    let bytes = port.feature(0, 65)?;
    match bytes.as_slice() {
        [0, body @ ..] => body.try_into().map_err(|_| Error::UnexpectedReply),
        _ => Err(Error::UnexpectedReply),
    }
}
fn status(port: &mut dyn Port) -> Result<Block, Error> {
    send(port, &[0xf7])?;
    let b = receive(port)?;
    if b[4] != 0 {
        return Err(Error::Asleep);
    }
    if b.iter().all(|&b| b == 0) || b[0] > 1 || b[5] > 1 {
        return Err(Error::UnexpectedReply);
    }
    Ok(b)
}
fn ready(port: &mut dyn Port, slot: usize) -> Result<(), Error> {
    for _ in 0..15 {
        if status(port)?[slot] == 1 {
            return Ok(());
        }
        port.pause(Duration::from_millis(10));
    }
    Err(Error::Asleep)
}
fn bluetooth(port: &mut dyn Port, request: &[u8; 66], reading: bool) -> Result<Block, Error> {
    port.send_output(request)?;
    if !reading {
        port.pause(Duration::from_millis(600));
        return Ok([0; 64]);
    }
    for _ in 0..15 {
        let Some(reply) = port.input(6, Duration::from_millis(200))? else {
            continue;
        };
        if reply.len() < 66 || reply[0] != 6 || reply[..66] == request[..] {
            continue;
        }
        if request[1] == 0x77 {
            if reply[1] == 0x88 {
                return Err(Error::Asleep);
            }
            if reply[1] != 0x77 {
                continue;
            }
        } else if reply[1..3] != request[1..3] {
            continue;
        }
        return reply[2..66].try_into().map_err(|_| Error::UnexpectedReply);
    }
    Err(Error::Asleep)
}
fn mouse_model(id: u32) -> Option<(&'static str, u32)> {
    Some(match id {
        1851 => ("AJAZZ AJ179 Pro", 26000),
        1755 => ("AJAZZ AJ159 Apex", 42000),
        2285 => ("Lingbao M5 Pro", 26000),
        1893 | 3009 => ("Attack Shark R2", 42000),
        1643 | 3485 => ("Attack Shark R3", 26000),
        3309 | 3310 => ("Attack Shark R3 PAW3950", 42000),
        1660 => ("Attack Shark X3 Pro", 26000),
        3854 => ("Xinmeng M3", 24000),
        _ => return None,
    })
}
struct Snapshot {
    id: u32,
    options: Block,
    dpi: Block,
    s: Settings,
}
impl Gear {
    fn ble(&self) -> bool {
        matches!(self.0, 0x402c | 0x503c)
    }
    fn relay(&self) -> bool {
        matches!(self.0, 0x402d | 0x5007 | 0x5045)
    }
    fn ry(&self) -> bool {
        matches!(self.0, 0x5043 | 0x5045 | 0x503c)
    }
    fn exchange(&self, port: &mut dyn Port, data: Block, read: bool) -> Result<Block, Error> {
        let q = checked(data);
        if self.ble() {
            let mut out = [0; 66];
            out[0..2].copy_from_slice(&[6, 0x55]);
            out[2..].copy_from_slice(&q);
            return bluetooth(port, &out, read);
        }
        let result = (|| {
            if self.relay() {
                send(port, &[0xf6, 5])?;
                ready(port, 5)?
            }
            send(port, &q)?;
            if !read {
                port.pause(Duration::from_millis(60));
                return Ok([0; 64]);
            }
            if self.relay() {
                ready(port, 0)?;
                send(port, &[0xfc])?
            }
            let ans = receive(port)?;
            if ans == q || ans[0] != q[0] {
                return Err(Error::UnexpectedReply);
            }
            Ok(ans)
        })();
        if result.is_err() && self.relay() {
            let _ = send(port, &[0xf6, 0]);
        }
        result
    }
    fn identify(&self, port: &mut dyn Port) -> Result<u32, Error> {
        if !self.ble() && port.feature_size(0) != Some(65) {
            return Err(Error::OtherModel);
        }
        let reply = self.exchange(port, block(&[0x8f]), true)?;
        let id = u32::from_le_bytes([reply[1], reply[2], reply[3], reply[4]]);
        if (id == 3854) != self.ry() || mouse_model(id).is_none() {
            return Err(Error::OtherModel);
        }
        Ok(id)
    }
    fn power(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        let percent = if self.ble() {
            let mut out = [0; 66];
            out[..2].copy_from_slice(&[6, 0x77]);
            bluetooth(port, &out, true)?[0]
        } else if self.relay() {
            status(port)?[2]
        } else {
            return Ok(None);
        };
        Ok((percent <= 100).then_some(Battery {
            percent,
            charging: None,
        }))
    }
    fn load(&self, port: &mut dyn Port) -> Result<Snapshot, Error> {
        let id = self.identify(port)?;
        let options = self.exchange(port, block(&[if self.ry() { 0x9f } else { 0xd3 }]), true)?;
        let profile = if self.ry() { options[8] } else { 0 };
        if profile >= 8 {
            return Err(Error::UnexpectedReply);
        }
        let dpi = self.exchange(
            port,
            block(&[if self.ry() { 0x90 } else { 0xd4 }, profile]),
            true,
        )?;
        let s = self.describe(id, &options, &dpi, self.power(port).ok().flatten())?;
        Ok(Snapshot {
            id,
            options,
            dpi,
            s,
        })
    }
    fn sleep_offset(&self) -> usize {
        match (self.ry(), self.ble()) {
            (true, true) => 13,
            (true, false) => 11,
            (false, true) => 40,
            (false, false) => 44,
        }
    }
    fn describe(
        &self,
        id: u32,
        p: &Block,
        d: &Block,
        battery: Option<Battery>,
    ) -> Result<Settings, Error> {
        let (name, max) = mouse_model(id).ok_or(Error::OtherModel)?;
        let mut s = sheet(battery);
        s.identity = Identity::Own(format!("gear:{id}"));
        s.own_name = Some(name);
        let (rate, debounce, snap, ripple) = if self.ry() {
            if p[18] > 1 {
                return Err(Error::UnexpectedReply);
            }
            (p[15], p[9], p[17], p[18] == 1)
        } else {
            (p[9], p[10], p[53], p[12] & 4 != 0)
        };
        s.physical_profile = Some(if self.ry() { u16::from(p[8]) } else { 0 });
        let minimum = u32::from(self.ry());
        let rate = mouse::rate_from_code(&RATES, rate).ok_or(Error::UnexpectedReply)?;
        if snap > 1 || !(minimum..=10).contains(&u32::from(debounce)) || !(1..=8).contains(&d[3]) {
            return Err(Error::UnexpectedReply);
        }
        let cap = if self.ry() || !self.relay() {
            1000
        } else {
            8000
        };
        let at = self.sleep_offset();
        let seconds = u16::from_le_bytes([p[at], p[at + 1]]);
        let mut times = vec![
            (0, t!("device.off")),
            (15, "15 s"),
            (30, "30 s"),
            (60, "1 min"),
            (300, "5 min"),
        ];
        if self.ry() {
            times.extend([(600, "10 min"), (1800, "30 min")])
        } else {
            times.insert(4, (120, "2 min"))
        }
        s = s
            .with(S::PollingRate, mouse::polling_rate(rate, cap))
            .with(
                S::Debounce,
                Input::range(debounce.into(), minimum..=10, 1, Unit::Milliseconds),
            )
            .with(S::AngleSnapping, Input::Toggle(snap == 1))
            .with(S::RippleControl, Input::Toggle(ripple))
            .with(
                S::SleepTime,
                Input::choice(seconds.into(), &Choice::list(&times)),
            );
        if !self.ry() {
            let choices = [(0, "0.7 mm"), (1, "1 mm"), (2, "2 mm")];
            let common = [(0, "1 mm"), (1, "2 mm")];
            let list: &[(u32, &str)] = if max == 42000 { &choices } else { &common };
            s = s.with(S::LiftOff, Input::choice(p[52].into(), &Choice::list(list)))
        }
        for i in 0..usize::from(d[3]) {
            let word = |a| u16::from_le_bytes([d[a + i * 2], d[a + i * 2 + 1]]) as u32;
            let (x, y) = (word(8), word(24));
            if x == 0 && y == 0 {
                continue;
            }
            if !(50..=max).contains(&x) || !(50..=max).contains(&y) {
                return Err(Error::UnexpectedReply);
            }
            s.dpi_slots.push(i);
            let n = s.dpi_slots.len() as u8;
            let c = 40 + 3 * i;
            s = s
                .with(S::DpiStage(n), mouse::dpi(x, 50..=max, 50))
                .with(S::DpiStageVertical(n), mouse::dpi(y, 50..=max, 50))
                .with(
                    S::DpiStageColour(n),
                    Input::Colour(Rgb(d[c], d[c + 1], d[c + 2])),
                );
            if x == y {
                s.linked_axes.push(n)
            }
        }
        let active = s
            .dpi_slots
            .iter()
            .position(|&i| i == usize::from(d[2]))
            .ok_or(Error::UnexpectedReply)?;
        let count = s.dpi_slots.len() as u32;
        Ok(s.with(
            S::ActiveDpiStage,
            Input::range(active as u32 + 1, 1..=count, 1, Unit::Level),
        ))
    }

    fn patches(
        &self,
        now: &Snapshot,
        before: &Settings,
        draft: &Settings,
    ) -> Result<Vec<Block>, Error> {
        if before.dpi_slots != now.s.dpi_slots {
            return Err(Error::ChangedMeanwhile);
        }
        let edits = verified_edits(&now.s, before, draft)?;
        let mut options = now.options;
        let mut dpi = now.dpi;
        let slot = |i: u8| {
            now.s
                .dpi_slots
                .get(usize::from(i).wrapping_sub(1))
                .copied()
                .ok_or(Error::UnexpectedReply)
        };
        let mut patches = Vec::new();
        for key in edits {
            let value = draft.number(key).unwrap_or_default();
            let b = value as u8;
            let flag = u8::from(draft.is_on(key) == Some(true));
            match key {
                S::DpiStage(n) | S::DpiStageVertical(n) => {
                    let off = if matches!(key, S::DpiStage(_)) { 8 } else { 24 } + 2 * slot(n)?;
                    dpi[off..off + 2].copy_from_slice(&(value as u16).to_le_bytes());
                }
                S::DpiStageColour(n) => {
                    let off = 40 + 3 * slot(n)?;
                    let Rgb(r, g, b) = draft.colour(key).ok_or(Error::UnexpectedReply)?;
                    dpi[off..off + 3].copy_from_slice(&[r, g, b])
                }
                S::ActiveDpiStage => dpi[2] = slot(b)? as u8,
                S::PollingRate => {
                    let code = mouse::rate_code(&RATES, value).ok_or(Error::UnexpectedReply)?;
                    if self.ry() {
                        patches.push(block(&[8, code]))
                    } else {
                        options[9] = code
                    }
                }
                S::Debounce if self.ry() => patches.push(block(&[4, b])),
                S::Debounce => options[10] = b,
                S::LiftOff if !self.ry() => options[52] = b,
                S::AngleSnapping if self.ry() => patches.push(block(&[0x12, flag])),
                S::AngleSnapping => options[53] = flag,
                S::RippleControl if self.ry() => patches.push(block(&[0x13, flag])),
                S::RippleControl => options[12] = options[12] & !4 | (flag << 2),
                S::SleepTime => {
                    let [lo, hi] = (value as u16).to_le_bytes();
                    if self.ry() {
                        patches.push(block(&[if self.ble() { 7 } else { 6 }, lo, hi]))
                    } else {
                        let off = self.sleep_offset();
                        options[off..off + 2].copy_from_slice(&[lo, hi]);
                    }
                }
                _ => return Err(Error::Unavailable),
            }
        }
        if options != now.options {
            options[..8].fill(0);
            options[0] = 0x53;
            options[17..19].copy_from_slice(&[255, 8]);
            patches.push(options)
        }
        if dpi != now.dpi {
            dpi[0] = if self.ry() { 0x10 } else { 0x54 };
            dpi[1] = now.s.physical_profile.ok_or(Error::UnexpectedReply)? as u8;
            dpi[4..8].fill(0);
            patches.push(dpi);
        }
        Ok(patches)
    }
}
impl Family for Gear {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: if self.ble() {
                &[(0xff55, Some(0x0202))]
            } else {
                &[(0xffff, Some(2))]
            },
        }
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        if !self.ble() && !self.relay() {
            return Ok(None);
        }
        self.identify(port)?;
        self.power(port)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(self.load(port)?.s)
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let now = self.load(port)?;
        for patch in self.patches(&now, before, draft)? {
            if self.identify(port)? != now.id {
                return Err(Error::ChangedMeanwhile);
            }
            self.exchange(port, patch, false)?;
        }
        Ok(())
    }
}
/// Infinity .100 shares the radio VID/PID with GearHub. Its relay protocol
/// needs a different transfer length handshake. Never enter relay mode:
/// receiver status already contains the mouse's level, distinct from the spare.
pub struct Infinity(pub u16);

fn am_power(r: Block) -> Result<Option<Battery>, Error> {
    if r[0] != 0xd6 {
        return Err(Error::UnexpectedReply);
    }
    if r[2] == 0 || r[3] > 100 {
        return Ok(None);
    }
    Ok(Some(Battery {
        percent: r[3],
        charging: match r[1] {
            0 | 2 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }))
}
impl Family for Infinity {
    fn place(&self) -> Place {
        Gear(self.0).place()
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let gear = Gear(self.0);
        if !gear.ble() && port.feature_size(0) != Some(65) {
            return Err(Error::OtherModel);
        }
        let battery = match self.0 {
            0x5007 | 0x402c => gear.power(port)?,
            0x402a => {
                let id = gear.exchange(port, block(&[0x8f]), true)?;
                if u32::from_le_bytes([id[1], id[2], id[3], id[4]]) != 2222 {
                    return Err(Error::OtherModel);
                }
                am_power(gear.exchange(port, block(&[0xd6]), true)?)?
            }
            _ => return Err(Error::OtherModel),
        };
        Ok(sheet(battery))
    }
}
#[test]
fn am_valid_zero_is_distinct_from_unknown() {
    assert_eq!(
        am_power(block(&[0xd6, 1, 1, 0])).unwrap().unwrap().percent,
        0
    );
    assert!(am_power(block(&[0xd6, 2, 0, 100])).unwrap().is_none());
    assert!(am_power(block(&[0xd6, 1, 1, 255])).unwrap().is_none());
}
#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    fn loaded(g: &Gear) -> Snapshot {
        let (id, mut options) = if g.ry() {
            (3854, block(&[0x9f]))
        } else {
            (1851, block(&[0xd3]))
        };
        options[9] = 1;
        options[12] = 65;
        options[15] = 1;
        options[40] = 120;
        options[44] = 30;
        let mut dpi = block(&[0xd4, 0, 0, 8]);
        dpi[8..10].copy_from_slice(&600u16.to_le_bytes());
        dpi[24..26].copy_from_slice(&600u16.to_le_bytes());
        dpi[63] = 234;
        let s = g.describe(id, &options, &dpi, None).unwrap();
        Snapshot {
            id,
            options,
            dpi,
            s,
        }
    }
    #[test]
    fn v5_and_ry_have_independent_write_dialects() {
        for g in [Gear(0x5045), Gear(0x402d)] {
            let now = loaded(&g);
            let mut settings = now.s.clone();
            settings.set(S::RippleControl, Value::Toggle(true));
            settings.set(S::DpiStage(1), Value::Number(1200));
            let out = g.patches(&now, &now.s, &settings).unwrap();
            assert_eq!(out.len(), 2);
            if g.ry() {
                assert_eq!(out[0], block(&[0x13, 1]));
                assert_eq!(out[1][0], 0x10)
            } else {
                assert_eq!(out[0][0], 0x53);
                assert_eq!(out[0][12], 69);
                assert_eq!(out[1][0], 0x54)
            }
            assert_eq!(out[1][63], 234);
            assert_eq!(out[1][8..10], 1200u16.to_le_bytes());
            assert_eq!(out[1][24..26], 1200u16.to_le_bytes());
            assert_eq!(
                checked(out[1])[..8]
                    .iter()
                    .fold(0u8, |a, n| a.wrapping_add(*n)),
                255
            );
        }
    }
    #[test]
    fn a_replacement_mouse_is_not_a_valid_target() {
        let g = Gear(0x402d);
        let now = loaded(&g);
        let mut before = now.s.clone();
        before.identity = Identity::Own("gear:1755".into());
        assert_eq!(
            g.patches(&now, &before, &now.s),
            Err(Error::ChangedMeanwhile)
        );
        assert_eq!(mouse_model(1851), Some(("AJAZZ AJ179 Pro", 26000)));
        assert!(mouse_model(0).is_none());
    }
}
