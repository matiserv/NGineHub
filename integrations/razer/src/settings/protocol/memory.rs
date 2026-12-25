//! Pamięć Basilisk V3 Pro. Zapis dotyczy jednej opcji aktywnego profilu.
//! Numer 0 jest widokiem bieżących ustawień i nigdy nie jest celem zapisu.

use super::{Error, Session, Transport};

const SIDE_BUTTONS: [u8; 2] = [0x04, 0x05];
pub const MAX_DPI: u16 = 30_000;

/// Klawisz z USB HID Keyboard/Keypad (strona 07) i maska LCtrl…RWin.
/// Sam modyfikator, błędy rollover i klawisze producenta są poza edytorem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    hid: u8,
    modifiers: u8,
}

impl Shortcut {
    pub fn new(hid: u8, modifiers: u8) -> Option<Self> {
        matches!(hid, 0x04..=0x31 | 0x33..=0x45 | 0x49..=0x63 | 0x68..=0x73)
            .then_some(Self { hid, modifiers })
    }

    pub fn hid(self) -> u8 {
        self.hid
    }

    pub fn modifiers(self) -> u8 {
        self.modifiers
    }

    pub fn toggle(self, mask: u8) -> Self {
        Self {
            modifiers: self.modifiers ^ mask,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    Middle,
    Back,
    Forward,
    ScrollUp,
    ScrollDown,
    CycleDpi,
    CycleProfile,
    Keyboard(Shortcut),
}

impl Binding {
    pub const COPY: Self = Self::Keyboard(Shortcut {
        hid: 0x06,
        modifiers: 1,
    });
    pub const PASTE: Self = Self::Keyboard(Shortcut {
        hid: 0x19,
        modifiers: 1,
    });

    pub(super) fn bytes(self) -> [u8; 7] {
        match self {
            Self::Middle => [1, 1, 3, 0, 0, 0, 0],
            Self::Back => [1, 1, 4, 0, 0, 0, 0],
            Self::Forward => [1, 1, 5, 0, 0, 0, 0],
            Self::ScrollUp => [1, 1, 9, 0, 0, 0, 0],
            Self::ScrollDown => [1, 1, 10, 0, 0, 0, 0],
            Self::CycleDpi => [6, 1, 6, 0, 0, 0, 0],
            Self::CycleProfile => [7, 1, 4, 0, 0, 0, 0],
            Self::Keyboard(key) => [2, 2, key.modifiers, key.hid, 0, 0, 0],
        }
    }

    pub(super) fn decode(bytes: [u8; 7]) -> Option<Self> {
        // Nietypowa długość albo dodatkowe dane mogą oznaczać inną funkcję.
        if let [2, 2, modifiers, hid, 0, 0, 0] = bytes {
            return Shortcut::new(hid, modifiers).map(Self::Keyboard);
        }
        [
            Self::Middle,
            Self::Back,
            Self::Forward,
            Self::ScrollUp,
            Self::ScrollDown,
            Self::CycleDpi,
            Self::CycleProfile,
        ]
        .into_iter()
        .find(|binding| binding.bytes() == bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    token: u8,
    pub dpi: [u16; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stages {
    active: u8,
    count: u8,
    pub rows: [Stage; 5],
}

impl Stages {
    fn decode(data: &[u8], max_dpi: u16) -> Option<Self> {
        // Modyfikujemy wyłącznie kompletne tabele. Nie uzupełniamy brakujących
        // poziomów ani nie nadpisujemy bajtów o nieznanym znaczeniu.
        if !(1..=5).contains(&data[2]) || data[3..].chunks_exact(7).any(|row| row[5..] != [0, 0]) {
            return None;
        }
        let stages = Self {
            active: data[1],
            count: data[2],
            rows: std::array::from_fn(|i| {
                let row = &data[3 + i * 7..];
                Stage {
                    token: row[0],
                    dpi: [
                        u16::from_be_bytes([row[1], row[2]]),
                        u16::from_be_bytes([row[3], row[4]]),
                    ],
                }
            }),
        };
        stages.valid(max_dpi).then_some(stages)
    }

    pub fn visible(&self) -> &[Stage] {
        &self.rows[..usize::from(self.count)]
    }

    pub(super) fn valid(self, max_dpi: u16) -> bool {
        (1..=5).contains(&self.count)
            && self.visible().iter().any(|row| row.token == self.active)
            && self.rows[usize::from(self.count)..]
                .iter()
                .all(|row| row.token == 0 && row.dpi == [0, 0])
            && self.visible().iter().enumerate().all(|(i, row)| {
                row.dpi.into_iter().all(|v| (100..=max_dpi).contains(&v))
                    && self.rows[..i].iter().all(|prev| prev.token != row.token)
            })
    }

    pub fn same_layout(self, other: Self) -> bool {
        self.active == other.active
            && self.count == other.count
            && self.rows.map(|s| s.token) == other.rows.map(|s| s.token)
    }

    pub fn is_active(self, index: usize) -> bool {
        self.rows[index].token == self.active
    }

    pub(super) fn bytes(self, profile: u8) -> [u8; 38] {
        let mut data = [0; 38];
        data[..3].copy_from_slice(&[profile, self.active, self.count]);
        for (row, stage) in data[3..].chunks_exact_mut(7).zip(self.rows) {
            row[0] = stage.token;
            row[1..3].copy_from_slice(&stage.dpi[0].to_be_bytes());
            row[3..5].copy_from_slice(&stage.dpi[1].to_be_bytes());
        }
        data
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub active: u8,
    pub assigned: [bool; 5],
    bindings: [[u8; 7]; 2],
    pub stages: Option<Stages>,
}

impl Snapshot {
    pub fn binding(&self, index: usize) -> Option<Binding> {
        Binding::decode(self.bindings[index])
    }

    pub fn bind(&mut self, index: usize, binding: Binding) {
        self.bindings[index] = binding.bytes();
    }

    pub(super) fn valid(self) -> bool {
        (1..=5).contains(&self.active)
            && self.assigned[usize::from(self.active - 1)]
            && self.stages.is_none_or(|s| s.count == 5 && s.valid(MAX_DPI))
    }

    pub(super) fn check_edit(self, new: Self) -> Result<(), Error> {
        let changed = usize::from(self.active != new.active)
            + usize::from(self.stages != new.stages)
            + self
                .bindings
                .iter()
                .zip(new.bindings)
                .filter(|(a, b)| **a != *b)
                .count();
        if changed != 1 || self.assigned != new.assigned {
            return Err(Error::Invalid);
        }
        for i in 0..2 {
            if self.bindings[i] != new.bindings[i]
                && (self.binding(i).is_none() || new.binding(i).is_none())
            {
                return Err(Error::Invalid);
            }
        }
        if self.stages != new.stages {
            let (Some(old), Some(new)) = (self.stages, new.stages) else {
                return Err(Error::Invalid);
            };
            if !old.same_layout(new) {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }
}

impl<T: Transport> Session<'_, T> {
    pub(super) fn read_stages(&mut self, bank: u8, max_dpi: u16) -> Result<Option<Stages>, Error> {
        let mut query = [0; 38];
        query[0] = bank;
        let table = self.command(4, 0x86, &query)?;
        if table[8] != bank {
            return Err(Error::Invalid);
        }
        Ok(Stages::decode(&table[8..46], max_dpi))
    }

    pub(super) fn active_profile(&mut self) -> Result<u8, Error> {
        // Nawet przy data_size = 0 mysz zwraca numer w pierwszym argumencie.
        let id = self.command_with_size(5, 0x84, &[], 1)?[8];
        (1..=5).contains(&id).then_some(id).ok_or(Error::Invalid)
    }

    pub(super) fn inventory(&mut self) -> Result<[bool; 5], Error> {
        let count = usize::from(self.command_with_size(5, 0x80, &[], 1)?[8]);
        if !(1..=5).contains(&count) {
            return Err(Error::Invalid);
        }
        let reply = self.command_with_size(5, 0x81, &[], 1 + count)?;
        // Pierwszy argument to pojemność. Zajęte mogą być np. tylko 1 i 3.
        if reply[8] != 5 {
            return Err(Error::Invalid);
        }
        let mut assigned = [false; 5];
        for &id in &reply[9..9 + count] {
            if !(1..=5).contains(&id) || assigned[usize::from(id - 1)] {
                return Err(Error::Invalid);
            }
            assigned[usize::from(id - 1)] = true;
        }
        Ok(assigned)
    }

    pub(super) fn read_memory(&mut self) -> Result<Snapshot, Error> {
        let assigned = self.inventory()?;
        let active = self.active_profile()?;
        if !assigned[usize::from(active - 1)] {
            return Err(Error::Changed);
        }
        let mut bindings = [[0; 7]; 2];
        for (binding, slot) in bindings.iter_mut().zip(SIDE_BUTTONS) {
            let mut query = [0; 10];
            query[..2].copy_from_slice(&[active, slot]);
            let reply = self.command(2, 0x8c, &query)?;
            if reply[8..11] != query[..3] || reply[12] > 5 {
                return Err(Error::Invalid);
            }
            binding.copy_from_slice(&reply[11..18]);
        }
        let stages = self.read_stages(active, MAX_DPI)?.filter(|s| s.count == 5);
        if self.active_profile()? != active {
            return Err(Error::Changed);
        }
        Ok(Snapshot {
            active,
            assigned,
            bindings,
            stages,
        })
    }

    pub(super) fn write_memory(&mut self, old: Snapshot, new: Snapshot) -> Result<Snapshot, Error> {
        // run() sprawdził przed chwilą cały stan łącznie z aktywnym profilem.
        if old.active != new.active {
            if self.command(5, 4, &[new.active])?[8] != new.active {
                return Err(Error::Unconfirmed);
            }
        } else if old.stages != new.stages {
            let data = new.stages.ok_or(Error::Invalid)?.bytes(old.active);
            if self.command(4, 6, &data)?[8] != old.active {
                return Err(Error::Unconfirmed);
            }
        } else {
            let i = (0..2)
                .find(|&i| old.bindings[i] != new.bindings[i])
                .ok_or(Error::Invalid)?;
            let mut data = [0; 10];
            data[..2].copy_from_slice(&[old.active, SIDE_BUTTONS[i]]);
            data[3..].copy_from_slice(&new.bindings[i]);
            if self.command(2, 0x0c, &data)?[8..18] != data {
                return Err(Error::Unconfirmed);
            }
        }
        let actual = self.read_memory()?;
        if actual.assigned != new.assigned
            || actual.active != new.active
            || (old.active == new.active && actual != new)
        {
            return Err(Error::Unconfirmed);
        }
        Ok(actual)
    }
}

#[cfg(test)]
mod tests;
