//! Układy klawiszy. Każdy składa się z części wspólnych dla kilku klawiatur.
//! Klawisza Fn nie ma na listach, bo nie wolno go zabrać.

/// Miejsce w tabeli klawiszy i kod HID klawisza, który się tam znajduje.
type Place = (u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout(&'static [&'static [Place]]);

impl Layout {
    pub const PERCENT_65: Self = Self(&[LETTERS, ANSI, RIGHT_CTRL, INSERT]);
    pub const PERCENT_65_ISO: Self = Self(&[LETTERS, ISO, RIGHT_CTRL, INSERT]);
    /// W miejscu Insert ma Home.
    pub const PERCENT_65_HOME: Self = Self(&[LETTERS, ANSI, RIGHT_CTRL, HOME]);
    pub const PERCENT_65_HOME_ISO: Self = Self(&[LETTERS, ISO, RIGHT_CTRL, HOME]);
    pub const PERCENT_75: Self = Self(&[
        LETTERS,
        ANSI,
        RIGHT_CTRL,
        FUNCTION_ROW,
        INSERT,
        HOME,
        END,
        PRINT_SCREEN,
    ]);
    pub const PERCENT_75_ISO: Self = Self(&[
        LETTERS,
        ISO,
        RIGHT_CTRL,
        FUNCTION_ROW,
        INSERT,
        HOME,
        END,
        PRINT_SCREEN,
    ]);
    pub const KEYS_81: Self = Self(&[LETTERS, ANSI, FUNCTION_ROW, HOME, END]);
    pub const KEYS_85: Self = Self(&[
        LETTERS,
        ANSI,
        RIGHT_CTRL,
        FUNCTION_ROW,
        INSERT,
        HOME,
        END,
        PRINT_SCREEN,
        MENU,
    ]);
    pub const TKL: Self = Self(TKL);
    pub const TKL_ISO: Self = Self(TKL_ISO);
    pub const FULL: Self = Self(FULL);
    pub const FULL_ISO: Self = Self(FULL_ISO);

    /// Miejsce w pamięci i kod HID każdego klawisza układu.
    pub(super) fn keys(self) -> impl Iterator<Item = (usize, u8)> {
        let places = self.0.iter().copied().flatten();
        places.map(|&(slot, code)| (usize::from(slot), code))
    }

    pub(super) fn slot(self, code: u8) -> usize {
        self.keys()
            .find(|&(_, other)| other == code)
            .map(|(slot, _)| slot)
            .expect("klawisz spoza układu")
    }
}

const TKL: &[&[Place]] = &[
    LETTERS,
    ANSI,
    RIGHT_CTRL,
    FUNCTION_ROW,
    INSERT,
    HOME,
    END,
    PRINT_SCREEN,
    MENU,
    LOCKS,
];
const TKL_ISO: &[&[Place]] = &[
    LETTERS,
    ISO,
    RIGHT_CTRL,
    FUNCTION_ROW,
    INSERT,
    HOME,
    END,
    PRINT_SCREEN,
    MENU,
    LOCKS,
];
const FULL: &[&[Place]] = &[
    LETTERS,
    ANSI,
    RIGHT_CTRL,
    FUNCTION_ROW,
    INSERT,
    HOME,
    END,
    PRINT_SCREEN,
    MENU,
    LOCKS,
    NUMPAD,
];
const FULL_ISO: &[&[Place]] = &[
    LETTERS,
    ISO,
    RIGHT_CTRL,
    FUNCTION_ROW,
    INSERT,
    HOME,
    END,
    PRINT_SCREEN,
    MENU,
    LOCKS,
    NUMPAD,
];

/// Znaki, modyfikatory, strzałki oraz Delete, Page Up i Page Down.
#[rustfmt::skip]
const LETTERS: &[Place] = &[
    (0, 0x29), (17, 0x1e), (18, 0x1f), (19, 0x20), (20, 0x21), (21, 0x22), (22, 0x23),
    (23, 0x24), (24, 0x25), (25, 0x26), (26, 0x27), (27, 0x2d), (28, 0x2e), (92, 0x2a),
    (32, 0x2b), (33, 0x14), (34, 0x1a), (35, 0x08), (36, 0x15), (37, 0x17), (38, 0x1c),
    (39, 0x18), (40, 0x0c), (41, 0x12), (42, 0x13), (43, 0x2f), (44, 0x30), (48, 0x39),
    (49, 0x04), (50, 0x16), (51, 0x07), (52, 0x09), (53, 0x0a), (54, 0x0b), (55, 0x0d),
    (56, 0x0e), (57, 0x0f), (58, 0x33), (59, 0x34), (76, 0x28), (64, 0xe1), (65, 0x1d),
    (66, 0x1b), (67, 0x06), (68, 0x19), (69, 0x05), (70, 0x11), (71, 0x10), (72, 0x36),
    (73, 0x37), (74, 0x38), (75, 0xe5), (80, 0xe0), (81, 0xe3), (82, 0xe2), (83, 0x2c),
    (84, 0xe6), (88, 0x50), (89, 0x51), (90, 0x52), (91, 0x4f), (105, 0x4b), (106, 0x4c),
    (108, 0x4e),
];
const ANSI: &[Place] = &[(60, 0x31)];
const ISO: &[Place] = &[(97, 0x32), (98, 0x64)];
const RIGHT_CTRL: &[Place] = &[(87, 0xe4)];
const INSERT: &[Place] = &[(103, 0x49)];
const HOME: &[Place] = &[(104, 0x4a)];
const END: &[Place] = &[(107, 0x4d)];
const PRINT_SCREEN: &[Place] = &[(99, 0x46)];
const MENU: &[Place] = &[(86, 0x65)];
const LOCKS: &[Place] = &[(100, 0x47), (102, 0x48)];
#[rustfmt::skip]
const FUNCTION_ROW: &[Place] = &[
    (1, 0x3a), (2, 0x3b), (3, 0x3c), (4, 0x3d), (5, 0x3e), (6, 0x3f), (7, 0x40), (8, 0x41),
    (9, 0x42), (10, 0x43), (11, 0x44), (12, 0x45), (16, 0x35),
];
#[rustfmt::skip]
const NUMPAD: &[Place] = &[
    (29, 0x53), (30, 0x54), (31, 0x55), (45, 0x5f), (46, 0x60), (47, 0x61), (61, 0x5c),
    (62, 0x5d), (63, 0x5e), (77, 0x59), (78, 0x5a), (79, 0x5b), (93, 0x62), (94, 0x63),
    (95, 0x58), (109, 0x56), (110, 0x57),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::key_name;
    use std::collections::HashSet;

    #[test]
    fn layouts_have_unique_places_and_the_documented_number_of_keys() {
        // Dokumentacja liczy także Fn. W pełnym układzie dochodzą cztery
        // klawisze multimedialne bez kodu klawiatury.
        for (layout, documented) in [
            (Layout::PERCENT_65, 68),
            (Layout::PERCENT_65_ISO, 69),
            (Layout::PERCENT_65_HOME, 68),
            (Layout::PERCENT_65_HOME_ISO, 69),
            (Layout::PERCENT_75, 84),
            (Layout::PERCENT_75_ISO, 85),
            (Layout::KEYS_81, 81),
            (Layout::KEYS_85, 85),
            (Layout::TKL, 87),
            (Layout::TKL_ISO, 88),
            (Layout::FULL, 108 - 4),
            (Layout::FULL_ISO, 109 - 4),
        ] {
            let keys: Vec<_> = layout.keys().collect();
            assert_eq!(keys.len() + 1, documented);
            let slots: HashSet<_> = keys.iter().map(|key| key.0).collect();
            let codes: HashSet<_> = keys.iter().map(|key| key.1).collect();
            assert_eq!((slots.len(), codes.len()), (keys.len(), keys.len()));
            assert!(keys.iter().all(|key| key.0 < 128 && key_name(key.1) != "?"));
        }
    }
}
