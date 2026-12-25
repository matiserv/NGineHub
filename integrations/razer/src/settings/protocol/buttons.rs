//! Pojedyncze przypisanie poza pełnym edytorem profilu.
//! Numer na bocznym panelu Naga jest niezależny od numeru jego gniazda w HID.

use super::{
    Error, Session, Transport,
    memory::{Binding, Shortcut},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    BasiliskPro,
    BasiliskX,
    Basilisk35K,
    NagaV2,
    NagaV3,
}

impl Layout {
    /// Każda lista jest zamknięta. Nigdy nie występują tu główne
    /// przyciski, przełączniki profilu ani niepewny górny przycisk 6A.
    pub fn slots(self) -> &'static [u8] {
        match self {
            Self::BasiliskPro => &[0x03, 0x0f, 0x34, 0x35, 0x60],
            Self::BasiliskX => &[0x03, 0x04, 0x05, 0x39, 0x60],
            Self::Basilisk35K => &[0x0f],
            Self::NagaV2 => &[0x04, 0x34, 0x40, 0x53, 0x55],
            Self::NagaV3 => &[
                0x03, 0x04, 0x05, 0x34, 0x35, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
                0x49, 0x4a, 0x4b, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55,
            ],
        }
    }

    fn native(self, slot: u8, data: [u8; 7]) -> bool {
        use Layout::*;
        match (self, slot, data) {
            (BasiliskPro, 0x0f, [6, 1 | 5, 5, 1, 0x90, 1, 0x90])
            | (Basilisk35K, 0x0f, [6, 1, 5, 1, 0x90, 1, 0x90])
            | (BasiliskPro, 0x34, [14, 3, 0x68, 0, 20, 0, 0])
            | (BasiliskPro, 0x35, [14, 3, 0x69, 0, 20, 0, 0])
            | (BasiliskX, 0x39, [12, 1, 0x39, 0, 0, 0, 0])
            | (NagaV2, 0x34, [14, 1 | 3, 0x68, 0, 20, 0, 0]) => true,
            (NagaV2 | NagaV3, 0x40..=0x4b | 0x50..=0x55, [2, 1, 0, key, 0, 0, 0]) => {
                matches!(key, 0x1e..=0x27 | 0x2d | 0x2e)
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Assignment {
    pub bank: u8,
    slot: u8,
    block: [u8; 7],
}

impl Assignment {
    pub fn binding(self) -> Option<Binding> {
        Binding::decode(self.block)
    }

    /// Natywne cyfry Naga mają długość 1 mimo klawisza na pozycji 3.
    /// Pokazujemy je jak zwykły klawisz, zachowując oryginalne siedem bajtów.
    pub fn display_binding(self, layout: Layout) -> Option<Binding> {
        if let [2, 1, 0, key, 0, 0, 0] = self.block
            && layout.native(self.slot, self.block)
        {
            return Shortcut::new(key, 0).map(Binding::Keyboard);
        }
        self.binding()
    }

    pub fn remap(self, layout: Layout, binding: Binding) -> Self {
        if self.display_binding(layout) == Some(binding) {
            return self;
        }
        Self {
            block: binding.bytes(),
            ..self
        }
    }

    pub fn editable(self, layout: Layout) -> bool {
        match self.binding() {
            Some(Binding::CycleProfile) => layout == Layout::BasiliskPro,
            Some(_) => true,
            None => layout.native(self.slot, self.block),
        }
    }

    pub fn compatible(self, other: Self) -> bool {
        self.bank == other.bank && self.slot == other.slot
    }

    pub(super) fn valid(self, layout: Layout, slot: u8) -> bool {
        layout.slots().contains(&slot)
            && slot == self.slot
            && (1..=5).contains(&self.bank)
            && (layout == Layout::BasiliskPro || self.bank == 1)
    }
}

impl<T: Transport> Session<'_, T> {
    fn button_bank(&mut self, layout: Layout) -> Result<u8, Error> {
        match layout {
            Layout::BasiliskPro => self.active_profile(),
            Layout::NagaV2 | Layout::NagaV3 => {
                if self.active_profile()? != 1 {
                    return Err(Error::FirstProfile);
                }
                Ok(1)
            }
            // W tych modelach zapis opisanego przypisania dotyczy pamięci 01.
            Layout::BasiliskX | Layout::Basilisk35K => Ok(1),
        }
    }

    pub(super) fn read_button(&mut self, layout: Layout, slot: u8) -> Result<Assignment, Error> {
        if !layout.slots().contains(&slot) {
            return Err(Error::Invalid);
        }
        let bank = self.button_bank(layout)?;
        if matches!(
            layout,
            Layout::NagaV2 | Layout::NagaV3 | Layout::BasiliskPro
        ) && !self.inventory()?[usize::from(bank - 1)]
        {
            return Err(Error::Changed);
        }
        let mut query = [0; 10];
        query[..2].copy_from_slice(&[bank, slot]);
        let size = if layout == Layout::BasiliskX { 9 } else { 10 };
        let reply = self.command_with_size(2, 0x8c, &query, size)?;
        if reply[8..10] != query[..2] {
            return Err(Error::Invalid);
        }
        let start = match reply[5] {
            9 if layout == Layout::BasiliskX => 10,
            10 if reply[10] == 0 => 11,
            _ => return Err(Error::Invalid),
        };
        let mut block = [0; 7];
        block.copy_from_slice(&reply[start..start + 7]);
        if block[1] > 5 {
            return Err(Error::Invalid);
        }
        if self.button_bank(layout)? != bank {
            return Err(Error::Changed);
        }
        Ok(Assignment { bank, slot, block })
    }

    pub(super) fn write_button(&mut self, button: Assignment) -> Result<(), Error> {
        let mut data = [0; 10];
        data[..2].copy_from_slice(&[button.bank, button.slot]);
        data[3..].copy_from_slice(&button.block);
        if self.command(2, 0x0c, &data)?[8..18] != data {
            return Err(Error::Unconfirmed);
        }
        Ok(())
    }
}
