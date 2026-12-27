//! Przypisania przycisków w pamięci myszy. Zapis dotyczy zwykłej warstwy,
//! a warstwa Hypershift pozostaje bez zmian.

use ngine_core::device::{Error, MouseButton};

use super::{Fault, Opcode, Reply, Session, confirm};

const TRANSACTION: u8 = 0x1f;
const READ: Opcode = (2, 0x8c);
const WRITE: Opcode = (2, 0x0c);

/// Siedem bajtów opisujących działanie przycisku.
type Block = [u8; 7];

const MIDDLE: Block = [1, 1, 3, 0, 0, 0, 0];
const BACK: Block = [1, 1, 4, 0, 0, 0, 0];
const FORWARD: Block = [1, 1, 5, 0, 0, 0, 0];
const WHEEL_UP: Block = [1, 1, 9, 0, 0, 0, 0];
const WHEEL_DOWN: Block = [1, 1, 10, 0, 0, 0, 0];
const NEXT_DPI: Block = [6, 1, 6, 0, 0, 0, 0];
const NEXT_PROFILE: Block = [7, 1, 4, 0, 0, 0, 0];

/// Klawisz z USB HID Keyboard/Keypad (strona 07) i maska LCtrl…RWin.
/// Sam modyfikator, błędy rollover i klawisze producenta są poza edytorem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: u8,
    pub modifiers: u8,
}

impl Shortcut {
    /// Zaczynamy od F13–F24, żeby łatwo było przypisać panel boczny.
    pub fn keys() -> impl Iterator<Item = u8> {
        (0x68..=0x73)
            .chain(0x3a..=0x45)
            .chain(0x04..=0x31)
            .chain(0x33..=0x39)
            .chain(0x49..=0x63)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Middle,
    Back,
    Forward,
    WheelUp,
    WheelDown,
    NextDpi,
    NextProfile,
    Shortcut(Shortcut),
    /// Fabryczna funkcja, której nie ma na tej liście.
    Factory,
}

const SIMPLE_ACTIONS: [(Action, Block); 7] = [
    (Action::Middle, MIDDLE),
    (Action::Back, BACK),
    (Action::Forward, FORWARD),
    (Action::WheelUp, WHEEL_UP),
    (Action::WheelDown, WHEEL_DOWN),
    (Action::NextDpi, NEXT_DPI),
    (Action::NextProfile, NEXT_PROFILE),
];

/// Myszy z przyciskami sprawdzonymi pod kątem zapisu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    BasiliskPro,
    BasiliskX,
    Basilisk35K,
    NagaV2,
    NagaHyperSpeed,
    ViperHyperSpeed,
    NagaV3,
}

impl Layout {
    pub fn for_pid(pid: u16) -> Option<Self> {
        Some(match pid {
            0x00aa | 0x00ab => Self::BasiliskPro,
            0x00b9 => Self::BasiliskX,
            0x00cb => Self::Basilisk35K,
            0x00a7 | 0x00a8 => Self::NagaV2,
            0x00b4 => Self::NagaHyperSpeed,
            0x00b8 => Self::ViperHyperSpeed,
            0x00e8 => Self::NagaV3,
            _ => return None,
        })
    }

    /// Każda lista jest zamknięta. Nigdy nie występują tu główne
    /// przyciski, przełączniki profilu ani niepewny górny przycisk 6A.
    fn slots(self) -> &'static [u8] {
        match self {
            Self::BasiliskPro => &[0x03, 0x04, 0x05, 0x0f, 0x34, 0x35, 0x60],
            Self::BasiliskX => &[0x03, 0x04, 0x05, 0x39, 0x60],
            Self::Basilisk35K => &[0x0f],
            Self::ViperHyperSpeed => &[4, 5, 0x60],
            Self::NagaHyperSpeed => &[
                3, 0x34, 0x35, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a,
                0x4b,
            ],
            Self::NagaV2 => &[0x04, 0x34, 0x40, 0x53, 0x55],
            Self::NagaV3 => &[
                0x03, 0x04, 0x05, 0x34, 0x35, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
                0x49, 0x4a, 0x4b, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55,
            ],
        }
    }

    /// Na tych myszach zmiana przycisku jest sprawdzona tylko w profilu 1.
    pub fn needs_first_profile(self) -> bool {
        matches!(self, Self::NagaV2 | Self::NagaV3)
    }

    pub fn can_switch_profile(self) -> bool {
        self == Self::BasiliskPro
    }

    /// Fabryczne bloki, które wolno zapisać z powrotem.
    fn factory_block(self, slot: u8) -> Option<Block> {
        Some(match (self, slot) {
            (Self::NagaHyperSpeed, 0x34 | 0x35) => [14, 1, slot + 0x34, 0, 20, 0, 0],
            (Self::NagaHyperSpeed, 0x40..=0x4b) => {
                let key = if slot <= 0x49 {
                    0x1e + slot - 0x40
                } else {
                    0x2d + slot - 0x4a
                };
                [2, 1, 0, key, 0, 0, 0]
            }
            (Self::BasiliskPro, 0x0f) => [6, 5, 5, 1, 0x90, 1, 0x90],
            (Self::Basilisk35K, 0x0f) => [6, 1, 5, 1, 0x90, 1, 0x90],
            (Self::BasiliskPro, 0x34) => [14, 3, 0x68, 0, 20, 0, 0],
            (Self::BasiliskPro, 0x35) => [14, 3, 0x69, 0, 20, 0, 0],
            (Self::BasiliskX, 0x39) => [12, 1, 0x39, 0, 0, 0, 0],
            (Self::NagaV2, 0x34) => [14, 1, 0x68, 0, 20, 0, 0],
            (Self::NagaV2, 0x40) => [2, 1, 0, 0x1e, 0, 0, 0],
            (Self::NagaV2, 0x53) => [2, 1, 0, 0x21, 0, 0, 0],
            (Self::NagaV2, 0x55) => [2, 1, 0, 0x23, 0, 0, 0],
            _ => return None,
        })
    }

    /// Fabryczną funkcję mysz może podać także w nieco innym zapisie.
    fn is_factory(self, slot: u8, block: Block) -> bool {
        let is_side_panel = matches!(slot, 0x40..=0x4b | 0x50..=0x55);
        match (self, slot, block) {
            (Self::BasiliskPro, 0x0f, [6, 1, 5, 1, 0x90, 1, 0x90])
            | (Self::NagaV2, 0x34, [14, 3, 0x68, 0, 20, 0, 0]) => true,
            // Cyfry i znaki „-” oraz „=” w skróconym zapisie.
            (Self::NagaV2 | Self::NagaV3, _, [2, 1, 0, key, 0, 0, 0]) if is_side_panel => {
                matches!(key, 0x1e..=0x27 | 0x2d | 0x2e)
            }
            _ => self.factory_block(slot) == Some(block),
        }
    }
}

fn button(slot: u8) -> MouseButton {
    match slot {
        0x03 => MouseButton::Middle,
        0x04 => MouseButton::Back,
        0x05 => MouseButton::Forward,
        0x34 => MouseButton::TiltLeft,
        0x35 => MouseButton::TiltRight,
        0x60 => MouseButton::Dpi,
        0x40..=0x4b => MouseButton::Side {
            panel: 12,
            number: slot - 0x40 + 1,
        },
        0x50..=0x55 => MouseButton::Side {
            panel: 6,
            number: slot - 0x50 + 1,
        },
        // 0F na modelach V3 i 39 na V3 X to ten sam przycisk pod kciukiem.
        _ => MouseButton::Sniper,
    }
}

/// Przypisanie jednego przycisku. Zachowuje oryginalne bajty z myszy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assignment {
    layout: Layout,
    slot: u8,
    block: Block,
}

impl Assignment {
    pub fn read_all(layout: Layout, bank: u8, session: &mut Session) -> Result<Vec<Self>, Error> {
        let mut assignments = Vec::new();
        for slot in layout.slots() {
            let assignment = Self::read(layout, *slot, bank, session);
            assignments.extend(super::optional(assignment)?);
        }
        Ok(assignments)
    }

    fn read(layout: Layout, slot: u8, bank: u8, session: &mut Session) -> Reply<Self> {
        let mut query = [0; 10];
        query[..2].copy_from_slice(&[bank, slot]);
        // Basilisk V3 X potrafi pominąć numer warstwy i odesłać 9 bajtów.
        let short = layout == Layout::BasiliskX;
        let expected = if short { 9 } else { 10 };
        let (size, reply) = session.get_sized(TRANSACTION, READ, &query, expected)?;
        if reply[..2] != query[..2] {
            return Err(Fault::Broken(Error::UnexpectedReply));
        }
        let start = match (size, reply[2]) {
            (9, _) => 2,
            (_, 0) => 3,
            // This model reports the factory record with flag 1. User changes
            // always address the normal layer and are read back with flag 0.
            (10, 1) if layout == Layout::ViperHyperSpeed => 3,
            _ => return Err(Fault::Refused),
        };
        let block: Block = reply[start..start + 7].try_into().unwrap();
        if block[1] > 5 {
            return Err(Fault::Refused);
        }
        Ok(Self {
            layout,
            slot,
            block,
        })
    }

    pub fn write(&self, bank: u8, session: &mut Session) -> Reply<()> {
        let mut command = [0; 10];
        command[..2].copy_from_slice(&[bank, self.slot]);
        command[3..].copy_from_slice(&self.block);
        session.set(TRANSACTION, WRITE, &command)?;
        confirm(self, || Self::read(self.layout, self.slot, bank, session))
    }

    pub fn button(&self) -> MouseButton {
        button(self.slot)
    }

    /// `None` oznacza makro albo nieznaną funkcję, której nie wolno nadpisać.
    pub fn action(&self) -> Option<Action> {
        if self.layout.is_factory(self.slot, self.block) {
            return Some(Action::Factory);
        }
        if let [2, 2, modifiers, key, 0, 0, 0] = self.block {
            let known = Shortcut::keys().any(|other| other == key);
            return known.then_some(Action::Shortcut(Shortcut { key, modifiers }));
        }
        let (action, _) = SIMPLE_ACTIONS
            .into_iter()
            .find(|(_, block)| *block == self.block)?;
        let allowed = action != Action::NextProfile || self.layout.can_switch_profile();
        allowed.then_some(action)
    }

    pub fn has_factory_action(&self) -> bool {
        self.action() == Some(Action::Factory) || self.layout.factory_block(self.slot).is_some()
    }

    pub fn assign(&mut self, action: Action) {
        let block = match action {
            Action::Factory => self.layout.factory_block(self.slot),
            Action::Shortcut(Shortcut { key, modifiers }) => Some([2, 2, modifiers, key, 0, 0, 0]),
            _ => SIMPLE_ACTIONS
                .into_iter()
                .find(|(other, _)| *other == action)
                .map(|(_, block)| block),
        };
        if let Some(block) = block {
            self.block = block;
        }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }
}
