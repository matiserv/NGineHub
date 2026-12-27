//! RY5088 and YC3121 use distinct page widths and profile addressing.
//! Only individual actuation and release entries can be changed. Each
//! operation verifies both columns and the original profile, including holes.
use super::*;
use ngine_core::device::{Identity, Magnetic, Unit};

const BAD: Error = Error::UnexpectedReply;

fn page(bus: &mut dyn Port, header: &[u8]) -> Result<[u8; 64], Error> {
    bus.send_feature(&packet(header))?;
    let data = bus.feature(0, 65)?;
    let [0, payload @ ..] = data.as_slice() else {
        return Err(BAD);
    };
    payload.try_into().map_err(|_| BAD)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Board {
    name: &'static str,
    version: u16,
    bank: u8,
}

impl Board {
    fn identify(bus: &mut dyn Port, pid: u16) -> Result<Self, Error> {
        let id = page(bus, &[0x8f])?;
        if id[0] != 0x8f {
            return Err(BAD);
        }
        let model = u16::from_le_bytes([id[1], id[2]]);
        if (pid, model) == (0x4015, 1466) {
            let fw = page(bus, &[0x80])?;
            let active = page(bus, &[0x85])?;
            if !fw.starts_with(&[0x80, 1, 2]) || active[0] != 0x85 || active[1] > 15 {
                return Err(Error::OtherModel);
            }
            return Ok(Self {
                name: K85,
                version: 0x0201,
                bank: active[1],
            });
        }
        let name = match (pid, model) {
            (0x502d, 2844) => R82,
            (0x502d, 2902) => X68,
            _ => return Err(Error::OtherModel),
        };
        let version = u16::from_le_bytes([id[7], id[8]]);
        if version < 0x0300 || version == 0xffff {
            return Err(Error::OtherModel);
        }
        let active = page(bus, &[0x84])?;
        if active[0] != 0x84
            || active[1] > 3
            || active[..8].iter().copied().fold(0u8, u8::wrapping_add) != 255
        {
            return Err(BAD);
        }
        Ok(Self {
            name,
            version,
            bank: active[1],
        })
    }

    fn width(self) -> usize {
        if self.name == K85 { 1 } else { 2 }
    }

    // Display in hundredths of a millimetre. Five-micron firmware values
    // are preserved exactly for unchanged slots and shown below the editor.
    fn hundredths(self, n: u16) -> Option<u32> {
        match self.version {
            0x0201 if n < 40 => Some((u32::from(n) + 1) * 10),
            0x0300..=0x04ff if (10..=330).contains(&n) => Some(n.into()),
            0x0500.. if (20..=660).contains(&n) => Some(u32::from(n).div_ceil(2)),
            _ => None,
        }
    }

    fn counts(self, n: u32) -> Result<u16, Error> {
        let n = u16::try_from(n).map_err(|_| BAD)?;
        match self.version {
            0x0201 if (10..=400).contains(&n) && n.is_multiple_of(10) => Ok(n / 10 - 1),
            0x0300..=0x04ff if (10..=330).contains(&n) => Ok(n),
            0x0500.. if (10..=330).contains(&n) => Ok(n * 2),
            _ => Err(BAD),
        }
    }
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    board: Board,
    assignments: [[u8; 4]; 128],
    columns: [[u16; 128]; 2],
}
impl Snapshot {
    fn read(bus: &mut dyn Port, pid: u16) -> Result<Self, Error> {
        let board = Board::identify(bus, pid)?;
        let mut assignments = [[0; 4]; 128];
        for (i, chunk) in assignments.as_chunks_mut::<16>().0.iter_mut().enumerate() {
            let bytes = if board.name == K85 {
                page(bus, &[0x89, board.bank, i as u8])?
            } else {
                page(bus, &[0x8a, board.bank, 0xff, i as u8])?
            };
            chunk.copy_from_slice(bytes.as_chunks::<4>().0);
        }
        let mut columns = [[0; 128]; 2];
        for (field, values) in columns.iter_mut().enumerate() {
            for (i, chunk) in values.chunks_mut(64 / board.width()).enumerate() {
                let bytes = page(bus, &[0xe5, field as u8, 1, i as u8])?;
                for (value, raw) in chunk.iter_mut().zip(bytes.chunks(board.width())) {
                    *value = u16::from_le_bytes([raw[0], raw.get(1).copied().unwrap_or_default()]);
                }
            }
            if Board::identify(bus, pid)? != board {
                return Err(Error::ChangedMeanwhile);
            }
        }
        Ok(Self {
            board,
            assignments,
            columns,
        })
    }

    fn state(&self) -> Result<Settings, Error> {
        let board = self.board;
        let mut state = Settings::new(Storage::Device, Origin::Device);
        state.own_name = Some(board.name);
        state.identity = Identity::Own(format!("{}-{:04x}", board.name, board.version));
        state.physical_profile = Some(board.bank.into());
        let index = if board.name == K85 {
            board.bank / 4
        } else {
            board.bank
        };
        state
            .details
            .push((t!("device.profile").into(), (index + 1).to_string()));
        state.details.push((
            "FW".into(),
            format!("{:x}.{:02x}", board.version >> 8, board.version & 255),
        ));
        let (max, step) = if board.name == K85 {
            (400, 10)
        } else {
            (330, 1)
        };
        for (slot, assignment) in self.assignments.iter().enumerate() {
            let usage = assignment[2];
            if !matches!(usage,4..=0x73|0xe0..=0xe7) {
                continue;
            }
            let raw = [self.columns[0][slot], self.columns[1][slot]];
            let [Some(a), Some(b)] = raw.map(|v| board.hundredths(v)) else {
                continue;
            };
            let key = 256 + slot as u16;
            for (kind, n) in [(Magnetic::Actuation, a), (Magnetic::Release, b)] {
                state = state.with(
                    Setting::Magnetic(key, kind),
                    Input::range(n, 10..=max, step, Unit::Travel),
                );
            }
            // Assignment, not a physical legend. Show the unrounded factory values.
            let distances = raw.map(|value| {
                let mm = if board.version >= 0x500 {
                    f32::from(value) / 200.
                } else {
                    board.hundredths(value).unwrap_or_default() as f32 / 100.
                };
                ngine_core::i18n::decimal(mm, 3)
            });
            state.details.push((
                Magnetic::key(key),
                format!(
                    "{} · {} / {} mm",
                    Magnetic::key(usage.into()),
                    distances[0],
                    distances[1]
                ),
            ));
        }
        if state.is_empty() {
            return Err(BAD);
        }
        Ok(state)
    }
}

pub(super) fn settings(
    bus: &mut dyn Port,
    pid: u16,
    change: Option<(&Settings, &Settings)>,
) -> Result<Settings, Error> {
    let mut image = Snapshot::read(bus, pid)?;
    let state = image.state()?;
    let Some((before, after)) = change else {
        return Ok(state);
    };
    if !state.same_profile(before)
        || !state.same_profile(after)
        || state.identity != before.identity
        || state.details != before.details
        || Snapshot::read(bus, pid)? != image
    {
        return Err(Error::ChangedMeanwhile);
    }
    let mut edits = Vec::new();
    for key in after.changed_from(before) {
        let Setting::Magnetic(id, field) = key else {
            return Err(Error::Unavailable);
        };
        let column = match field {
            Magnetic::Actuation => 0,
            Magnetic::Release => 1,
            _ => return Err(Error::Unavailable),
        };
        let slot = id.checked_sub(256).filter(|n| *n < 128).ok_or(BAD)? as u8;
        if state.value(key).is_none() || state.value(key) != before.value(key) {
            return Err(Error::ChangedMeanwhile);
        }
        let value = image.board.counts(after.number(key).ok_or(BAD)?)?;
        edits.push((column, slot, value));
    }
    for (column, slot, value) in edits {
        if Board::identify(bus, pid)? != image.board {
            return Err(Error::ChangedMeanwhile);
        }
        let mut report = packet(&[0x65, column, 0, slot, 1]);
        report[9..11].copy_from_slice(&value.to_le_bytes());
        bus.send_feature(&report)?;
        bus.pause(Duration::from_millis(30));
        image.columns[column as usize][slot as usize] = value;
        if Snapshot::read(bus, pid)? != image {
            return Err(Error::NotConfirmed);
        }
    }
    image.state()
}
