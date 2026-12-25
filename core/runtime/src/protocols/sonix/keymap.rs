//! Działania, które można przypisać klawiszom.

use std::sync::{Arc, OnceLock};

use super::Layout;
use crate::device::{Choice, SnapPair, key_name};
use crate::t;

/// Działanie klawisza to cztery bajty. W panelu występuje jako jedna liczba.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Action([u8; 4]);

impl Action {
    pub const FACTORY: Self = Self([0; 4]);

    const fn key(code: u8) -> Self {
        Self([0x02, 0, code, 0])
    }

    const fn media(usage: u8) -> Self {
        Self([0x03, usage, 0, 0])
    }

    const fn mouse_button(button: u8) -> Self {
        Self([0x01, 1, button, 0])
    }

    /// Z dwóch wciśniętych klawiszy działa ostatni. Oba dostają ten sam wpis.
    pub fn snap_tap(pair: SnapPair) -> Self {
        const LAST_INPUT_WINS: u8 = 3;
        let [first, second] = snap_keys(pair);
        Self([0x0b, LAST_INPUT_WINS, first, second])
    }

    pub fn read(keys: &[u8], slot: usize) -> Self {
        let start = slot * 4;
        Self(keys[start..start + 4].try_into().unwrap())
    }

    pub fn write(self, keys: &mut [u8], slot: usize) {
        let start = slot * 4;
        keys[start..start + 4].copy_from_slice(&self.0);
    }

    pub fn number(self) -> u32 {
        u32::from_be_bytes(self.0)
    }

    pub fn from_number(number: u32) -> Self {
        Self(number.to_be_bytes())
    }
}

pub(super) fn snap_keys(pair: SnapPair) -> [u8; 2] {
    match pair {
        SnapPair::LeftRight => [0x04, 0x07],
        SnapPair::ForwardBack => [0x1a, 0x16],
    }
}

/// Działania do wyboru. Nazwy zależą od języka, więc lista powstaje na nowo
/// przy każdym odczycie, a klawisze klawiatury dzielą jedną kopię.
pub(super) fn actions() -> Arc<[Choice]> {
    static CODES: OnceLock<Vec<u8>> = OnceLock::new();
    let codes = CODES.get_or_init(|| {
        let layouts = [Layout::FULL, Layout::PERCENT_65_ISO];
        let mut codes: Vec<u8> = layouts
            .into_iter()
            .flat_map(|layout| layout.keys().map(|(_, code)| code))
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    });
    let special = [
        (Action::FACTORY, t!("device.key.factory")),
        (Action::media(0xe9), t!("device.key.volume_up")),
        (Action::media(0xea), t!("device.key.volume_down")),
        (Action::media(0xe2), t!("device.key.mute")),
        (Action::media(0xcd), t!("device.key.play")),
        (Action::media(0xb5), t!("device.key.next")),
        (Action::media(0xb6), t!("device.key.previous")),
        (Action::mouse_button(1), t!("device.key.left_click")),
        (Action::mouse_button(2), t!("device.key.right_click")),
        (Action::mouse_button(4), t!("device.key.middle_click")),
    ];
    let keys = codes
        .iter()
        .map(|&code| (Action::key(code), key_name(code)));
    special
        .into_iter()
        .chain(keys)
        .map(|(action, label)| Choice {
            value: action.number(),
            label,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn action_numbers_keep_all_four_bytes() {
        let mut keys = [0; 512];
        Action::snap_tap(SnapPair::ForwardBack).write(&mut keys, 34);
        assert_eq!(keys[136..140], [0x0b, 3, 0x1a, 0x16]);
        let action = Action::read(&keys, 34);
        assert_eq!(Action::from_number(action.number()), action);
        let list = actions();
        let values: HashSet<_> = list.iter().map(|choice| choice.value).collect();
        assert_eq!(values.len(), list.len());
    }
}
