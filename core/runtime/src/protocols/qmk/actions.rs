//! Działania, które można przypisać klawiszowi. Bootloader, restart i kasowanie
//! ustawień też mają swoje kody, ale nigdy nie trafiają na listę.

use std::sync::Arc;

use crate::{
    device::{Choice, key_name},
    keys::KEYS,
    t,
};

/// Klawisze, które ma `device::key_name`, a nie ma ich wspólny rysunek.
pub const UNDRAWN: [u8; 18] = [
    0x32, 0x46, 0x47, 0x48, 0x64, 0x65, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71,
    0x72, 0x73,
];

/// QMK zmienił numery części kodów. Vial mówi o tym wersją protokołu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Codes {
    is_new: bool,
}

/// Tyle warstw poza pierwszą mieści lista.
const LISTED_LAYERS: u8 = 3;

impl Codes {
    pub fn new(vial_protocol: u32) -> Self {
        Self {
            is_new: vial_protocol >= 6,
        }
    }

    /// Sam VIA podaje własną wersję protokołu.
    pub fn from_via(version: u16) -> Self {
        Self {
            is_new: version >= 11,
        }
    }

    /// Klawisz włącza warstwę na czas trzymania.
    fn hold(self, layer: u8) -> u16 {
        let base = if self.is_new { 0x5220 } else { 0x5100 };
        base + u16::from(layer)
    }

    fn toggle(self, layer: u8) -> u16 {
        let base = if self.is_new { 0x5260 } else { 0x5300 };
        base + u16::from(layer)
    }

    /// Lewy, prawy i środkowy.
    fn mouse(self) -> [u16; 3] {
        let first = if self.is_new { 0xd1 } else { 0xf4 };
        [first, first + 1, first + 2]
    }

    /// Warstwa, do której prowadzi ten kod.
    pub fn target(self, code: u16) -> Option<u8> {
        // Sam przełącznik, raz albo na stałe, i przełącznik po dotknięciu.
        let switches: &[u16] = match self.is_new {
            true => &[0x5200, 0x5220, 0x5260, 0x5280, 0x52c0],
            false => &[0x5100, 0x5300, 0x5400, 0x5800],
        };
        const LAYERS: u16 = 32;
        if (0x4000..0x5000).contains(&code) {
            // Dotknięcie daje klawisz, a trzymanie warstwę.
            return Some((code >> 8) as u8 & 0x0f);
        }
        let base = switches
            .iter()
            .find(|base| (**base..**base + LAYERS).contains(&code))?;
        Some((code - base) as u8)
    }

    /// Nazwy zależą od języka, więc lista powstaje przy każdym odczycie,
    /// a klawisze dzielą jedną kopię.
    pub fn choices(self, layers: u8) -> Arc<[Choice]> {
        let [left, right, middle] = self.mouse();
        let special = [
            (0x00, t!("device.key.disabled")),
            (0x01, t!("via.key.transparent")),
            (0xa9, t!("device.key.volume_up")),
            (0xaa, t!("device.key.volume_down")),
            (0xa8, t!("device.key.mute")),
            (0xae, t!("device.key.play")),
            (0xab, t!("device.key.next")),
            (0xac, t!("device.key.previous")),
            (left, t!("device.key.left_click")),
            (right, t!("device.key.right_click")),
            (middle, t!("device.key.middle_click")),
        ];
        let hold = [
            t!("via.key.hold_1"),
            t!("via.key.hold_2"),
            t!("via.key.hold_3"),
        ];
        let toggle = [
            t!("via.key.toggle_1"),
            t!("via.key.toggle_2"),
            t!("via.key.toggle_3"),
        ];
        let layers = (1..layers.min(LISTED_LAYERS + 1)).flat_map(|layer| {
            let label = usize::from(layer - 1);
            [
                (self.hold(layer), hold[label]),
                (self.toggle(layer), toggle[label]),
            ]
        });
        let drawn = KEYS.iter().map(|key| key.hid).filter(|code| *code != 240);
        let keys = drawn
            .chain(UNDRAWN)
            .map(|code| (code.into(), key_name(code)));
        special
            .into_iter()
            .chain(layers)
            .chain(keys)
            .map(|(code, label)| Choice {
                value: u16::into(code),
                label,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_offered_code_is_unique_named_and_harmless() {
        for protocol in [5, 6] {
            let list = Codes::new(protocol).choices(4);
            let codes: HashSet<_> = list.iter().map(|choice| choice.value).collect();
            assert_eq!(codes.len(), list.len());
            assert!(list.iter().all(|choice| choice.label != "?"));
            // Zakresy z bootloaderem i kasowaniem w obu numeracjach.
            assert!(codes.iter().all(|code| *code < 0x5c00));
        }
    }

    #[test]
    fn layers_that_do_not_exist_are_not_offered() {
        let has = |layers, code: u32| {
            let list = Codes::new(6).choices(layers);
            list.iter().any(|choice| choice.value == code)
        };
        assert!(!has(1, 0x5221));
        assert!(has(2, 0x5221) && !has(2, 0x5222));
        assert!(has(16, 0x5223) && !has(16, 0x5224));
    }

    #[test]
    fn the_target_layer_depends_on_the_protocol_version() {
        let (old, new) = (Codes::new(5), Codes::new(6));
        assert_eq!((old.target(0x5102), new.target(0x5222)), (Some(2), Some(2)));
        assert_eq!((old.target(0x4329), new.target(0x4329)), (Some(3), Some(3)));
        assert_eq!((old.target(0x04), new.target(0x7c00)), (None, None));
        assert_eq!(new.target(0x52c1), Some(1));
    }
}
