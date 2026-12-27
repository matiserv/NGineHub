//! Wired Endgame Gear OT. Refuse mismatched headers, partial blocks and
//! profiles that moved between the user edit and the six-block commit.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    device::{Battery, Error, Input, Setting as S, Settings, Value},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};
use std::time::Duration;

pub struct Ot(pub u16);

type Packet = [u8; 64];
struct Image {
    main: Packet,
    buttons: Packet,
    name: Packet,
    y: Packet,
    link: Packet,
    light: Packet,
}

fn request(port: &mut dyn Port, command: u8, data: &[u8]) -> Result<Packet, Error> {
    let mut packet = [0; 64];
    packet[1] = command;
    packet[3..3 + data.len()].copy_from_slice(data);
    port.send_feature(&packet)?;
    for _ in 0..10 {
        port.pause(Duration::from_millis(5));
        let raw = port.feature(0, 64)?;
        let mut reply = [0; 64];
        match raw.as_slice() {
            [0, ..] if raw.len() == 64 => reply.copy_from_slice(&raw),
            _ if raw.len() == 63 => reply[1..].copy_from_slice(&raw),
            _ => return Err(Error::UnexpectedReply),
        }
        match reply[1] {
            0x14 if command == 0x13 => return Ok(reply),
            0 | 0x14 => continue,
            0x15 if reply[2] == 0 => return Ok(reply),
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::UnexpectedReply)
}

impl Image {
    fn load(port: &mut dyn Port) -> Result<Self, Error> {
        // Fixed session greeting of the wired configurator. No reset, firmware
        // changes, profile activation or unsolicited RGB writes.
        request(port, 0x13, b"GEGJGYIKDCGBE9DWDKB27EAA7K9Z5J1P")?;
        request(port, 0x11, &[])?;
        let main = request(port, 0x33, &[0, 0])?;
        if main[3] != 0
            || main[4] != 0
            || !(1..=5).contains(&main[6])
            || main[5] > main[6]
            || main[19] > 3
            || main[20] > 3
        {
            return Err(Error::UnexpectedReply);
        }
        let mut read = |block| {
            let frame = request(port, 0x33, &[block, 0])?;
            if frame[3] != block || frame[4..7] != main[4..7] {
                return Err(Error::UnexpectedReply);
            }
            Ok(frame)
        };
        Ok(Self {
            buttons: read(1)?,
            name: read(2)?,
            y: read(3)?,
            link: read(4)?,
            light: read(6)?,
            main,
        })
    }

    fn send(self, port: &mut dyn Port) -> Result<(), Error> {
        // The last packet commits the operation. Never echo telemetry or
        // reserved tail bytes into profile memory.
        for (frame, valid) in [
            (self.buttons, 28),
            (self.name, 39),
            (self.y, 15),
            (self.link, 8),
            (self.light, 13),
            (self.main, 53),
        ] {
            let mut out = [0; 64];
            out[1] = 0x34;
            out[3..valid].copy_from_slice(&frame[3..valid]);
            port.send_feature(&out)?;
            port.pause(Duration::from_millis(6));
        }
        Ok(())
    }
}

fn flag(s: S) -> Option<u16> {
    Some(match s {
        S::AngleSnapping => 1 << 3,
        S::MotionSync => 1 << 5,
        S::RippleControl => 1 << 6,
        S::SlamClick => 1 << 15,
        _ => return None,
    })
}

impl Ot {
    fn describe(&self, image: &Image) -> Result<Settings, Error> {
        let p = &image.main;
        let mut s = sheet(None);
        let max = match self.0 {
            0x1903 => 19_000,
            0x1905 | 0x1906 => 26_000,
            _ => return Err(Error::Unavailable),
        };
        s.physical_profile = Some(u16::from_le_bytes([p[4], p[5]]));
        s.details
            .push((t!("aim.profile").into(), format!("{} / {}", p[5], p[6])));
        for n in 1..=4 {
            let i = 2 * (n as usize - 1) + 7;
            for (key, src) in [(S::DpiStage(n), p), (S::DpiStageVertical(n), &image.y)] {
                let dpi = u16::from_le_bytes([src[i], src[i + 1]]) as u32;
                if !(50..=max).contains(&dpi) || !dpi.is_multiple_of(50) {
                    return Err(Error::UnexpectedReply);
                }
                s = s.with(key, mouse::dpi(dpi, 50..=max, 50));
            }
        }
        let flags = u16::from_le_bytes([p[15], p[16]]);
        for key in [
            S::AngleSnapping,
            S::MotionSync,
            S::RippleControl,
            S::SlamClick,
        ] {
            // Responsive and smooth sync are separate modes. Preserve
            // responsive mode where the UI cannot distinguish both.
            if key != S::MotionSync || flags & (1 << 14) == 0 {
                s = s.with(key, Input::Toggle(flags & flag(key).unwrap() != 0));
            }
        }
        Ok(
            s.with(S::PollingRate, mouse::polling_rate(1000 >> p[20], 1000))
                .with(S::LiftOff, mouse::lift_off(p[26])),
        )
    }
}

impl Family for Ot {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: &[(0xffa1, Some(0x00a5))],
        }
    }
    fn battery(&self, _: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        self.describe(&Image::load(port)?)
    }
    fn reshape(&self, key: S, mut s: Settings) -> Settings {
        if matches!(key, S::DpiStage(_) | S::DpiStageVertical(_))
            && let Some(n) = s.number(key)
            && n > 10000
        {
            s.set(key, Value::Number((n + 50) / 100 * 100));
        }
        s
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let mut img = Image::load(port)?;
        let now = self.describe(&img)?;
        let edits = verified_edits(&now, before, draft)?;
        if edits.is_empty() {
            return Ok(());
        }
        for key in edits {
            let num = || draft.number(key).ok_or(Error::UnexpectedReply);
            match key {
                S::DpiStage(n) | S::DpiStageVertical(n) => {
                    let dpi = num()?;
                    if dpi > 10000 && dpi % 100 != 0 {
                        return Err(Error::UnexpectedReply);
                    }
                    let dest = if matches!(key, S::DpiStage(_)) {
                        &mut img.main
                    } else {
                        &mut img.y
                    };
                    let i = 7 + 2 * (n as usize - 1);
                    dest[i..i + 2].copy_from_slice(&(dpi as u16).to_le_bytes());
                }
                S::PollingRate => img.main[20] = (1000 / num()?).trailing_zeros() as u8,
                S::LiftOff => img.main[26] = num()? as u8,
                _ => {
                    let mask = flag(key).ok_or(Error::Unavailable)?;
                    let old = u16::from_le_bytes([img.main[15], img.main[16]]);
                    let bits = if draft.is_on(key) == Some(true) {
                        old | mask
                    } else {
                        old & !mask
                    };
                    img.main[15..17].copy_from_slice(&bits.to_le_bytes());
                }
            }
        }
        img.send(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Sim {
        sent: Vec<Vec<u8>>,
        blocks: Vec<Packet>,
        wrong_block: bool,
    }
    impl Sim {
        fn new() -> Self {
            let mut blocks = vec![[0; 64]; 7];
            for (n, b) in blocks.iter_mut().enumerate() {
                b[1] = 0x15;
                b[3] = n as u8;
                b[6] = 3;
            }
            for i in [7, 9, 11, 13] {
                for b in [0, 3] {
                    blocks[b][i..i + 2].copy_from_slice(&1200u16.to_le_bytes());
                }
            }
            blocks[2][11] = 0xfa;
            blocks[0][26] = 1;
            Self {
                blocks,
                ..Default::default()
            }
        }
    }
    impl Port for Sim {
        fn send_feature(&mut self, frame: &[u8]) -> Result<(), Error> {
            assert!(matches!(frame[1], 0x11 | 0x13 | 0x33 | 0x34));
            if frame[1] == 0x34 {
                self.blocks[frame[3] as usize][3..].copy_from_slice(&frame[3..]);
            }
            self.sent.push(frame.to_vec());
            Ok(())
        }
        fn feature(&mut self, id: u8, size: usize) -> Result<Vec<u8>, Error> {
            assert_eq!((id, size), (0, 64));
            let q = self.sent.last().unwrap();
            let index = if q[1] == 0x33 { q[3] } else { 0 };
            let mut reply = self.blocks[index as usize];
            if self.wrong_block && index == 4 {
                reply[3] = 3;
            }
            Ok(reply.to_vec())
        }
        fn pause(&mut self, _: Duration) {}
        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }
    }

    #[test]
    fn ot_edits_keep_other_blocks_and_separate_axes() {
        let mut sim = Sim::new();
        let edits = [
            (S::DpiStageVertical(2), Value::Number(12050)),
            (S::SlamClick, Value::Toggle(true)),
            (S::PollingRate, Value::Number(250)),
        ];
        let now = super::super::change(&Ot(0x1906), &mut sim, &edits).unwrap();
        assert_eq!(now.number(S::DpiStage(2)), Some(1200));
        assert_eq!(now.number(S::DpiStageVertical(2)), Some(12100));
        assert_eq!(sim.blocks[2][11], 0xfa);
        assert_eq!(sim.blocks[0][16], 0x80);
        assert_eq!(
            sim.sent
                .iter()
                .filter(|p| p[1] == 0x34)
                .map(|p| p[3])
                .collect::<Vec<_>>(),
            [1, 2, 3, 4, 6, 0]
        );
    }

    #[test]
    fn stale_profile_or_repeated_block_prevents_any_commit() {
        let mouse = Ot(0x1903);
        let mut sim = Sim::new();
        let before = mouse.read(&mut sim).unwrap();
        let mut edit = before.clone();
        assert!(!edit.set(S::DpiStage(1), Value::Number(20000)));
        assert!(edit.set(S::LiftOff, Value::Number(2)));
        for b in &mut sim.blocks {
            b[5] = 1;
        }
        assert_eq!(
            mouse.write(&mut sim, &before, &edit),
            Err(Error::ChangedMeanwhile)
        );
        sim.wrong_block = true;
        assert_eq!(
            mouse.write(&mut sim, &before, &edit),
            Err(Error::UnexpectedReply)
        );
        assert!(!sim.sent.iter().any(|p| p[1] == 0x34));
    }
}
