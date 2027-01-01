//! KC_HE shares the wired VIA collection. The physical geometry below is
//! based on Keychron's firmware page and official VIA and Launcher files.
//! Never send HE commands to a shared Link receiver or Vial firmware.
use ngine_core::{
    adapters::UsbInstance,
    device::{Error, Input, KeyTravel, Magnetic, Profiles, Setting, Settings, Unit},
    protocols::qmk::{self, Port, Report, keymap},
};
use std::collections::BTreeSet;

pub(crate) mod axes;

const BAD: Error = Error::UnexpectedReply;

#[derive(Clone, Copy)]
pub struct Model {
    pub name: &'static str,
    pub matrix: (u8, u8),
    pub travel: bool,
}

pub fn model(pid: u16) -> Option<Model> {
    let (name, matrix) = match pid {
        0x0b00..=0x0b02 => ("Keychron Q0 HE", (6, 5)),
        0x0b10..=0x0b17 => ("Keychron Q1 HE", (6, 15)),
        0x0b20 => ("Keychron Q2 HE", (5, 15)),
        0x0b30..=0x0b34 => ("Keychron Q3 HE", (6, 16)),
        0x0b40 => ("Keychron Q4 HE", (5, 14)),
        0x0b50..=0x0b53 => ("Keychron Q5 HE", (6, 19)),
        0x0b60..=0x0b66 => ("Keychron Q6 HE", (6, 21)),
        0x0bb0 => ("Keychron Q11 HE", (6, 15)),
        0x0bc0 | 0x0bc1 => ("Keychron Q12 HE", (6, 19)),
        0x0e20..=0x0e22 | 0x0e24..=0x0e27 | 0x0e2a => ("Keychron K2 HE", (6, 16)),
        0x0e40..=0x0e43 | 0x0e45 | 0x0e46 => ("Keychron K4 HE", (6, 19)),
        0x0e60 | 0x0e61 => ("Keychron K6 HE", (5, 15)),
        0x0e80..=0x0e86 => ("Keychron K8 HE", (6, 16)),
        0x0ea0..=0x0ea4 | 0x0ea6 | 0x0ea7 | 0x0ea9 | 0x0eaa | 0x0ead => {
            ("Keychron K10 HE", (6, 21))
        }
        0x1010..=0x1013 | 0x1016 => ("Keychron Q1 HE 8K", (6, 16)),
        0x1030 | 0x1031 => ("Keychron Q3 HE 8K", (6, 17)),
        0x1032 => ("Keychron Q3 HE 8K", (6, 18)),
        0x1060 => ("Keychron Q6 HE 8K", (6, 22)),
        _ => return None,
    };
    Some(Model {
        name,
        matrix,
        travel: pid < 0x1000,
    })
}

pub fn models() -> impl Iterator<Item = (u16, Model)> {
    (0x0b00..=0x1060).filter_map(|pid| model(pid).map(|m| (pid, m)))
}

pub fn board(b: &crate::board::Board) -> Option<Model> {
    if b.has_vial_mark || b.usb.vid != 0x3434 {
        return None;
    }
    model(b.usb.pid)
}

pub fn identity(port: &mut dyn Port, pid: u16) -> Result<keymap::Identity, Error> {
    let mut ask = [0; 32];
    ask[0] = 1;
    let r = port.exchange(ask)?;
    let via = u16::from_be_bytes([r[1], r[2]]);
    if r[0] != 1
        || !(9..=13).contains(&via)
        || !(r[3..].iter().all(|&b| b == 0)
            || (r[3..5] == [0x34, 0x34] && r[5..7] == pid.to_be_bytes()))
    {
        return Err(Error::OtherModel);
    }
    Ok(keymap::Identity { via, vial: None })
}

fn call(port: &mut dyn Port, command: u8, args: &[u8]) -> Result<Report, Error> {
    let mut report = [0; 32];
    report[0] = 0xa9;
    report[1] = command;
    report[2..]
        .get_mut(..args.len())
        .ok_or(BAD)?
        .copy_from_slice(args);
    let reply = port.exchange(report)?;
    if reply[..2] != report[..2] {
        return Err(BAD);
    }
    Ok(reply)
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Bank {
    version: u8,
    at: u8,
    count: u8,
    size: u16,
    microns: u16,
    slots: Option<(u8, u8)>,
    axis: bool,
}

impl Bank {
    fn query(port: &mut dyn Port) -> Result<Self, Error> {
        let version_info = call(port, 1, &[])?;
        let version = version_info[2];
        if !(1..=5).contains(&version) {
            return Err(Error::OtherModel);
        }
        let r = call(port, 0x10, &[])?;
        let size = u16::from_le_bytes([r[4], r[5]]);
        if !(1..=16).contains(&r[3]) || r[2] >= r[3] || !(32..=16384).contains(&size) {
            return Err(BAD);
        }
        let microns = match (version, r[8]) {
            (5, 3) => 1,
            (5, 2) => 10,
            (5, 4..) => return Err(BAD),
            _ => 100,
        };
        Ok(Self {
            version,
            at: r[2],
            count: r[3],
            size,
            microns,
            slots: (version >= 4).then_some((r[6], r[7])),
            axis: version_info[4] & 1 == 1,
        })
    }
    fn identity(self) -> u16 {
        u16::from_be_bytes([self.version, self.at])
    }
    fn snapshot(self, port: &mut dyn Port, keys: usize) -> Result<Vec<Switch>, Error> {
        let width = if self.version == 5 { 7 } else { 4 };
        let length = (keys + 1) * width;
        if length > usize::from(self.size) {
            return Err(BAD);
        }
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            let n = (length - bytes.len()).min(26);
            let [lo, hi] = (bytes.len() as u16).to_le_bytes();
            let chunk = call(port, 0x12, &[self.at, lo, hi, n as u8])?;
            if chunk[2..6] != [self.at, lo, hi, n as u8] {
                return Err(BAD);
            }
            bytes.extend_from_slice(&chunk[6..6 + n]);
        }
        if Self::query(port)? != self {
            return Err(Error::ChangedMeanwhile);
        }
        Ok(bytes.chunks_exact(width).map(Switch::decode).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Switch {
    mode: u8,
    travel: [u16; 3],
    special: u8,
}

impl Switch {
    fn decode(raw: &[u8]) -> Self {
        let mut bytes = [0; 8];
        bytes[..raw.len()].copy_from_slice(raw);
        let packed = u64::from_le_bytes(bytes);
        let bits = if raw.len() == 7 { 14 } else { 6 };
        let mask = (1u64 << bits) - 1;
        let travel = std::array::from_fn(|i| ((packed >> (2 + i * bits)) & mask) as u16);
        Self {
            mode: raw[0] & 3,
            travel,
            special: ((packed >> (2 + bits * 3)) & 15) as u8,
        }
    }

    fn editable(self) -> bool {
        let [point, down, up] = self.travel;
        self.special == 0
            && matches!(self.mode, 1 | 2)
            && (2..=33).contains(&point)
            && (1..=33).contains(&down)
            && (1..=33).contains(&up)
    }

    fn current(self, settings: &Settings, key: u16) -> bool {
        let k = |field| Setting::Magnetic(key, field);
        settings.is_on(k(Magnetic::Rapid)) == Some(self.mode == 2)
            && [Magnetic::Actuation, Magnetic::Press, Magnetic::Release]
                .into_iter()
                .zip(self.travel)
                .all(|(field, n)| settings.number(k(field)) == Some(u32::from(n) * 10))
    }

    fn packet(
        self,
        bank: Bank,
        key: u16,
        col_count: u8,
        before: &Settings,
        after: &Settings,
    ) -> Result<[u8; 30], Error> {
        if bank.version > 4 || !self.editable() || !self.current(before, key) {
            return Err(Error::ChangedMeanwhile);
        }
        let k = |field| Setting::Magnetic(key, field);
        let mut data = [0; 30];
        data[0] = bank.at;
        data[1] = if after.is_on(k(Magnetic::Rapid)).ok_or(BAD)? {
            2
        } else {
            1
        };
        for (i, field) in [Magnetic::Actuation, Magnetic::Press, Magnetic::Release]
            .into_iter()
            .enumerate()
        {
            let min = if i == 0 { 20 } else { 10 };
            let value = after
                .number(k(field))
                .filter(|n| (min..=330).contains(n) && n.is_multiple_of(10))
                .ok_or(BAD)?;
            data[2 + i] = (value / 10) as u8;
        }
        let index = key.checked_sub(256).ok_or(BAD)?;
        let row = index / u16::from(col_count);
        let col = index % u16::from(col_count);
        if row >= 8 || col >= 24 {
            return Err(BAD);
        }
        data[6 + usize::from(3 * row + col / 8)] = 1 << (col % 8);
        Ok(data)
    }
}

impl Model {
    pub fn extend(self, port: &mut dyn Port, mut state: Settings) -> Result<Settings, Error> {
        // A board running ordinary QMK can still use the standard VIA controls.
        let Ok(bank) = Bank::query(port) else {
            return Ok(state);
        };
        state.details.push((
            "KC_HE".into(),
            format!("v{} · {}/{}", bank.version, bank.at + 1, bank.count),
        ));
        state.physical_profile = Some(bank.identity());
        if self.travel {
            state.profiles = Some(Profiles {
                active: bank.at + 1,
                count: bank.count,
            });
        }
        if let Some((dks, snap)) = bank.slots {
            state
                .details
                .push(("DKS · Snap Tap".into(), format!("{dks} · {snap}")));
        }
        let labels = keymap::read_layer(port, self.matrix, 0)?;
        let Ok(values) = bank.snapshot(port, labels.len()) else {
            return Ok(state);
        };
        for (index, (&code, &cell)) in labels.iter().zip(values[1..].iter()).enumerate() {
            if code == 0 {
                continue;
            }
            let id = 256 + index as u16;
            let switch = if cell.mode == 0 && cell.special == 0 {
                values[0]
            } else {
                cell
            };
            if self.travel && bank.version < 5 && switch.editable() {
                for (field, raw) in [Magnetic::Actuation, Magnetic::Press, Magnetic::Release]
                    .into_iter()
                    .zip(switch.travel)
                {
                    let min = if field == Magnetic::Actuation { 20 } else { 10 };
                    state = state.with(
                        Setting::Magnetic(id, field),
                        Input::range(u32::from(raw) * 10, min..=330, 10, Unit::Travel),
                    );
                }
                state = state.with(
                    Setting::Magnetic(id, Magnetic::Rapid),
                    Input::Toggle(switch.mode == 2),
                );
            } else if matches!(code, 4 | 7 | 22 | 26 | 44)
                && matches!(switch.mode, 1 | 2)
                && switch.special == 0
            {
                let [travel, press, release] = switch.travel.map(|n| {
                    ngine_core::i18n::decimal(f32::from(n) * f32::from(bank.microns) / 1000., 3)
                });
                state.details.push((
                    Magnetic::key(code),
                    format!("{travel} mm · RT {press}/{release} mm"),
                ));
            }
        }
        Ok(state)
    }
    pub fn apply(
        self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let bank = Bank::query(port)?;
        if !self.travel
            || bank.version == 5
            || before.physical_profile != Some(bank.identity())
            || !before.same_profile(after)
        {
            return Err(Error::ChangedMeanwhile);
        }
        let labels = keymap::read_layer(port, self.matrix, 0)?;
        let values = bank.snapshot(port, labels.len())?;
        let keys = after
            .changed_from(before)
            .into_iter()
            .filter_map(|s| match s {
                Setting::Magnetic(key, _) => Some(key),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let mut packets = Vec::new();
        for key in keys {
            let i = usize::from(key.checked_sub(256).ok_or(BAD)?);
            if labels.get(i).copied().unwrap_or_default() == 0 {
                return Err(Error::ChangedMeanwhile);
            }
            let current = values[i + 1];
            let switch = if current.mode == 0 && current.special == 0 {
                values[0]
            } else {
                current
            };
            packets.push(switch.packet(bank, key, self.matrix.1, before, after)?);
        }
        if packets.is_empty() {
            return Ok(());
        }
        for packet in packets {
            call(port, 0x14, &packet)?;
        }
        if Bank::query(port)? != bank {
            return Err(Error::ChangedMeanwhile);
        }
        call(port, 0x1f, &[bank.at])?;
        Ok(())
    }
    pub fn select(self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        let bank = Bank::query(port)?;
        if !self.travel || !(1..=bank.count).contains(&number) {
            return Err(Error::Unavailable);
        }
        if number - 1 != bank.at {
            call(port, 0x11, &[number - 1])?;
            if Bank::query(port)?.at != number - 1 {
                return Err(Error::NotConfirmed);
            }
        }
        Ok(())
    }
    pub fn preview(
        self,
        port: &mut dyn Port,
        usb: &UsbInstance,
        key: u16,
    ) -> Result<Box<dyn KeyTravel>, Error> {
        let bank = Bank::query(port)?;
        let index = key.checked_sub(256).ok_or(BAD)?;
        let cols = u16::from(self.matrix.1);
        if !self.travel
            || !bank.axis
            || bank.version > 4
            || index >= u16::from(self.matrix.0) * cols
        {
            return Err(Error::Unavailable);
        }
        let raw = call(port, 0x50, &[])?;
        let max = u16::from_le_bytes([raw[3], raw[4]]);
        if !(20..=50).contains(&max) {
            return Err(Error::Unavailable);
        }
        Ok(Box::new(Preview {
            usb: usb.clone(),
            bank,
            row: (index / cols) as u8,
            col: (index % cols) as u8,
            max,
        }))
    }
}

struct Preview {
    usb: UsbInstance,
    bank: Bank,
    row: u8,
    col: u8,
    max: u16,
}
impl KeyTravel for Preview {
    fn percent(&mut self) -> Result<Option<u8>, Error> {
        qmk::talk(self.usb.vid, self.usb.pid, &self.usb.id, |port| {
            let r = call(port, 0x30, &[self.row, self.col])?;
            let distance = if self.bank.version >= 3 {
                if r[3..5] != [self.row, self.col] {
                    return Err(BAD);
                }
                r[5]
            } else {
                r[2]
            };
            Ok(Some(
                ((u16::from(distance) * 100 / self.max).min(100)) as u8,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Origin, Storage, Value};

    struct Mock {
        active: u8,
        version: u8,
        sent: Vec<Report>,
    }

    impl Port for Mock {
        fn exchange(&mut self, mut req: Report) -> Result<Report, Error> {
            match (req[0], req[1]) {
                (1, _) => req[1..7].copy_from_slice(&[0, 12, 0x34, 0x34, 0x0b, 0x20]),
                (0x12, _) => req[4..8].copy_from_slice(&[0, 4, 0, 7]),
                (0xa9, 1) => req[2] = self.version,
                (0xa9, 0x10) => req[2..9].copy_from_slice(&[self.active, 3, 128, 0, 8, 2, 2]),
                (0xa9, 0x12) => {
                    req[6..10].copy_from_slice(&[0x41, 3, 1, 0]);
                    req[10..14].copy_from_slice(&[0x32, 0xc2, 0, 0]);
                    req[14..18].copy_from_slice(&[0x32, 0xc2, 0x30, 0]);
                }
                (0xa9, 0x14 | 0x1f) => self.sent.push(req),
                (0xa9, 0x11) => self.active = req[2],
                _ => panic!("unexpected command"),
            }
            Ok(req)
        }
    }

    #[test]
    fn magnetic_change_targets_only_the_edited_slot_and_rechecks_bank() {
        let mut bus = Mock {
            active: 2,
            version: 4,
            sent: vec![],
        };
        let board = Model {
            matrix: (1, 2),
            ..model(0x0b20).unwrap()
        };
        assert_eq!(identity(&mut bus, 0x0b10), Err(Error::OtherModel));
        assert_eq!(identity(&mut bus, 0x0b20).unwrap().via, 12);
        let old = board
            .extend(&mut bus, Settings::new(Storage::Device, Origin::Device))
            .unwrap();
        let key = Setting::Magnetic(256, Magnetic::Actuation);
        assert_eq!(old.number(key), Some(120));
        assert_eq!(
            old.number(Setting::Magnetic(257, Magnetic::Actuation)),
            None
        );
        let mut new = old.clone();
        assert!(new.set(key, Value::Number(150)));
        board.apply(&mut bus, &old, &new).unwrap();
        assert_eq!(bus.sent.len(), 2);
        assert_eq!(bus.sent[0][..9], [0xa9, 0x14, 2, 2, 15, 2, 3, 0, 1]);
        assert_eq!(bus.sent[1][..3], [0xa9, 0x1f, 2]);
        board.select(&mut bus, 1).unwrap();
        assert_eq!(
            board.apply(&mut bus, &old, &new),
            Err(Error::ChangedMeanwhile)
        );
        assert_eq!(bus.sent.len(), 2);
    }
    #[test]
    fn v5_and_dip_boards_do_not_reuse_the_v4_write_format() {
        let mut bus = Mock {
            active: 0,
            version: 5,
            sent: vec![],
        };
        let bank = Bank::query(&mut bus).unwrap();
        assert_eq!(bank.microns, 10);
        assert_eq!(
            model(0x1012).unwrap().select(&mut bus, 2),
            Err(Error::Unavailable)
        );
        assert!(model(0xd030).is_none());
        let slot = Switch::decode(&[0x22, 3, 60, 0, 25, 0, 0]);
        assert_eq!(slot.travel, [200, 60, 100]);
        assert!(bus.sent.is_empty());
    }
}
