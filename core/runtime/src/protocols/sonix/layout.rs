//! Układy klawiszy. Każdy składa się z części wspólnych dla kilku klawiatur.
//! Klawisza Fn nie ma na listach, bo nie wolno go zabrać.

use crate::{
    lights::{Shape, form::Form},
    protocols::onboard::FN,
};

/// Miejsce w tabeli klawiszy i kod HID klawisza, który się tam znajduje.
type Place = (u8, u8);

/// Miejsce Fn jest takie samo we wszystkich układach producenta.
const FN_SLOT: u8 = 85;
/// Wyciszenie, ciszej i głośniej, nad blokiem numerycznym.
const VOLUME_SLOTS: [u8; 3] = [15, 14, 13];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    parts: &'static [&'static [Place]],
    form: Form,
    /// Klawisze multimedialne mają tylko pełne klawiatury. Kalkulator leży
    /// w tabeli różnie, więc zapisujemy jego miejsce.
    calculator: Option<u8>,
}

impl Layout {
    /// Nawigacja w dwóch kolumnach za odstępem, jak w Nubi NK68.
    pub const PERCENT_65: Self = Self::new(Form::Split, &[LETTERS, ANSI, RIGHT_CTRL, INSERT]);
    pub const PERCENT_65_ISO: Self = Self::new(Form::Split, &[LETTERS, ISO, RIGHT_CTRL, INSERT]);
    /// Te same klawisze bez odstępu, z nawigacją w jednej kolumnie.
    pub const PERCENT_65_COMPACT: Self =
        Self::new(Form::Compact, &[LETTERS, ANSI, RIGHT_CTRL, INSERT]);
    /// W miejscu Insert ma Home.
    pub const PERCENT_65_HOME: Self = Self::new(Form::Compact, &[LETTERS, ANSI, RIGHT_CTRL, HOME]);
    pub const PERCENT_65_HOME_ISO: Self =
        Self::new(Form::Compact, &[LETTERS, ISO, RIGHT_CTRL, HOME]);
    pub const PERCENT_75: Self = Self::new(
        Form::Split,
        &[
            LETTERS,
            ANSI,
            RIGHT_CTRL,
            FUNCTION_ROW,
            INSERT,
            HOME,
            END,
            PRINT_SCREEN,
        ],
    );
    pub const PERCENT_75_ISO: Self = Self::new(
        Form::Split,
        &[
            LETTERS,
            ISO,
            RIGHT_CTRL,
            FUNCTION_ROW,
            INSERT,
            HOME,
            END,
            PRINT_SCREEN,
        ],
    );
    pub const KEYS_81: Self = Self::new(Form::Compact, &[LETTERS, ANSI, FUNCTION_ROW, HOME, END]);
    pub const KEYS_85: Self = Self::new(
        Form::Tenkeyless,
        &[
            LETTERS,
            ANSI,
            RIGHT_CTRL,
            FUNCTION_ROW,
            INSERT,
            HOME,
            END,
            PRINT_SCREEN,
            MENU,
        ],
    );
    pub const TKL: Self = Self::new(Form::Tenkeyless, TKL);
    pub const TKL_ISO: Self = Self::new(Form::Tenkeyless, TKL_ISO);
    pub const FULL: Self = Self::new(Form::Full, FULL).calculator_at(120);
    pub const FULL_ISO: Self = Self::new(Form::Full, FULL_ISO).calculator_at(120);

    const fn new(form: Form, parts: &'static [&'static [Place]]) -> Self {
        Self {
            parts,
            form,
            calculator: None,
        }
    }

    pub const fn calculator_at(self, slot: u8) -> Self {
        Self {
            calculator: Some(slot),
            ..self
        }
    }

    /// Miejsce w pamięci i kod HID każdego klawisza układu.
    pub(super) fn keys(self) -> impl Iterator<Item = (usize, u8)> {
        let places = self.parts.iter().copied().flatten();
        places.map(|&(slot, code)| (usize::from(slot), code))
    }

    fn media(self) -> impl Iterator<Item = u8> {
        let calculator = self.calculator.into_iter();
        calculator.flat_map(|slot| [slot].into_iter().chain(VOLUME_SLOTS))
    }

    /// Miejsca w tabeli wszystkich diod, także Fn i multimediów. W tej samej
    /// kolejności położenie diod podaje `shape`.
    pub(super) fn leds(self) -> impl Iterator<Item = u8> {
        let keys = self.parts.iter().copied().flatten();
        let keys = keys.map(|&(slot, _)| slot);
        keys.chain([FN_SLOT]).chain(self.media())
    }

    /// Położenie klawiszy i ich diod na obudowie.
    pub fn shape(self) -> Shape {
        let codes = self.keys().map(|(_, code)| code).chain([FN]);
        let media = self.media().enumerate();
        // Nad kolumnami bloku numerycznego.
        let media = media.map(|(index, _)| (19. + index as f32, 0));
        self.form.shape_with(codes, media)
    }

    /// Strefy `shape` rzędami od lewej. Tak odbiornik liczy diody, bo w jego
    /// klatkach nie ma numerów.
    pub(super) fn by_rows(self) -> Vec<usize> {
        const ENTER: u8 = 0x28;
        const ISO_HASH: u8 = 0x32;
        let is_iso = self.keys().any(|(_, code)| code == ISO_HASH);
        let shape = self.shape();
        let board = shape.board_size();
        let places = shape.spots().iter().map(|spot| match spot.key {
            // Wysoki Enter należy u producenta do górnego z dwóch rzędów.
            Some(ENTER) if is_iso => (14.25, 2.),
            _ => board.grid((spot.x, spot.y)),
        });
        let places: Vec<(f32, f32)> = places.collect();
        let mut order: Vec<usize> = (0..places.len()).collect();
        order.sort_by(|&a, &b| {
            let ((x, row), (other_x, other_row)) = (places[a], places[b]);
            let rows = row.round().total_cmp(&other_row.round());
            rows.then(x.total_cmp(&other_x))
        });
        order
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
            (Layout::PERCENT_65_COMPACT, 68),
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

            // Każda dioda ma własne miejsce w tabeli i na rysunku.
            let media = if layout.calculator.is_some() { 4 } else { 0 };
            let leds: HashSet<_> = layout.leds().collect();
            let shape = layout.shape();
            let places: HashSet<_> = shape
                .spots()
                .iter()
                .map(|spot| (spot.x.to_bits(), spot.y.to_bits()))
                .collect();
            assert_eq!(leds.len(), documented + media);
            assert_eq!(places.len(), documented + media);
            let drawn = shape.spots().iter().map(|spot| spot.key);
            let codes = keys.iter().map(|key| Some(key.1));
            let others = std::iter::repeat_n(None, media);
            assert!(drawn.eq(codes.chain([Some(FN)]).chain(others)));
        }
    }

    #[test]
    fn the_receiver_counts_keys_in_the_vendor_order() {
        // Listy klawiszy modeli 2,4 GHz z app.darkproject.eu, rząd po rzędzie.
        #[rustfmt::skip]
        let full: &[&[u8]] = &[
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 99, 100, 102, 96, 15, 14, 13],
            &[16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 92, 103, 104, 105, 29, 30, 31, 109],
            &[32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 60, 106, 107, 108, 45, 46, 47, 110],
            &[48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 76, 61, 62, 63],
            &[64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 90, 77, 78, 79, 95],
            &[80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 91, 93, 94],
        ];
        #[rustfmt::skip]
        let full_iso: &[&[u8]] = &[
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 99, 100, 102, 120, 15, 14, 13],
            full[1],
            &[32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 76, 106, 107, 108, 45, 46, 47, 110],
            &[48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 97, 61, 62, 63],
            &[64, 98, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 90, 77, 78, 79, 95],
            full[5],
        ];
        #[rustfmt::skip]
        let small: &[&[u8]] = &[
            &[0, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 92, 104],
            &[32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 60, 106],
            &[48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 76, 105],
            &[64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 90, 108],
            &[80, 81, 82, 83, 84, 85, 87, 88, 89, 91],
        ];
        #[rustfmt::skip]
        let small_iso: &[&[u8]] = &[
            small[0],
            &[32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 76, 106],
            &[48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 97, 105],
            &[64, 98, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 90, 108],
            small[4],
        ];
        #[rustfmt::skip]
        let rest: [&[u8]; 5] = [
            &[16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 92, 103, 104, 105],
            &[32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 60, 106, 107, 108],
            &[48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 76],
            &[64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 90],
            &[80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 91],
        ];
        let functions = &full[0][..14];
        let keys_85 = [&[functions], &rest[..]].concat();
        let tkl = [&[&full[0][..16]], &rest[..]].concat();
        for (layout, rows) in [
            (Layout::FULL.calculator_at(96), full),
            (Layout::FULL_ISO, full_iso),
            (Layout::PERCENT_65_HOME, small),
            (Layout::PERCENT_65_HOME_ISO, small_iso),
            (Layout::KEYS_85, &keys_85),
            (Layout::TKL, &tkl),
        ] {
            let leds: Vec<_> = layout.leds().collect();
            let order: Vec<_> = layout.by_rows().iter().map(|&zone| leds[zone]).collect();
            assert_eq!(order, rows.concat());
        }
    }
}
