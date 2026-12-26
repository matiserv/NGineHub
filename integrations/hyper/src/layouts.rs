//! Położenie diod w kolejności raportów. Kolumny pochodzą z układów klawiszy
//! w NGENUITY, a rzędy i kody klawiszy z map w OpenRGB. Alloy Rise nie ma tam
//! mapy, więc jego kody wynikają z kolejności i położenia diod.

use ngine_core::device::LightZone;
use ngine_core::lights::{Board, Spot};

/// `None` to miejsce w raporcie, do którego nie znamy diody.
pub type Leds<const N: usize> = [Option<Spot>; N];

pub const SEVENTY_FIVE: Board = Board {
    columns: 16.0,
    first_row: 0,
};
pub const SIXTY_FIVE: Board = Board {
    columns: 16.0,
    first_row: 1,
};
pub const SIXTY: Board = Board {
    columns: 15.0,
    first_row: 1,
};

/// Tablica kolumn: wartości skrajnych klawiszy i rozmiar klawiatury.
struct Scale {
    first: u8,
    last: u8,
    board: Board,
}

const fn scale(board: Board) -> Scale {
    Scale {
        first: 0,
        last: 255,
        board,
    }
}

impl Scale {
    /// `rows` podaje dla każdej diody rząd klawiszy od góry albo jej miejsce
    /// poza nimi: `S` pasek i klawisze multimedialne, `a`–`g` boki od góry.
    /// Kropka oznacza miejsce bez diody.
    /// `keys` to kody HID klawiszy nad diodami, a zero oznacza diodę bez klawisza
    /// na wspólnym rysunku. 240 to Fn, a pod spacją świecą zwykle trzy diody.
    const fn leds<const N: usize>(
        self,
        columns: &[u8; N],
        rows: &[u8; N],
        keys: &[u8; N],
    ) -> Leds<N> {
        let width = self.board.columns;
        let last_row = (5 - self.board.first_row) as f32;
        let mut leds = [None; N];
        let mut led = 0;
        while led < N {
            let (column, row) = (columns[led], rows[led]);
            leds[led] = match row {
                b'.' => None,
                b'S' => Some(Spot::new(column as f32 / 255.0, 0.0)),
                b'a'..=b'g' => {
                    let edge = if column < 128 { 0.0 } else { 1.0 };
                    Some(Spot::new(edge, (row - b'a') as f32 / 6.0))
                }
                _ => {
                    let along = (column - self.first) as f32 / (self.last - self.first) as f32;
                    let x = (0.5 + along * (width - 1.0)) / width;
                    let spot = Spot::new(x, (row - b'0') as f32 / last_row);
                    Some(match keys[led] {
                        0 => spot,
                        hid => spot.under(hid),
                    })
                }
            };
            led += 1;
        }
        leds
    }
}

/// Alloy Origins.
pub const ORIGINS: Leds<144> = scale(Board::FULL).leds(
    &[
        0, 0, 3, 4, 7, 2, 15, 12, 18, 20, 26, 16, 24, 23, 29, 32, 38, 31, 35, 35, 41, 44, 50, 47,
        47, 47, 53, 56, 62, 128, 59, 59, 65, 67, 74, 75, 76, 71, 76, 79, 85, 128, 88, 82, 88, 91,
        97, 103, 100, 94, 100, 103, 109, 119, 111, 106, 112, 114, 120, 128, 129, 117, 123, 126,
        132, 133, 141, 129, 135, 138, 128, 128, 152, 141, 147, 149, 144, 148, 164, 158, 161, 157,
        154, 163, 180, 180, 180, 128, 128, 180, 192, 192, 192, 128, 192, 192, 204, 204, 204, 128,
        128, 204, 128, 220, 220, 220, 220, 226, 128, 231, 231, 232, 232, 128, 128, 243, 243, 243,
        243, 243, 128, 255, 255, 128, 128, 255, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128,
        128, 128, 128, 128, 128, 128, 128, 128,
    ],
    b"01234541234501234501234501234.01234501234.012345\
      01234501234.0123450123..012345012345012..5012.45\
      012..5.12345.1234..12345.12..4..................",
    &[
        41, 53, 43, 57, 225, 224, 0, 30, 20, 4, 29, 227, 58, 31, 26, 22, 27, 226, 59, 32, 8, 7, 6,
        44, 60, 33, 21, 9, 25, 0, 61, 34, 23, 10, 5, 44, 62, 35, 28, 11, 17, 0, 63, 36, 24, 13, 16,
        44, 64, 37, 12, 14, 54, 230, 65, 38, 18, 15, 55, 0, 66, 39, 19, 51, 56, 240, 67, 45, 47,
        52, 0, 0, 68, 46, 48, 0, 0, 0, 69, 42, 49, 40, 229, 228, 0, 73, 76, 0, 0, 80, 0, 74, 77, 0,
        82, 81, 0, 75, 78, 0, 0, 79, 0, 83, 95, 92, 89, 98, 0, 84, 96, 93, 90, 0, 0, 85, 97, 94,
        91, 99, 0, 86, 87, 0, 0, 88, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
);

/// Alloy Elite 2.
pub const ELITE_2: Leds<144> = (Scale {
    first: 2,
    last: 253,
    board: Board::FULL,
})
.leds(
    &[
        2, 2, 5, 6, 9, 4, 16, 14, 19, 22, 28, 18, 26, 26, 31, 34, 40, 33, 37, 37, 43, 46, 52, 53,
        49, 49, 54, 57, 63, 128, 61, 61, 66, 69, 75, 76, 78, 72, 78, 81, 87, 128, 89, 84, 89, 92,
        98, 115, 101, 95, 101, 104, 110, 120, 113, 107, 113, 115, 121, 149, 130, 119, 124, 127,
        133, 135, 142, 130, 136, 139, 128, 128, 153, 142, 147, 150, 160, 166, 165, 159, 162, 158,
        155, 164, 180, 180, 180, 128, 128, 180, 191, 191, 191, 128, 191, 191, 203, 203, 203, 128,
        128, 203, 128, 218, 218, 218, 218, 224, 128, 230, 230, 230, 230, 128, 227, 241, 241, 241,
        241, 241, 192, 253, 253, 204, 215, 253, 0, 15, 30, 45, 60, 75, 90, 105, 120, 135, 150, 165,
        180, 195, 210, 225, 240, 255,
    ],
    b"01234541234501234501234501234.01234501234.012345\
      0123450123450123450123..012345012345012..5012.45\
      012..5.12345.1234.S12345S12SS4SSSSSSSSSSSSSSSSSS",
    &[
        41, 53, 43, 57, 225, 224, 0, 30, 20, 4, 29, 227, 58, 31, 26, 22, 27, 226, 59, 32, 8, 7, 6,
        44, 60, 33, 21, 9, 25, 0, 61, 34, 23, 10, 5, 44, 62, 35, 28, 11, 17, 0, 63, 36, 24, 13, 16,
        44, 64, 37, 12, 14, 54, 230, 65, 38, 18, 15, 55, 0, 66, 39, 19, 51, 56, 231, 67, 45, 47,
        52, 0, 0, 68, 46, 48, 0, 0, 0, 69, 42, 49, 40, 229, 228, 0, 73, 76, 0, 0, 80, 0, 74, 77, 0,
        82, 81, 0, 75, 78, 0, 0, 79, 0, 83, 95, 92, 89, 98, 0, 84, 96, 93, 90, 0, 0, 85, 97, 94,
        91, 99, 0, 86, 87, 0, 0, 88, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
);

/// Alloy Origins 60.
pub const ORIGINS_60: Leds<80> = scale(SIXTY).leds(
    &[
        128, 0, 19, 37, 55, 73, 92, 111, 129, 147, 166, 184, 202, 220, 128, 248, 4, 27, 46, 64, 83,
        101, 120, 139, 157, 175, 193, 212, 230, 253, 7, 32, 50, 69, 87, 106, 124, 143, 162, 180,
        197, 216, 235, 246, 11, 23, 42, 60, 78, 97, 115, 134, 152, 170, 188, 207, 128, 241, 2, 25,
        48, 80, 117, 155, 186, 209, 232, 128, 128, 128, 255, 128, 128, 128, 128, 128, 128, 128,
        128, 128,
    ],
    b".0000000000000.011111111111111222222222222223333\
      33333333.3444444444...4.........",
    &[
        0, 41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 0, 42, 43, 20, 26, 8, 21, 23, 28,
        24, 12, 18, 19, 47, 48, 49, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 40, 225, 0, 29,
        27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229, 224, 227, 226, 44, 44, 44, 230, 0, 228, 0, 0, 0,
        240, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
);

/// Alloy Origins 65.
pub const ORIGINS_65: Leds<80> = scale(SIXTY_FIVE).leds(
    &[
        128, 0, 17, 34, 51, 68, 85, 102, 119, 136, 153, 170, 187, 204, 128, 230, 4, 26, 42, 60, 76,
        94, 111, 128, 145, 162, 179, 196, 213, 234, 6, 30, 47, 64, 81, 98, 115, 132, 149, 166, 183,
        200, 128, 228, 11, 21, 39, 56, 72, 90, 106, 124, 141, 158, 174, 192, 128, 215, 2, 23, 45,
        74, 109, 145, 172, 128, 128, 128, 193, 255, 255, 255, 255, 238, 221, 238, 255, 128, 128,
        128,
    ],
    b".0000000000000.011111111111111222222222222.23333\
      33333333.34444444...401233444...",
    &[
        0, 41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 0, 42, 43, 20, 26, 8, 21, 23, 28,
        24, 12, 18, 19, 47, 48, 49, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 40, 225, 0, 29,
        27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229, 224, 227, 226, 44, 44, 44, 230, 0, 0, 0, 240, 74,
        76, 75, 78, 82, 80, 81, 79, 0, 0, 0,
    ],
);

/// Alloy Origins Core.
pub const ORIGINS_CORE: Leds<128> = scale(Board::TENKEYLESS).leds(
    &[
        0, 29, 45, 59, 73, 96, 128, 128, 110, 124, 0, 15, 29, 44, 128, 128, 59, 73, 88, 103, 117,
        4, 128, 128, 22, 37, 52, 66, 80, 95, 128, 128, 110, 5, 26, 41, 55, 69, 128, 128, 84, 99,
        113, 9, 19, 33, 128, 128, 48, 62, 76, 91, 106, 2, 128, 128, 21, 39, 58, 94, 129, 145, 128,
        128, 140, 161, 175, 190, 205, 225, 128, 128, 240, 255, 132, 147, 161, 176, 128, 128, 198,
        225, 240, 255, 125, 140, 128, 128, 154, 169, 183, 201, 225, 240, 128, 128, 255, 128, 143,
        158, 173, 187, 128, 128, 196, 121, 136, 150, 165, 181, 128, 128, 193, 240, 149, 167, 184,
        202, 128, 128, 225, 240, 255, 191, 128, 128, 128, 128,
    ],
    b"000000..001111..111112..222222..233333..333444..\
      444445..555555..000000..001111..111122..222222..\
      233333..344444..445555..5555....",
    &[
        41, 58, 59, 60, 61, 62, 0, 0, 63, 64, 53, 30, 31, 32, 0, 0, 33, 34, 35, 36, 37, 43, 0, 0,
        20, 26, 8, 21, 23, 28, 0, 0, 24, 57, 4, 22, 7, 9, 0, 0, 10, 11, 13, 225, 0, 29, 0, 0, 27,
        6, 25, 5, 17, 224, 0, 0, 227, 226, 44, 44, 44, 0, 0, 0, 65, 66, 67, 68, 69, 0, 0, 0, 0, 0,
        38, 39, 45, 46, 0, 0, 42, 73, 74, 75, 12, 18, 0, 0, 19, 47, 48, 49, 76, 77, 0, 0, 78, 14,
        15, 51, 52, 0, 0, 0, 40, 16, 54, 55, 56, 0, 0, 0, 229, 82, 230, 240, 0, 228, 0, 0, 80, 81,
        79, 0, 0, 0, 0, 0,
    ],
);

/// Alloy Rise.
pub const RISE: Leds<130> = (Scale {
    first: 35,
    last: 225,
    board: Board::FULL,
})
.leds(
    &[
        35, 52, 61, 70, 79, 92, 100, 109, 118, 132, 140, 149, 158, 170, 179, 187, 199, 208, 216,
        35, 44, 53, 62, 70, 79, 88, 97, 105, 114, 123, 132, 140, 149, 154, 170, 179, 187, 199, 208,
        216, 225, 38, 48, 57, 66, 75, 83, 92, 101, 110, 118, 127, 136, 145, 156, 170, 178, 187,
        199, 208, 216, 225, 38, 50, 59, 68, 76, 85, 94, 103, 111, 120, 129, 138, 146, 152, 199,
        208, 216, 40, 46, 54, 63, 72, 81, 89, 98, 107, 116, 124, 133, 142, 150, 178, 199, 208, 216,
        225, 36, 47, 58, 68, 0, 91, 0, 115, 124, 125, 135, 146, 157, 170, 179, 187, 203, 216, 8,
        253, 8, 253, 8, 253, 8, 253, 8, 253, 8, 253, 7, 255,
    ],
    b"000000000000000000011111111111111111111112222222\
      222222222222223333333333333333344444444444444444\
      445555.5.55555555555aabbccddeeffgg",
    &[
        41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 0, 0, 0, 0, 0, 0, 53, 30, 31, 32, 33,
        34, 35, 36, 37, 38, 39, 45, 46, 0, 42, 73, 74, 75, 83, 84, 85, 86, 43, 20, 26, 8, 21, 23,
        28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87, 57, 4, 22, 7, 9, 10, 11, 13,
        14, 15, 51, 52, 0, 40, 92, 93, 94, 225, 0, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229,
        82, 89, 90, 91, 88, 224, 227, 226, 44, 0, 44, 0, 44, 230, 230, 0, 0, 228, 80, 81, 79, 98,
        99, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
);

/// Alloy Rise 75, także bezprzewodowa. Źródła nie opisują prawej kolumny
/// i klawisza Fn, więc te diody nie mają kodu.
pub const RISE_75: Leds<103> = (Scale {
    first: 45,
    last: 217,
    board: SEVENTY_FIVE,
})
.leds(
    &[
        45, 59, 71, 82, 93, 107, 119, 130, 141, 155, 167, 178, 189, 203, 45, 57, 68, 79, 91, 102,
        113, 124, 136, 147, 158, 170, 181, 192, 198, 217, 48, 62, 74, 85, 96, 108, 119, 130, 142,
        153, 164, 175, 187, 201, 217, 50, 65, 76, 88, 99, 110, 122, 133, 144, 156, 167, 178, 189,
        196, 217, 52, 59, 71, 82, 93, 105, 116, 127, 139, 150, 161, 172, 181, 188, 203, 47, 61, 75,
        88, 0, 117, 0, 147, 159, 160, 174, 192, 203, 215, 11, 252, 11, 252, 11, 252, 11, 252, 11,
        252, 11, 252, 8, 255,
    ],
    b"000000000000001111111111111111222222222222222333\
      3333333333334444444444444445555.5.5555555aabbccd\
      deeffgg",
    &[
        41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 0, 53, 30, 31, 32, 33, 34, 35, 36, 37,
        38, 39, 45, 46, 0, 42, 0, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 0, 57, 4,
        22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 40, 0, 225, 0, 29, 27, 6, 25, 5, 17, 16, 54, 55,
        56, 0, 229, 82, 224, 227, 226, 44, 0, 44, 0, 44, 230, 230, 0, 80, 81, 79, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0,
    ],
);

/// Origins 2 65. Kolejność diod z OpenRGB, położenie z szerokości klawiszy.
pub const ORIGINS_2_65: Leds<74> = scale(SIXTY_FIVE).leds(
    &[
        0, 17, 34, 51, 68, 85, 102, 119, 136, 153, 170, 187, 204, 230, 255, 4, 26, 42, 60, 76, 94,
        110, 128, 144, 162, 178, 196, 212, 234, 255, 6, 30, 47, 64, 81, 98, 115, 132, 149, 166,
        183, 200, 217, 236, 255, 2, 38, 55, 72, 89, 106, 123, 140, 157, 174, 191, 215, 238, 128,
        255, 2, 21, 25, 48, 128, 77, 116, 155, 128, 182, 200, 219, 237, 255,
    ],
    b"000000000000000111111111111111222222222222222333\
      3333333333.34344.444.44444",
    &[
        41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 76, 43, 20, 26, 8, 21, 23, 28, 24,
        12, 18, 19, 47, 48, 0, 74, 57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 40, 75, 225, 29,
        27, 6, 25, 5, 17, 16, 54, 55, 56, 229, 82, 0, 78, 224, 0, 227, 226, 0, 44, 44, 44, 0, 230,
        240, 80, 81, 79,
    ],
);

/// Alloy Elite RGB, klawisze.
pub const ELITE: Leds<170> = scale(Board::FULL).leds(
    &[
        0, 0, 3, 4, 7, 2, 166, 142, 130, 106, 112, 115, 109, 149, 128, 181, 24, 12, 18, 20, 15, 16,
        181, 128, 142, 118, 124, 127, 121, 128, 158, 192, 35, 23, 29, 32, 26, 31, 192, 160, 154,
        130, 136, 139, 133, 128, 128, 204, 47, 35, 41, 44, 38, 128, 204, 181, 128, 219, 128, 128,
        219, 243, 128, 128, 59, 47, 53, 56, 50, 75, 181, 192, 128, 231, 128, 128, 231, 219, 128,
        128, 77, 59, 65, 68, 62, 128, 192, 204, 128, 243, 128, 128, 243, 231, 128, 128, 89, 70, 76,
        80, 74, 128, 204, 155, 128, 128, 128, 128, 255, 243, 128, 128, 101, 83, 89, 91, 86, 120,
        148, 164, 128, 219, 128, 128, 255, 225, 128, 128, 112, 95, 101, 104, 97, 134, 163, 192,
        128, 231, 128, 128, 255, 243, 128, 128, 0, 15, 30, 45, 60, 75, 90, 105, 120, 135, 150, 165,
        180, 195, 210, 225, 240, 255, 128, 128, 128, 128, 227, 204, 192, 215,
    ],
    b"01234501012345.50123450.01234.350123450101234..501234.02.2..13..\
      01234512.2..14..01234.12.2..14..01234.14....14..01234525.3..25..\
      01234524.3..45..SSSSSSSSSSSSSSSSSS....SSSS",
    &[
        41, 53, 43, 57, 225, 224, 69, 46, 66, 38, 18, 15, 54, 0, 0, 80, 58, 30, 20, 4, 0, 227, 0,
        0, 67, 39, 19, 51, 55, 0, 40, 81, 59, 31, 26, 22, 29, 226, 0, 42, 68, 45, 47, 52, 56, 0, 0,
        79, 60, 32, 8, 7, 27, 0, 0, 76, 0, 95, 0, 0, 83, 94, 0, 0, 61, 33, 21, 9, 6, 44, 73, 77, 0,
        96, 0, 0, 84, 89, 0, 0, 62, 34, 23, 10, 25, 0, 74, 78, 0, 97, 0, 0, 85, 90, 0, 0, 63, 35,
        28, 11, 5, 0, 75, 229, 0, 0, 0, 0, 86, 91, 0, 0, 64, 36, 24, 13, 17, 230, 48, 228, 0, 92,
        0, 0, 87, 98, 0, 0, 65, 37, 12, 14, 16, 231, 49, 82, 0, 93, 0, 0, 88, 99, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
);

/// Alloy FPS RGB.
pub const FPS: Leds<144> = scale(Board::FULL).leds(
    &[
        0, 0, 3, 4, 7, 2, 164, 141, 129, 106, 112, 114, 109, 148, 128, 180, 24, 12, 18, 20, 15, 16,
        180, 128, 141, 117, 123, 126, 121, 128, 157, 192, 35, 23, 29, 32, 26, 31, 192, 158, 153,
        129, 135, 138, 132, 128, 128, 204, 47, 35, 41, 44, 38, 128, 204, 180, 128, 220, 128, 128,
        220, 243, 128, 128, 59, 47, 53, 56, 50, 75, 180, 192, 128, 231, 128, 128, 231, 220, 128,
        128, 77, 59, 65, 68, 62, 128, 192, 204, 128, 243, 128, 128, 243, 232, 128, 128, 88, 71, 77,
        80, 74, 128, 204, 154, 128, 128, 128, 128, 255, 243, 128, 128, 100, 82, 88, 91, 85, 119,
        147, 163, 128, 220, 128, 128, 255, 226, 128, 128, 112, 94, 100, 103, 97, 134, 162, 192,
        128, 232, 128, 128, 255, 243, 128, 128,
    ],
    b"01234501012345.50123450.01234.350123450101234..501234.02.2..13..\
      01234512.2..14..01234.12.2..14..01234.14....14..01234525.3..25..\
      01234524.3..45..",
    &[
        41, 53, 43, 57, 225, 224, 69, 46, 66, 38, 18, 15, 54, 0, 0, 80, 58, 30, 20, 4, 0, 227, 0,
        0, 67, 39, 19, 51, 55, 0, 40, 81, 59, 31, 26, 22, 29, 226, 0, 42, 68, 45, 47, 52, 56, 0, 0,
        79, 60, 32, 8, 7, 27, 0, 0, 76, 0, 95, 0, 0, 83, 94, 0, 0, 61, 33, 21, 9, 6, 44, 73, 77, 0,
        96, 0, 0, 84, 89, 0, 0, 62, 34, 23, 10, 25, 0, 74, 78, 0, 97, 0, 0, 85, 90, 0, 0, 63, 35,
        28, 11, 5, 0, 75, 229, 0, 0, 0, 0, 86, 91, 0, 0, 64, 36, 24, 13, 17, 230, 48, 228, 0, 92,
        0, 0, 87, 98, 0, 0, 65, 37, 12, 14, 16, 231, 49, 82, 0, 93, 0, 0, 88, 99, 0, 0,
    ],
);

/// Alloy Elite RGB, pasek i klawisze multimedialne: miejsca składowych
/// czerwonej, zielonej i niebieskiej w raporcie.
pub const ELITE_BAR: [[u8; 3]; 26] = [
    [0, 33, 49],
    [64, 32, 48],
    [128, 112, 96],
    [1, 17, 50],
    [129, 113, 97],
    [2, 18, 34],
    [130, 114, 98],
    [3, 19, 35],
    [131, 115, 99],
    [4, 20, 36],
    [132, 116, 100],
    [5, 21, 37],
    [133, 117, 101],
    [6, 22, 38],
    [135, 102, 86],
    [134, 118, 85],
    [7, 23, 39],
    [71, 103, 87],
    [8, 41, 57],
    [72, 40, 56],
    [136, 120, 96],
    [9, 25, 58],
    [10, 26, 42],
    [11, 27, 43],
    [138, 122, 106],
    [139, 123, 107],
];

/// Eve 1800: dziesięć stref od lewej do prawej.
pub const EVE_1800: Leds<10> = across();

/// Równe strefy od lewej do prawej.
pub const fn across<const N: usize>() -> Leds<N> {
    let mut leds = [None; N];
    let mut led = 0;
    while led < N {
        leds[led] = Some(Spot::new((led as f32 + 0.5) / N as f32, 0.5));
        led += 1;
    }
    leds
}

/// Diody w osi urządzenia: 0 to przód albo góra, 255 tył albo dół.
pub const fn along<const N: usize>(places: [u8; N]) -> Leds<N> {
    let mut leds = [None; N];
    let mut led = 0;
    while led < N {
        leds[led] = Some(Spot::new(0.5, places[led] as f32 / 255.0));
        led += 1;
    }
    leds
}

/// QuadCast 2 S. Taśma biegnie wężykiem: kolumna w górę, kolumna w dół.
pub const QUADCAST_2_S: Leds<108> = {
    const COLUMNS: usize = 12;
    const ROWS: usize = 9;
    let mut leds = [None; COLUMNS * ROWS];
    let mut led = 0;
    while led < leds.len() {
        let (column, along) = (led / ROWS, led % ROWS);
        let row = if column.is_multiple_of(2) {
            ROWS - 1 - along
        } else {
            along
        };
        leds[led] = Some(Spot::new(
            (column as f32 + 0.5) / COLUMNS as f32,
            (row as f32 + 0.5) / ROWS as f32,
        ));
        led += 1;
    }
    leds
};

/// Miejsce na obwodzie, zgodnie z ruchem wskazówek od lewego górnego rogu.
const fn edge(along: f32) -> Spot {
    let side = (along % 1.0) * 4.0;
    if side < 1.0 {
        Spot::new(side, 0.0)
    } else if side < 2.0 {
        Spot::new(1.0, side - 1.0)
    } else if side < 3.0 {
        Spot::new(3.0 - side, 1.0)
    } else {
        Spot::new(0.0, 4.0 - side)
    }
}

const fn around<const LEDS: usize>(start: f32) -> Leds<LEDS> {
    let mut leds = [None; LEDS];
    let mut led = 0;
    while led < LEDS {
        leds[led] = Some(edge(start + led as f32 / LEDS as f32));
        led += 1;
    }
    leds
}

/// Pulsefire Surge: 32 diody dookoła, od przodu, a na końcu logo.
pub const SURGE: Leds<33> = {
    let ring: Leds<32> = around(0.125);
    let mut leds = [Some(LOGO); 33];
    let mut led = 0;
    while led < ring.len() {
        leds[led] = ring[led];
        led += 1;
    }
    leds
};

/// FURY Ultra: listwa dookoła podkładki. Źródła nie podają, gdzie się zaczyna.
pub const FURY_ULTRA: Leds<20> = around(0.0);

/// Stacja Cloud Alpha 2: pierścień od dołu, zgodnie z ruchem wskazówek.
pub const DOCK: Leds<21> = around(0.625);

pub const WHEEL: Spot = Spot::new(0.5, 0.15).named(LightZone::Wheel);
pub const LOGO: Spot = Spot::new(0.5, 0.75).named(LightZone::Logo);
pub const TOP: Spot = Spot::new(0.5, 0.25).named(LightZone::Top);
pub const BOTTOM: Spot = Spot::new(0.5, 0.75).named(LightZone::Bottom);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Kind;
    use crate::models::MODELS;
    use crate::protocol::named;
    use ngine_core::config::{Effect, Lighting, Rgb};
    use ngine_core::keys::{KEYS, Key};
    use ngine_core::layout::Element;
    use ngine_core::lights::{Look, Shape, paint};
    use ngine_core::moment::{Input, Moment};

    /// Numery diod górnego i dolnego rzędu z mapy w NGENUITY (liczone od 1).
    #[test]
    fn quadcast_2_s_rows_follow_the_strip() {
        let height = |led: usize| QUADCAST_2_S[led - 1].unwrap().y;
        for led in [27, 28, 45, 46, 63, 64, 81, 82, 99, 100, 9, 10] {
            assert!(height(led) < 0.1, "{led}");
        }
        for led in [19, 36, 37, 54, 55, 72, 73, 90, 91, 108, 1, 18] {
            assert!(height(led) > 0.9, "{led}");
        }
    }

    /// Miejsca w raporcie, które rozświetla naciśnięty klawisz.
    fn lit(board: Board, leds: &[Option<Spot>], name: &str) -> Vec<usize> {
        let mut moment = Moment::default();
        let input = Input {
            down: |key: &Key| key.name == name,
            click: false,
            spectrum: vec![],
            cooling: 0.4,
        };
        moment.step(0.01, input);
        let look = Look {
            lighting: Lighting {
                effect: Effect::Reactive,
                color: Rgb::default(),
                accent: Rgb(0, 0, 200),
                ..Default::default()
            },
            ..Default::default()
        };
        let shape = Shape::board(board, leds.iter().flatten().copied());
        let frame = paint(&moment, Element::Keyboard, &shape, &look).unwrap();
        let slots = (0..leds.len()).filter(|slot| leds[*slot].is_some());
        let lit = slots.zip(frame.zones).filter(|(_, color)| color.2 > 100);
        lit.map(|(slot, _)| slot).collect()
    }

    #[test]
    fn a_pressed_key_heats_the_led_under_it_on_every_layout() {
        type Keys = &'static [(&'static str, usize)];
        const COLUMNS_OF_SIX: Keys = &[
            ("Esc", 0),
            ("F1", 12),
            ("F12", 78),
            ("`", 1),
            ("Backspace", 79),
            ("Q", 8),
            ("Z", 10),
            ("↑", 94),
            ("←", 89),
            ("↓", 95),
            ("→", 101),
        ];
        const PAIRS_OF_EIGHT: Keys = &[
            ("Esc", 0),
            ("F1", 16),
            ("F12", 6),
            ("`", 1),
            ("Backspace", 39),
            ("Q", 18),
            ("Z", 36),
            ("End", 71),
            ("↑", 135),
            ("←", 15),
            ("↓", 31),
            ("→", 47),
        ];
        let layouts: [(&str, Keys); 10] = [
            ("Alloy Origins", COLUMNS_OF_SIX),
            ("Alloy Elite 2", COLUMNS_OF_SIX),
            ("Alloy FPS RGB", PAIRS_OF_EIGHT),
            ("Alloy Elite RGB", PAIRS_OF_EIGHT),
            (
                "Alloy Origins Core",
                &[
                    ("Esc", 0),
                    ("F1", 1),
                    ("F12", 68),
                    ("`", 10),
                    ("Backspace", 80),
                    ("Q", 24),
                    ("K", 97),
                    ("↑", 113),
                    ("←", 120),
                    ("↓", 121),
                    ("→", 122),
                ],
            ),
            (
                "Alloy Rise",
                &[
                    ("Esc", 0),
                    ("F1", 1),
                    ("F12", 12),
                    ("`", 19),
                    ("Backspace", 33),
                    ("Q", 42),
                    ("Z", 81),
                    ("↑", 93),
                    ("←", 111),
                    ("↓", 112),
                    ("→", 113),
                ],
            ),
            (
                "Alloy Rise 75",
                &[
                    ("Esc", 0),
                    ("F1", 1),
                    ("F5", 5),
                    ("F12", 12),
                    ("`", 14),
                    ("Backspace", 28),
                    ("Q", 31),
                    ("Z", 62),
                    ("↑", 74),
                    ("←", 86),
                    ("↓", 87),
                    ("→", 88),
                ],
            ),
            // Bez rzędu F klawisz Esc zajmuje miejsce znaku `.
            (
                "Alloy Origins 60",
                &[("Esc", 1), ("Backspace", 15), ("Q", 17), ("Z", 46)],
            ),
            (
                "Alloy Origins 65",
                &[
                    ("Esc", 1),
                    ("Backspace", 15),
                    ("Q", 17),
                    ("Z", 46),
                    ("↑", 73),
                    ("←", 74),
                    ("↓", 75),
                    ("→", 76),
                ],
            ),
            (
                "Origins 2 65",
                &[
                    ("Esc", 0),
                    ("Backspace", 13),
                    ("Q", 16),
                    ("Z", 46),
                    ("↑", 57),
                    ("←", 71),
                    ("↓", 72),
                    ("→", 73),
                ],
            ),
        ];
        for (model, keys) in layouts {
            let lights = named(model).lights.as_ref().unwrap();
            for (name, slot) in keys {
                let found = lit(lights.board.unwrap(), lights.leds, name);
                assert_eq!(found, [*slot], "{model} {name}");
            }
        }
    }

    #[test]
    fn a_key_the_keyboard_lacks_lights_nothing() {
        let lights = named("Alloy Origins 60").lights.as_ref().unwrap();
        for name in ["↑", "F1", "Num 7"] {
            assert!(lit(SIXTY, lights.leds, name).is_empty(), "{name}");
        }
    }

    /// Kody i położenia pochodzą z różnych źródeł, więc sprawdzają się nawzajem.
    #[test]
    fn key_codes_agree_with_the_position_of_every_led() {
        for model in MODELS.iter().filter(|m| m.kind == Kind::Keyboard) {
            let Some(lights) = &model.lights else {
                continue;
            };
            let board = lights.board.unwrap();
            let compact = board.columns < Board::TENKEYLESS.columns;
            for spot in lights.spots() {
                let Some(key) = KEYS.iter().find(|key| Some(key.hid) == spot.key) else {
                    assert_eq!(spot.key, None, "{}", model.name);
                    continue;
                };
                // Małe klawiatury inaczej układają brzegi i rząd F, a Fn stoi
                // w Origins w miejscu prawego klawisza Windows.
                let edge = compact && (key.x > 12.5 || matches!(key.row, 0 | 5));
                if edge || key.hid == 240 {
                    continue;
                }
                let (x, row) = board.grid((spot.x, spot.y));
                let place = format!("{} {} {x} {row}", model.name, key.name);
                assert!((row - f32::from(key.row)).abs() < 0.1, "{place}");
                assert!((x - key.x).abs() < key.width / 2.0 + 0.2, "{place}");
            }
        }
    }

    #[test]
    fn every_lit_keyboard_has_a_size() {
        for model in MODELS {
            let sized = model.lights.as_ref().is_some_and(|l| l.board.is_some());
            let lit = model.kind == Kind::Keyboard && model.lights.is_some();
            assert_eq!(sized, lit, "{}", model.name);
        }
    }

    #[test]
    fn every_position_fits_on_the_device() {
        for led in ORIGINS
            .iter()
            .chain(&ELITE)
            .chain(&ELITE_2)
            .chain(&FPS)
            .chain(&ORIGINS_60)
            .chain(&ORIGINS_65)
            .chain(&ORIGINS_CORE)
            .chain(&ORIGINS_2_65)
            .chain(&RISE)
            .chain(&RISE_75)
            .chain(&SURGE)
            .chain(&FURY_ULTRA)
            .chain(&DOCK)
            .flatten()
        {
            assert!((0.0..=1.0).contains(&led.x) && (0.0..=1.0).contains(&led.y));
        }
    }
}
