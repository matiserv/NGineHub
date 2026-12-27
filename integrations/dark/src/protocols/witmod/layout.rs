//! Numery w matrycy Witmod to współrzędne elektryczne, nie indeksy
//! klawiszy w kolejności czytania. Jedno źródło dla podglądu i raportów.

use ngine_core::{
    keys::KEYS,
    lights::{Board, Shape, Spot},
};

pub(super) const CELLS: usize = 6 * 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layout {
    Kd68,
    Kd83,
    Kd87,
    Kd104,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Model {
    pub code: &'static str,
    pub layout: Layout,
    pub iso: bool,
}

impl Model {
    pub fn from_code(code: &str) -> Option<Self> {
        use Layout::*;
        // Dokładny identyfikator z piątego pola 0D. Samo GK8110 obejmuje
        // również klawiatury Red Square.
        const MODELS: &[(&str, Layout, bool)] = &[
            ("GK8110DPRGBEU", Kd87, false),
            ("GK8110UKDPRGB", Kd87, true),
            ("GK8120SKRGB", Kd104, false),
            ("GK8170MDPRGBEU", Kd83, false),
            ("K8170DPUKRGB", Kd83, true),
            ("GK8150SKRGB", Kd68, false),
            ("GK8150SKRGBEU", Kd68, false),
            ("GK8151UKDPRGB", Kd68, true),
        ];
        let &(code, layout, iso) = MODELS.iter().find(|m| m.0 == code)?;
        Some(Self { code, layout, iso })
    }

    pub fn name(self) -> &'static str {
        use Layout::*;
        match (self.layout, self.iso) {
            (Kd68, false) => "Dark Project KD68B",
            (Kd68, true) => "Dark Project KD68B ISO",
            (Kd83, false) => "Dark Project KD83A",
            (Kd83, true) => "Dark Project KD83A ISO",
            (Kd87, false) => "Dark Project KD87A",
            (Kd87, true) => "Dark Project KD87A ISO",
            (Kd104, _) => "Dark Project KD104A",
        }
    }

    fn compact(self) -> bool {
        matches!(self.layout, Layout::Kd68 | Layout::Kd83)
    }

    fn size(self) -> Board {
        match self.layout {
            Layout::Kd104 => Board::FULL,
            Layout::Kd87 => Board::TENKEYLESS,
            _ => Board {
                columns: 16.,
                first_row: u8::from(self.layout == Layout::Kd68),
            },
        }
    }

    /// Kod HID w każdej z 132 komórek. Zero to przerwa, która również
    /// zajmuje trzy bajty na przewodzie. 0xF0 w NGineHub to klawisz Fn.
    fn matrix(self) -> [u8; CELLS] {
        let mut rows = [[0; 22]; 6];
        if self.layout != Layout::Kd68 {
            rows[0][0] = 41;
            for n in 0..12 {
                let gap = usize::from(n >= 4 && !self.compact());
                rows[0][2 + n + gap] = 58 + n as u8;
            }
        }
        rows[1][..13].copy_from_slice(&[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46]);
        rows[1][14] = 42;
        rows[2][..13].copy_from_slice(&[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48]);
        rows[3][0] = 57;
        rows[3][2..13].copy_from_slice(&[4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52]);
        rows[3][14] = 40;
        rows[4][0] = 225;
        rows[4][2..12].copy_from_slice(&[29, 27, 6, 25, 5, 17, 16, 54, 55, 56]);
        if self.iso {
            rows[3][13] = 50;
            rows[4][1] = 100;
        } else {
            rows[2][14] = 49;
        }
        rows[5][..3].copy_from_slice(&[224, 227, 226]);
        rows[5][6] = 44;
        rows[5][10..12].copy_from_slice(&[230, 240]);
        if self.compact() {
            // W konfiguratorze KD68 współdzieli matrycę z KD83. Prawa
            // kolumna ma inne nasadki. Pozycje wymagają sprawdzenia na sztuce.
            if self.layout == Layout::Kd68 {
                rows[1][0] = 41;
                rows[1][15] = 73;
                rows[2][15] = if self.iso { 77 } else { 76 };
                rows[5][12] = 228;
            } else {
                rows[0][14..16].copy_from_slice(&[70, 76]);
                rows[1][15] = 74;
                rows[2][15] = 77;
                rows[5][12] = 101;
            }
            rows[3][15] = 75;
            rows[4][13..16].copy_from_slice(&[229, 82, 78]);
            rows[5][13..16].copy_from_slice(&[80, 81, 79]);
        } else {
            rows[0][15..18].copy_from_slice(&[70, 71, 72]);
            rows[1][15..18].copy_from_slice(&[73, 74, 75]);
            rows[2][15..18].copy_from_slice(&[76, 77, 78]);
            rows[4][14] = 229;
            rows[4][16] = 82;
            rows[5][12..14].copy_from_slice(&[101, 228]);
            rows[5][15..18].copy_from_slice(&[80, 81, 79]);
        }
        if self.layout == Layout::Kd104 {
            rows[1][18..22].copy_from_slice(&[83, 84, 85, 86]);
            rows[2][18..22].copy_from_slice(&[95, 96, 97, 87]);
            rows[3][18..21].copy_from_slice(&[92, 93, 94]);
            rows[4][18..22].copy_from_slice(&[89, 90, 91, 88]);
            rows[5][18] = 98;
            rows[5][20] = 99;
        }
        std::array::from_fn(|index| rows[index / 22][index % 22])
    }

    pub fn keys(self) -> impl Iterator<Item = (usize, u8)> {
        self.matrix()
            .into_iter()
            .enumerate()
            .filter(|&(_, hid)| hid != 0)
    }

    pub fn shape(self) -> Shape {
        let size = self.size();
        let first = f32::from(size.first_row);
        Shape::board(
            size,
            self.keys().map(|(slot, hid)| {
                let row = slot / 22;
                let col = slot % 22;
                let key = KEYS.iter().find(|key| key.hid == hid);
                let x = match (row, col) {
                    (0, 15..=17) if !self.compact() => col as f32 + 0.75,
                    (0, _) if self.compact() => col as f32 + 0.5,
                    (_, 15) | (4, 14) | (5, 13..=14) if self.compact() => col as f32 + 0.5,
                    (4, 13) if self.compact() => 13.125,
                    (5, 10..=12) if self.compact() => col as f32 + 0.5,
                    (5, 11) => 11.875,
                    (5, 12) => 13.125,
                    (3, 13) => 13.25,
                    (4, 1) => 1.75,
                    _ => key.map_or(col as f32 + 0.5, |key| key.x),
                };
                Spot::new(x / size.columns, (row as f32 - first) / (5. - first)).under(hid)
            }),
        )
    }
}
