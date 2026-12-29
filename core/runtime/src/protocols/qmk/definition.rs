//! Opis układu klawiszy, który klawiatura Vial nosi w sobie: JSON spakowany XZ
//! z rysunkiem w formacie keyboard-layout-editor. To dane z urządzenia, więc
//! każdy rozmiar ma granicę.

use std::collections::BTreeSet;
use std::io::Read;

use serde::Deserialize;
use serde_json::Value;

/// Klawisz w szerokościach zwykłego klawisza.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub row: u8,
    pub column: u8,
    /// Środek klawisza.
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    /// Wiersze i kolumny matrycy, nie rysunku.
    pub matrix: (u8, u8),
    pub places: Vec<Place>,
}

#[derive(Deserialize)]
struct File {
    matrix: Matrix,
    layouts: Layouts,
}

#[derive(Deserialize)]
struct Matrix {
    rows: u8,
    cols: u8,
}

#[derive(Deserialize)]
struct Layouts {
    /// Rzędy klawiszy. Wpis, który nie jest listą, opisuje autora i obudowę.
    keymap: Vec<Value>,
    /// Warianty układu: nazwa przełącznika albo lista z nazwą i możliwościami.
    #[serde(default)]
    labels: Vec<Value>,
}

/// Zmiana położenia albo rozmiaru następnego klawisza.
#[derive(Deserialize)]
struct Move {
    x: Option<f32>,
    y: Option<f32>,
    w: Option<f32>,
    h: Option<f32>,
    r: Option<f32>,
    rx: Option<f32>,
    ry: Option<f32>,
    #[serde(default)]
    d: bool,
}

/// Tyle bitów zajmuje wybór wariantu w wartości zapisanej w klawiaturze.
fn bits(label: &Value) -> u32 {
    let choices = label.as_array().map_or(2, |texts| texts.len().max(2) - 1);
    usize::BITS - (choices - 1).leading_zeros()
}

/// Klawisz razem z wariantem układu, do którego należy.
struct Drawn {
    place: Place,
    option: Option<(usize, u32)>,
}

impl Definition {
    pub fn unpack(packed: &[u8], options: u32) -> Option<Self> {
        const LARGEST: u64 = 1024 * 1024;
        // Słownik ma 8 MiB, bo tak pakuje domyślnie narzędzie Vial.
        const MEMORY_KIB: u32 = 16 * 1024;
        let mut json = Vec::new();
        lzma_rust2::XzReader::new_mem_limit(packed, false, MEMORY_KIB)
            .take(LARGEST)
            .read_to_end(&mut json)
            .ok()?;
        Self::parse(&json, options)
    }

    pub fn parse(json: &[u8], options: u32) -> Option<Self> {
        const LARGEST_MATRIX: std::ops::RangeInclusive<u8> = 1..=64;
        let File { matrix, layouts } = serde_json::from_slice(json).ok()?;
        let size = (matrix.rows, matrix.cols);
        if !LARGEST_MATRIX.contains(&size.0) || !LARGEST_MATRIX.contains(&size.1) {
            return None;
        }
        let drawn = draw(&layouts.keymap)?;
        let mut places = choose(drawn, &selected(&layouts.labels, options));
        let mut seen = BTreeSet::new();
        places.retain(|place| {
            place.row < size.0 && place.column < size.1 && seen.insert((place.row, place.column))
        });
        let left = places.iter().map(|p| p.x - p.width / 2.).reduce(f32::min)?;
        let top = places.iter().map(|p| p.y).reduce(f32::min)?;
        for place in &mut places {
            place.x -= left;
            // Środek pierwszego rzędu.
            place.y += 0.5 - top;
        }
        Some(Self {
            matrix: size,
            places,
        })
    }
}

fn draw(rows: &[Value]) -> Option<Vec<Drawn>> {
    const MOST_KEYS: usize = 512;
    const FARTHEST: f32 = 100.;
    let mut keys = Vec::new();
    let (mut x, mut y, mut width, mut height, mut skipped) = (0f32, 0f32, 1f32, 1f32, false);
    // Obrócona część klawiatury: kąt i punkt, wokół którego się obraca.
    let (mut angle, mut around) = (0f32, (0f32, 0f32));
    for cells in rows.iter().filter_map(Value::as_array) {
        for cell in cells {
            match cell.as_str() {
                None => {
                    let change = Move::deserialize(cell).ok()?;
                    angle = change.r.unwrap_or(angle);
                    if change.rx.is_some() || change.ry.is_some() {
                        around = (change.rx.unwrap_or(around.0), change.ry.unwrap_or(around.1));
                        (x, y) = around;
                    }
                    x += change.x.unwrap_or_default();
                    y += change.y.unwrap_or_default();
                    width = change.w.unwrap_or(width);
                    height = change.h.unwrap_or(height);
                    skipped = change.d;
                }
                Some(labels) => {
                    let centre = rotated((x + width / 2., y + height / 2.), around, angle);
                    let sane = [centre.0, centre.1, width]
                        .iter()
                        .all(|number| number.abs() <= FARTHEST);
                    if !sane || keys.len() == MOST_KEYS {
                        return None;
                    }
                    if !skipped && let Some(key) = labelled(labels, centre, width) {
                        keys.push(key);
                    }
                    x += width;
                    (width, height, skipped) = (1., 1., false);
                }
            }
        }
        x = around.0;
        y += 1.;
    }
    Some(keys)
}

fn rotated((x, y): (f32, f32), (cx, cy): (f32, f32), degrees: f32) -> (f32, f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
}

/// Pierwszy napis to miejsce w matrycy, czwarty wariant układu, a dziesiąty
/// odróżnia pokrętło.
fn labelled(labels: &str, (x, y): (f32, f32), width: f32) -> Option<Drawn> {
    fn pair<T: std::str::FromStr>(text: &str) -> Option<(T, T)> {
        let (first, second) = text.split_once(',')?;
        Some((first.trim().parse().ok()?, second.trim().parse().ok()?))
    }
    let mut labels = labels.split('\n');
    let (row, column) = pair(labels.next()?)?;
    let option = labels.nth(2).and_then(pair::<u32>);
    if labels.nth(5) == Some("e") {
        return None;
    }
    let place = Place {
        row,
        column,
        x,
        y,
        width,
    };
    Some(Drawn {
        place,
        option: option.map(|(number, choice)| (number as usize, choice)),
    })
}

/// Wybór w każdym wariancie. Ostatni wariant ma najmłodsze bity.
fn selected(labels: &[Value], mut options: u32) -> Vec<u32> {
    let mut choices: Vec<_> = labels
        .iter()
        .rev()
        .map(|label| {
            let bits = bits(label);
            let choice = options & 1u32.checked_shl(bits).unwrap_or(0).wrapping_sub(1);
            options = options.checked_shr(bits).unwrap_or(0);
            choice
        })
        .collect();
    choices.reverse();
    choices
}

/// Warianty są narysowane obok siebie, więc wybrany trafia na miejsce
/// pierwszego.
fn choose(drawn: Vec<Drawn>, selected: &[u32]) -> Vec<Place> {
    let corner = |option: (usize, u32)| {
        let keys = || drawn.iter().filter(move |key| key.option == Some(option));
        let left = keys().map(|key| key.place.x - key.place.width / 2.);
        let top = keys().map(|key| key.place.y);
        Some((left.reduce(f32::min)?, top.reduce(f32::min)?))
    };
    drawn
        .iter()
        .filter_map(|key| {
            let mut place = key.place;
            if let Some(option @ (number, choice)) = key.option {
                if selected.get(number).copied().unwrap_or(0) != choice {
                    return None;
                }
                if let (Some(first), Some(own)) = (corner((number, 0)), corner(option)) {
                    place.x += first.0 - own.0;
                    place.y += first.1 - own.1;
                }
            }
            Some(place)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Matryca 3 na 4, dzielony Backspace jako przełącznik i Enter w dwóch
    /// wersjach narysowanych obok.
    const JSON: &str = r#"{
        "matrix": {"rows": 3, "cols": 4},
        "layouts": {
            "labels": ["Split", ["Enter", "ANSI", "ISO", "Big"]],
            "keymap": [
                {"name": "autor"},
                [{"x": 1, "y": 2}, "0,0", {"w": 2}, "0,1\n\n\n0,0", {"x": 1}, "0,1\n\n\n0,1", "0,2\n\n\n0,1"],
                [{"x": 1}, "1,0", {"w": 2}, "1,1\n\n\n1,0", {"x": 2, "w": 1.5}, "1,1\n\n\n1,2"],
                [{"x": 1, "d": true}, "2,0", "0,0\n\n\n\n\n\n\n\n\ne", "9,9", "2,3"]
            ]
        }
    }"#;

    fn places(options: u32) -> Vec<(u8, u8, f32, f32, f32)> {
        let definition = Definition::parse(JSON.as_bytes(), options).unwrap();
        assert_eq!(definition.matrix, (3, 4));
        let flat = |p: &Place| (p.row, p.column, p.x, p.y, p.width);
        definition.places.iter().map(flat).collect()
    }

    #[test]
    fn only_the_chosen_variant_is_kept_and_moved_into_place() {
        let first = places(0);
        assert_eq!(
            first,
            [
                (0, 0, 0.5, 0.5, 1.),
                (0, 1, 2., 0.5, 2.),
                (1, 0, 0.5, 1.5, 1.),
                (1, 1, 2., 1.5, 2.),
                (2, 3, 3.5, 2.5, 1.),
            ]
        );
        // Ostatni wariant ma dwa najmłodsze bity: Enter 2, dzielony Backspace.
        let second = places(0b110);
        assert_eq!(second[1], (0, 1, 1.5, 0.5, 1.));
        assert_eq!(second[2], (0, 2, 2.5, 0.5, 1.));
        assert_eq!(second[4], (1, 1, 1.75, 1.5, 1.5));
    }

    #[test]
    fn rotated_keys_land_where_they_are_drawn() {
        let json = r#"{"matrix": {"rows": 1, "cols": 2}, "layouts": {"keymap": [
            ["0,0"], [{"r": 90, "rx": 5, "ry": 0}, "0,1"]
        ]}}"#;
        let definition = Definition::parse(json.as_bytes(), 0).unwrap();
        let turned = definition.places[1];
        assert!((turned.x - 4.5).abs() < 0.001 && (turned.y - 0.5).abs() < 0.001);
    }

    #[test]
    fn definitions_that_make_no_sense_are_refused() {
        let with = |matrix: &str, keymap: &str| {
            format!(r#"{{"matrix": {matrix}, "layouts": {{"keymap": {keymap}}}}}"#)
        };
        for json in [
            String::new(),
            with(r#"{"rows": 0, "cols": 4}"#, r#"[["0,0"]]"#),
            with(r#"{"rows": 200, "cols": 4}"#, r#"[["0,0"]]"#),
            with(r#"{"rows": 1, "cols": 1}"#, "[]"),
            with(r#"{"rows": 1, "cols": 1}"#, r#"[[{"x": 1e30}, "0,0"]]"#),
            with(
                r#"{"rows": 1, "cols": 1}"#,
                &format!("[[{}\"0,0\"]]", "\"0,0\",".repeat(600)),
            ),
        ] {
            assert_eq!(Definition::parse(json.as_bytes(), 0), None);
        }
    }

    #[test]
    fn a_definition_packed_like_in_the_firmware_is_read() {
        let packed = include_bytes!("../../../testdata/vial-definition.xz");
        let definition = Definition::unpack(packed, 0).unwrap();
        assert_eq!((definition.matrix, definition.places.len()), ((5, 14), 61));
        // Urwany i uszkodzony opis to błąd, a nie awaria.
        assert_eq!(Definition::unpack(&packed[..packed.len() / 2], 0), None);
        let mut damaged = packed.to_vec();
        damaged[packed.len() / 2] ^= 0xff;
        assert_eq!(Definition::unpack(&damaged, 0), None);
    }
}
