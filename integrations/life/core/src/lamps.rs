//! Pojedyncze światła klawiatur: nasze numery, nazwy i numery w obu wersjach
//! HID++.

use crate::keys::hid_name;

/// Zwykły klawisz ma numer z HID. Reszta zaczyna się od kolejnych setek
/// szesnastkowych.
pub type Lamp = u16;

const G_KEYS: Lamp = 0x100;
const LOGO: Lamp = 0x200;
const MEDIA: Lamp = 0x300;
const SIGNS: Lamp = 0x400;

/// Lampy spoza zwykłych klawiszy.
const EXTRA: [(Lamp, &str); 21] = [
    (G_KEYS + 1, "G1"),
    (G_KEYS + 2, "G2"),
    (G_KEYS + 3, "G3"),
    (G_KEYS + 4, "G4"),
    (G_KEYS + 5, "G5"),
    (G_KEYS + 6, "G6"),
    (G_KEYS + 7, "G7"),
    (G_KEYS + 8, "G8"),
    (G_KEYS + 9, "G9"),
    (LOGO + 1, "Logo"),
    (LOGO + 2, "Drugie logo"),
    (MEDIA + 0xb6, "Poprzedni"),
    (MEDIA + 0xcd, "Odtwarzaj"),
    (MEDIA + 0xb5, "Następny"),
    (MEDIA + 0xb7, "Stop"),
    (MEDIA + 0xe2, "Wycisz"),
    (SIGNS + 1, "Jasność"),
    (SIGNS + 2, "Tryb gry"),
    (SIGNS + 3, "Caps Lock"),
    (SIGNS + 4, "Scroll Lock"),
    (SIGNS + 5, "Num Lock"),
];

/// Wszystkie lampy, jakie znamy.
pub fn all() -> impl Iterator<Item = Lamp> {
    (0x04..=0x65)
        .chain(0xe0..=0xe7)
        .chain(EXTRA.map(|(lamp, _)| lamp))
}

pub fn name(lamp: Lamp) -> String {
    let extra = EXTRA.iter().find(|(known, _)| *known == lamp);
    extra.map_or_else(
        || hid_name(lamp as u8),
        |(_, name)| ngine_core::i18n::label(name).to_string(),
    )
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
        assert_eq!((name(4), name(0x103)), ("A".into(), "G3".into()));
    }
}
