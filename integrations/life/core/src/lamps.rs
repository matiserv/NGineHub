//! Pojedyncze światła klawiatur: nasze numery i numery w obu wersjach HID++.

use crate::keys::KEYS;

/// Zwykły klawisz ma numer z HID. Reszta zaczyna się od kolejnych setek
/// szesnastkowych.
pub type Lamp = u16;

const G_KEYS: Lamp = 0x100;
const LOGO: Lamp = 0x200;
const MEDIA: Lamp = 0x300;
const SIGNS: Lamp = 0x400;

/// Lampa, której nie umiemy nazwać. Świeci jak znaczki.
pub const UNKNOWN: Lamp = SIGNS;

/// Lampy spoza zwykłych klawiszy: klawisze G, loga, multimedia i znaczki.
const EXTRA: [Lamp; 21] = [
    G_KEYS + 1,
    G_KEYS + 2,
    G_KEYS + 3,
    G_KEYS + 4,
    G_KEYS + 5,
    G_KEYS + 6,
    G_KEYS + 7,
    G_KEYS + 8,
    G_KEYS + 9,
    LOGO + 1,
    LOGO + 2,
    MEDIA + 0xb6,
    MEDIA + 0xcd,
    MEDIA + 0xb5,
    MEDIA + 0xb7,
    MEDIA + 0xe2,
    SIGNS + 1,
    SIGNS + 2,
    SIGNS + 3,
    SIGNS + 4,
    SIGNS + 5,
];

/// Wszystkie lampy, jakie znamy.
pub fn all() -> impl Iterator<Item = Lamp> {
    (0x04..=0x65).chain(0xe0..=0xe7).chain(EXTRA)
}

/// Klawisz ze wspólnej klawiatury, z którego lampa bierze kolor. Poza nim
/// samym to klawisz leżący najbliżej, żeby efekt nie miał ciemnych dziur.
pub fn source(lamp: Lamp) -> u8 {
    const LEFT_EDGE: [u8; 5] = [53, 43, 57, 225, 224];
    const ENTER: u8 = 40;
    const ESCAPE: u8 = 41;
    const F1: u8 = 58;
    const F12: u8 = 69;
    match lamp {
        0x101..=0x105 => LEFT_EDGE[usize::from(lamp - G_KEYS - 1)],
        0x106..=0x109 => F1 + (lamp - G_KEYS - 6) as u8,
        // W układzie europejskim leży obok Enter.
        0x32 => ENTER,
        _ if lamp & 0xff00 == LOGO => ESCAPE,
        _ if lamp > 0xff => F12,
        _ => nearest(lamp as u8).unwrap_or(ESCAPE),
    }
}

fn nearest(hid: u8) -> Option<u8> {
    let shared = &ngine_core::keys::KEYS;
    if shared.iter().any(|key| key.hid == hid) {
        return Some(hid);
    }
    let from = KEYS.iter().find(|key| key.hid == hid)?;
    let distance =
        |key: &ngine_core::keys::Key| (key.x - from.x).hypot(f32::from(key.row.abs_diff(from.row)));
    let closest = shared
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)));
    closest.map(|key| key.hid)
}

/// Numer strefy w funkcji `0x8081`.
pub fn zone(lamp: Lamp) -> Option<u8> {
    let zone = match lamp {
        0x04..=0x65 => lamp - 3,
        0xe0..=0xe7 => lamp - 0x78,
        0x101..=0x109 => lamp - G_KEYS + 179,
        0x201 => 210,
        0x3cd => 155,
        0x3e2 => 156,
        0x3b5 => 157,
        0x3b6 => 158,
        0x401 => 153,
        _ => return None,
    };
    Some(zone as u8)
}

/// Rodzaje lamp w funkcji `0x8080`.
pub const GROUPS: [u16; 5] = [1, 2, 4, 0x10, 0x40];

/// Rodzaj i numer lampy w funkcji `0x8080`.
pub fn group(lamp: Lamp) -> (u16, u8) {
    let kind = match lamp & 0xff00 {
        G_KEYS => 4,
        LOGO => 0x10,
        MEDIA => 2,
        SIGNS => 0x40,
        _ => 1,
    };
    (kind, lamp as u8)
}

/// Czy klawisz należy do bloku cyfr po prawej.
pub fn is_keypad(lamp: Lamp) -> bool {
    (0x53..=0x63).contains(&lamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn zones_match_the_known_table() {
        let at = |lamp| zone(lamp).unwrap();
        // A, 1, Enter, F1, strzałka w górę, lewy Ctrl, prawy Win, G1, G9, logo.
        let known = [4, 0x1e, 0x28, 0x3a, 0x52, 0xe0, 0xe7, 0x101, 0x109, 0x201].map(at);
        assert_eq!(known, [1, 27, 37, 55, 79, 104, 111, 180, 188, 210]);
        assert_eq!(zone(0x202), None);
        let zones: Vec<u8> = all().filter_map(zone).collect();
        assert_eq!(zones.iter().collect::<HashSet<_>>().len(), zones.len());
        assert!(!zones.contains(&0) && !zones.contains(&255));
    }

    #[test]
    fn groups_use_plain_key_numbers() {
        assert_eq!(
            [4, 0x109, 0x201, 0x3cd, 0x403].map(group),
            [(1, 4), (4, 9), (0x10, 1), (2, 0xcd), (0x40, 3)]
        );
    }

    #[test]
    fn every_lamp_takes_its_colour_from_a_key_that_every_keyboard_has() {
        for lamp in all().filter(|lamp| !is_keypad(*lamp)) {
            let key = source(lamp);
            let mut shared = ngine_core::keys::KEYS.iter();
            assert!(
                shared.any(|shared| shared.hid == key && !shared.is_numpad()),
                "{lamp:x}"
            );
        }
        // A, menu na miejscu klawisza SteelSeries, Print Screen, G1 i logo.
        let known = [4, 101, 70, 0x101, 0x201].map(source);
        assert_eq!(known, [4, 240, 73, 53, 41]);
    }
}
