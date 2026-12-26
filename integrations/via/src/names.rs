//! Który klawisz jest który. Definicja podaje tylko miejsca w matrycy, a panel
//! i efekty wskazują klawisz kodem HID, więc trzeba dobrać go do rysunku.

use ngine_core::keys::{KEYS, Key};

use crate::definition::Place;

const MENU: u8 = 0x65;
/// Miejsce klawisza Menu na wspólnym rysunku klawiatury.
const MENU_PLACE: u8 = 240;
/// Klawisze, które ma `device::key_name`, a nie ma ich wspólny rysunek.
pub const UNDRAWN: [u8; 18] = [
    0x32, 0x46, 0x47, 0x48, 0x64, MENU, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71,
    0x72, 0x73,
];

/// Klawisz na wspólnym rysunku, o ile na nim jest.
pub fn drawn(code: u8) -> Option<u8> {
    let code = if code == MENU { MENU_PLACE } else { code };
    KEYS.iter().any(|key| key.hid == code).then_some(code)
}

/// Kod HID każdego klawisza, w kolejności `places`. `codes` to kody z pierwszej
/// warstwy. Główny blok rozpoznajemy po kształcie, bo jego klawisze mogą mieć
/// już zmienione działanie. Pozostałe po działaniu, a na końcu po położeniu.
pub fn assign(places: &[Place], codes: &[u16]) -> Vec<Option<u8>> {
    let mut names = vec![None; places.len()];
    let origin = main_block(places);
    if let Some(origin) = origin {
        for key in KEYS.iter().filter(|key| is_main(key)) {
            let (x, y) = position(key, origin);
            let under = |place: &Place| {
                (place.x - x).abs() <= place.width / 2. && (place.y - y).abs() <= 0.4
            };
            if let Some(n) = places.iter().position(under) {
                names[n].get_or_insert(key.hid);
            }
        }
    }
    for (n, code) in codes.iter().enumerate().take(places.len()) {
        let Ok(code) = u8::try_from(*code) else {
            continue;
        };
        let has_name = drawn(code).is_some() || UNDRAWN.contains(&code);
        if names[n].is_none() && has_name && code != MENU_PLACE && !names.contains(&Some(code)) {
            names[n] = Some(code);
        }
    }
    let origin = origin.unwrap_or_else(|| {
        let bottom = places.iter().map(|place| place.y).fold(0., f32::max);
        (0., bottom - 5.)
    });
    for (n, place) in places.iter().enumerate() {
        if names[n].is_some() {
            continue;
        }
        let distance = |key: &Key| {
            let (x, y) = position(key, origin);
            // Sąsiad z tego samego rzędu jest lepszy niż bliższy z innego.
            (place.x - x).hypot((place.y - y) * 4.)
        };
        names[n] = KEYS
            .iter()
            .filter(|key| key.hid != MENU_PLACE && !names.contains(&Some(key.hid)))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .map(|key| key.hid);
    }
    names
}

/// Wspólny rysunek ma między rzędem F a cyframi zwykły odstęp.
fn position(key: &Key, (left, top): (f32, f32)) -> (f32, f32) {
    (left + key.x, top + f32::from(key.row))
}

/// Klawisze, które na każdej zwykłej klawiaturze leżą tak samo. Na prawo od
/// spacji i w rogu przy cyfrach bywa różnie.
fn is_main(key: &Key) -> bool {
    const RIGHT_EDGE: f32 = 15.;
    const BACKTICK: u8 = 53;
    const SPACE: u8 = 44;
    match key.row {
        0 => false,
        5 => key.x < 4. || key.hid == SPACE,
        _ => key.x < RIGHT_EDGE && key.hid != BACKTICK,
    }
}

/// Lewy górny róg głównego bloku, gdy wszystkie litery leżą jak na zwykłej
/// klawiaturze. Układ dzielony albo prosty go nie ma.
fn main_block(places: &[Place]) -> Option<(f32, f32)> {
    const TOLERANCE: f32 = 0.2;
    let letters: Vec<_> = KEYS
        .iter()
        .filter(|key| (4..=29).contains(&key.hid))
        .collect();
    let first = letters[0];
    places
        .iter()
        .map(|place| (place.x - first.x, place.y - f32::from(first.row)))
        .find(|origin| {
            letters.iter().all(|key| {
                let (x, y) = position(key, *origin);
                places.iter().any(|place| {
                    (place.x - x).abs() <= TOLERANCE && (place.y - y).abs() <= TOLERANCE
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::Definition;
    use std::collections::BTreeSet;

    fn sixty() -> Vec<Place> {
        let packed = include_bytes!("../testdata/definition.xz");
        Definition::unpack(packed, 0).unwrap().places
    }

    fn at(places: &[Place], row: u8, column: u8) -> usize {
        let here = |place: &Place| (place.row, place.column) == (row, column);
        places.iter().position(here).unwrap()
    }

    #[test]
    fn the_main_block_keeps_its_names_after_remapping() {
        let places = sixty();
        // Caps Lock działa jak Ctrl, a Q jak głośność.
        let mut codes = vec![0u16; places.len()];
        codes[at(&places, 2, 0)] = 0xe0;
        codes[at(&places, 1, 1)] = 0xa9;
        codes[at(&places, 0, 0)] = 0x29;
        let names = assign(&places, &codes);
        assert_eq!(names[at(&places, 2, 0)], Some(57));
        assert_eq!(names[at(&places, 1, 1)], Some(20));
        // Róg to Esc, bo tak działa, a nie znak spod cyfr.
        assert_eq!(names[at(&places, 0, 0)], Some(0x29));
        assert_eq!(names[at(&places, 4, 3)], Some(44));
        let unique: BTreeSet<_> = names.iter().flatten().collect();
        assert_eq!(unique.len(), 61);
    }

    #[test]
    fn keys_outside_the_main_block_are_named_by_what_they_do() {
        let places = sixty();
        let mut codes = vec![0u16; places.len()];
        codes[at(&places, 4, 5)] = MENU.into();
        codes[at(&places, 4, 6)] = 0x5221;
        codes[at(&places, 4, 7)] = 0x4f;
        let names = assign(&places, &codes);
        assert_eq!(names[at(&places, 4, 5)], Some(MENU));
        assert_eq!(names[at(&places, 4, 7)], Some(0x4f));
        // Fn nie ma kodu HID, więc bierze nazwę po miejscu.
        assert!(names[at(&places, 4, 6)].is_some());
        assert_eq!(drawn(MENU), Some(MENU_PLACE));
        assert_eq!(drawn(0x64), None);
    }

    #[test]
    fn a_grid_keyboard_is_named_by_its_keycodes() {
        let places: Vec<_> = (0..12u8)
            .map(|n| Place {
                row: n / 4,
                column: n % 4,
                x: f32::from(n % 4) + 0.5,
                y: f32::from(n / 4) + 0.5,
                width: 1.,
            })
            .collect();
        let codes: Vec<u16> = (4..16).collect();
        let names = assign(&places, &codes);
        let expected: Vec<_> = (4..16).map(Some).collect();
        assert_eq!(names, expected);
    }
}
