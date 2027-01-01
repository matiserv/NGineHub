//! Typowe obudowy klawiatur. Integracja podaje swoje klawisze i obudowę,
//! a stąd dostaje ich miejsca. Ten sam zestaw klawiszy bywa ułożony różnie,
//! więc obudowy nie wolno zgadywać z ich liczby.

use super::{Board, Shape, Spot};
use crate::{keys::KEYS, protocols::onboard::FN};

const FIRST_FUNCTION_KEY: u8 = 0x3a;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Bez odstępów: nawigacja w jednej kolumnie, strzałki wciśnięte w blok.
    Compact,
    /// Strzałki i dwie kolumny nawigacji za wąskim odstępem.
    Split,
    Tenkeyless,
    Full,
}

impl Form {
    /// Kształt z miejscem pod każdym klawiszem, w kolejności podanych kodów.
    /// Nieznany kod nie ma miejsca, więc nie trafia na rysunek.
    pub fn shape(self, codes: impl IntoIterator<Item = u8>) -> Shape {
        self.shape_with(codes, [])
    }

    /// Na końcu dochodzą diody klawiszy bez kodu, np. multimediów: środek
    /// w szerokościach klawisza i rząd.
    pub fn shape_with(
        self,
        codes: impl IntoIterator<Item = u8>,
        others: impl IntoIterator<Item = (f32, u8)>,
    ) -> Shape {
        let codes: Vec<u8> = codes.into_iter().collect();
        let size = Board {
            columns: match self {
                Self::Compact => 16.,
                Self::Split => 17.25,
                Self::Tenkeyless => Board::TENKEYLESS.columns,
                Self::Full => Board::FULL.columns,
            },
            first_row: u8::from(!codes.contains(&FIRST_FUNCTION_KEY)),
        };
        let first = f32::from(size.first_row);
        let spot = |(x, row): (f32, u8)| {
            Spot::new(x / size.columns, (f32::from(row) - first) / (5. - first))
        };
        let keys = codes.iter().filter_map(|&code| {
            let place = self.place(code, size.first_row)?;
            Some(spot(place).under(code))
        });
        Shape::board(size, keys.chain(others.into_iter().map(spot)))
    }

    /// Środek klawisza w szerokościach zwykłego klawisza i jego rząd.
    fn place(self, code: u8, first_row: u8) -> Option<(f32, u8)> {
        let has_functions = first_row == 0;
        let own = match self {
            Self::Compact => match code {
                // F1–F12 w trzech grupach, między Esc a Delete.
                0x3a..=0x3d => Some((f32::from(code - 0x3a) + 2., 0)),
                0x3e..=0x41 => Some((f32::from(code - 0x3e) + 6.5, 0)),
                0x42..=0x45 => Some((f32::from(code - 0x42) + 11., 0)),
                0x49 | 0x4a => Some((15.5, 1)),
                0x4c if has_functions => Some((15.5, 0)),
                0x4c | 0x4d => Some((15.5, 2)),
                0x4b => Some((15.5, 3)),
                0x4e => Some((15.5, 4)),
                0xe5 => Some((13.125, 4)),
                0x52 => Some((14.5, 4)),
                0xe6 => Some((10.5, 5)),
                FN => Some((11.5, 5)),
                0xe4 => Some((12.5, 5)),
                0x50 => Some((13.5, 5)),
                0x51 => Some((14.5, 5)),
                0x4f => Some((15.5, 5)),
                _ => None,
            },
            Self::Split => match code {
                0x3a..=0x3d => Some((f32::from(code - 0x3a) + 1.75, 0)),
                0x3e..=0x41 => Some((f32::from(code - 0x3e) + 6., 0)),
                0x42..=0x45 => Some((f32::from(code - 0x42) + 10.25, 0)),
                0x46 => Some((14.5, 0)),
                0x4a => Some((15.75, 0)),
                0x4d => Some((16.75, 0)),
                0x49 => Some((15.75, 1)),
                0x4b => Some((16.75, 1)),
                0x4c => Some((15.75, 2)),
                0x4e => Some((16.75, 2)),
                0x52 => Some((15.75, 4)),
                0xe4 => Some((13.125, 5)),
                0x50 => Some((14.75, 5)),
                0x51 => Some((15.75, 5)),
                0x4f => Some((16.75, 5)),
                _ => None,
            },
            Self::Tenkeyless | Self::Full => None,
        };
        own.or_else(|| match code {
            // Bez rzędu F klawisz Esc zajmuje miejsce tyldy.
            0x29 => Some((0.5, first_row)),
            0x46..=0x48 => Some((f32::from(code - 0x46) + 15.75, 0)),
            0x32 => Some((13.25, 3)),
            0x64 => Some((1.75, 4)),
            FN => Some((11.875, 5)),
            0x65 => Some((13.125, 5)),
            _ => KEYS
                .iter()
                .find(|key| key.hid == code)
                .map(|key| (key.x, key.row)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(form: Form, codes: &[u8]) -> Vec<(u8, f32, f32)> {
        let shape = form.shape(codes.iter().copied());
        let size = shape.board_size();
        let spot = |spot: &Spot| {
            let (x, row) = size.grid((spot.x, spot.y));
            (spot.key.unwrap(), x, row)
        };
        shape.spots().iter().map(spot).collect()
    }

    #[test]
    fn escape_moves_down_only_without_the_function_row() {
        assert_eq!(places(Form::Compact, &[0x29]), [(0x29, 0.5, 1.)]);
        let with_functions = places(Form::Split, &[0x29, 0x3a]);
        assert_eq!(with_functions, [(0x29, 0.5, 0.), (0x3a, 1.75, 0.)]);
    }

    #[test]
    fn the_same_keys_sit_elsewhere_in_another_case() {
        let codes = [0x49, 0x4b, 0x52];
        assert_eq!(
            places(Form::Compact, &codes),
            [(0x49, 15.5, 1.), (0x4b, 15.5, 3.), (0x52, 14.5, 4.)]
        );
        let split = places(Form::Split, &codes);
        let expected = [(0x49, 15.75, 1.), (0x4b, 16.75, 1.), (0x52, 15.75, 4.)];
        for (found, expected) in split.iter().zip(expected) {
            assert_eq!(found.0, expected.0);
            assert!((found.1 - expected.1).abs() < 0.001 && found.2 == expected.2);
        }
    }

    #[test]
    fn an_unknown_key_is_left_out_instead_of_landing_in_a_corner() {
        assert_eq!(places(Form::Full, &[0xff, FN]).len(), 1);
    }
}
