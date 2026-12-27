//! Podświetlenie klawiatur Vulcan, Pyro, Magma i Ryos MK FX. Kolor każdej
//! diody trafia do jednej ramki, pociętej na paczki po 64 bajty.

use std::time::Duration;

use ngine_core::{
    config::Rgb,
    device::Error,
    keys::KEYS,
    lights::{Board as Size, Shape, Spot},
    live::Frame,
    protocols::reports::{Place, Port},
};

use super::{
    lights::{Leds, Picture},
    settings::checksum,
};

/// Kod klawisza z rysunku i numer diody.
type Led = (u8, u8);

enum Look {
    Keys {
        full: bool,
    },
    /// Obudowa bez rzędu F i bloku numerycznego.
    Small,
    /// Pięć stref od lewej do prawej.
    Fifths,
}

enum Wire {
    /// Jeden nagłówek na całą ramkę.
    Whole,
    /// Nagłówek w każdej paczce, a w pierwszej także długość ramki.
    Numbered {
        size: u16,
        /// Nowsze wersje zapisują długość od starszego bajtu.
        swaps: bool,
    },
}

pub struct Board {
    look: Look,
    leds: &'static [Led],
    /// Tyle diod ma najpierw czerwień, potem zieleń i błękit.
    block: usize,
    wire: Wire,
}

const PACKET: usize = 64;

const OLD_CONTROL: Place = Place {
    interface: Some(1),
    usages: &[(0x000b, None)],
};
const OLD_STREAM: Place = Place {
    interface: Some(3),
    usages: &[(0x0001, Some(0))],
};
const NEW_CONTROL: Place = Place {
    interface: Some(1),
    usages: &[(0xff01, None)],
};
const NEW_STREAM: Place = Place {
    interface: Some(3),
    usages: &[(0xff00, None)],
};

const fn old(board: &'static Board) -> Leds {
    Leds {
        control: OLD_CONTROL,
        take: &[0x15, 0x00, 0x01],
        give_back: &[0x15, 0x00, 0x00],
        picture: Picture::Board(OLD_STREAM, board),
    }
}

const fn new(control: Place, stream: Place, board: &'static Board) -> Leds {
    Leds {
        control,
        take: &[0x0e, 0x05, 0x01, 0x00, 0x00],
        give_back: &[0x0e, 0x05, 0x00, 0x00, 0x00],
        picture: Picture::Board(stream, board),
    }
}

const fn numbered(size: u16) -> Wire {
    Wire::Numbered { size, swaps: true }
}

pub static VULCAN: Leds = old(&Board {
    look: Look::Keys { full: true },
    leds: &VULCAN_LEDS,
    block: 12,
    wire: Wire::Whole,
});
pub static VULCAN_TKL: Leds = old(&Board {
    look: Look::Keys { full: false },
    leds: &TKL_LEDS,
    block: 12,
    wire: Wire::Whole,
});
pub static VULCAN_PRO: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Keys { full: true },
        leds: &PRO_LEDS,
        block: 12,
        wire: numbered(384),
    },
);
pub static VULCAN_TKL_PRO: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Keys { full: false },
        leds: &TKL_LEDS,
        block: 12,
        wire: numbered(384),
    },
);
pub static PYRO: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Keys { full: true },
        leds: &PRO_LEDS,
        block: 1,
        wire: numbered(378),
    },
);
pub static VULCAN_II: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Keys { full: true },
        leds: &SECOND_LEDS,
        block: 1,
        wire: numbered(396),
    },
);
pub static VULCAN_II_MAX: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Keys { full: true },
        leds: &MAX_LEDS,
        block: 1,
        wire: numbered(567),
    },
);
pub static VULCAN_II_MINI: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Small,
        leds: &MINI_LEDS,
        block: 1,
        wire: Wire::Numbered {
            size: 345,
            swaps: false,
        },
    },
);
pub static VULCAN_II_TKL_PRO: Leds = new(
    Place {
        interface: Some(1),
        usages: &[(0x0001, None)],
    },
    Place {
        interface: Some(4),
        usages: &[(0xff00, None)],
    },
    &Board {
        look: Look::Keys { full: false },
        leds: &TKL_II_LEDS,
        // Wszystkie czerwienie, potem zielenie i błękity.
        block: 91,
        wire: numbered(320),
    },
);
pub static MAGMA: Leds = new(
    NEW_CONTROL,
    NEW_STREAM,
    &Board {
        look: Look::Fifths,
        leds: &[(0, 0), (0, 1), (0, 2), (0, 3), (0, 4)],
        block: 5,
        wire: numbered(64),
    },
);

/// Klawisze Vulcana II Mini, które leżą gdzie indziej niż na dużej klawiaturze.
const SMALL_PLACES: [(u8, f32, u8); 13] = [
    (41, 0.5, 1),
    (76, 15.5, 1),
    (74, 15.5, 2),
    (75, 15.5, 3),
    (78, 15.5, 4),
    (229, 13.1, 4),
    (82, 14.5, 4),
    (230, 10.5, 5),
    (240, 11.5, 5),
    (228, 12.5, 5),
    (80, 13.5, 5),
    (81, 14.5, 5),
    (79, 15.5, 5),
];

const SMALL: Size = Size {
    columns: 16.,
    first_row: 1,
};

fn small_spot(hid: u8) -> Spot {
    let moved = SMALL_PLACES.iter().find(|(key, ..)| *key == hid);
    let (x, row) = match moved {
        Some(&(_, x, row)) => (x, row),
        None => KEYS
            .iter()
            .find(|key| key.hid == hid)
            .map_or((0., 1), |key| (key.x, key.row)),
    };
    let y = f32::from(row - SMALL.first_row) / f32::from(5 - SMALL.first_row);
    Spot::new(x / SMALL.columns, y).under(hid)
}

impl Board {
    pub fn shape(&self) -> Shape {
        match self.look {
            Look::Keys { full } => Shape::Keys { full },
            Look::Small => Shape::board(SMALL, self.leds.iter().map(|(hid, _)| small_spot(*hid))),
            Look::Fifths => {
                let spots = (0..5).map(|n| Spot::new((n as f32 + 0.5) / 5., 0.5));
                Shape::board(Size::FULL, spots)
            }
        }
    }

    /// Bajt z wersją, np. 116 oznacza 1.16. Bez niego nie wiadomo, jak zapisać
    /// długość ramki.
    pub fn firmware(&self, port: &mut dyn Port) -> Result<u8, Error> {
        const INFO: u8 = 0x09;
        const LENGTH: usize = 9;
        let Wire::Numbered { swaps: true, .. } = self.wire else {
            return Ok(0);
        };
        let info = port.feature(INFO, LENGTH)?;
        port.pause(Duration::from_millis(1));
        match info[..] {
            [INFO, _, version, ..] => Ok(version),
            _ => Err(Error::UnexpectedReply),
        }
    }

    fn colour(&self, frame: &Frame, number: usize, hid: u8) -> Rgb {
        let found = match self.look {
            Look::Keys { .. } => frame.key(hid),
            Look::Small | Look::Fifths => frame.zones.get(number).copied(),
        };
        found.unwrap_or_default()
    }

    /// Paczki razem z zerem na początku, czyli z numerem raportu.
    pub fn packets(&self, frame: &Frame, firmware: u8) -> Vec<[u8; 1 + PACKET]> {
        let (count, first, rest) = match self.wire {
            Wire::Whole => (7, vec![0xa1, 0x01, 0x01, 0xb4], 0),
            Wire::Numbered { size, swaps } => {
                let mut head = vec![0xa1, 1];
                // Tak sprawdza to OpenRGB: starsza część osobno i młodsza osobno.
                let big = swaps && firmware / 100 >= 1 && firmware % 100 >= 16;
                match u8::try_from(size) {
                    Ok(size) => head.push(size),
                    Err(_) if big => head.extend(size.to_be_bytes()),
                    Err(_) => head.extend(size.to_le_bytes()),
                }
                let length = head.len();
                (usize::from(size).div_ceil(PACKET), head, length)
            }
        };
        let mut packets = vec![[0; 1 + PACKET]; count];
        packets[0][1..=first.len()].copy_from_slice(&first);
        if rest > 0 {
            for (packet, number) in packets.iter_mut().zip(1..) {
                packet[1..3].copy_from_slice(&[0xa1, number]);
            }
        }
        let place = |at: usize| match self.wire {
            Wire::Whole => ((at + first.len()) / PACKET, (at + first.len()) % PACKET),
            Wire::Numbered { .. } => {
                let room = PACKET - rest;
                (at / room, rest + at % room)
            }
        };
        for (number, &(hid, led)) in self.leds.iter().enumerate() {
            let led = usize::from(led);
            let Rgb(r, g, b) = self.colour(frame, number, hid);
            let start = led / self.block * 3 * self.block + led % self.block;
            for (channel, value) in [r, g, b].into_iter().enumerate() {
                let (packet, byte) = place(start + channel * self.block);
                packets[packet][1 + byte] = value;
            }
        }
        packets
    }
}

// Tabele diod. Klawisze, których nie ma na wspólnym rysunku, biorą kolor
// sąsiednich, a dodatkowe diody kolor klawisza, pod którym leżą.

#[rustfmt::skip]
const VULCAN_LEDS: [Led; 106] = [
    (41, 0), (53, 1), (43, 2), (57, 3), (225, 4), (224, 5), (30, 6), (20, 7), (4, 8), (225, 9),
    (227, 10), (58, 11), (31, 12), (26, 13), (22, 14), (29, 15), (226, 16), (59, 17), (32, 18),
    (8, 19), (7, 20), (27, 21), (60, 23), (33, 24), (21, 25), (9, 26), (6, 27), (61, 28),
    (34, 29), (23, 30), (10, 31), (25, 32), (35, 33), (28, 34), (11, 35), (5, 36), (44, 37),
    (62, 48), (36, 49), (24, 50), (13, 51), (17, 52), (63, 53), (37, 54), (12, 55), (14, 56),
    (16, 57), (64, 59), (38, 60), (18, 61), (15, 62), (54, 63), (65, 65), (39, 66), (19, 67),
    (51, 68), (55, 69), (230, 70), (45, 72), (47, 73), (52, 74), (56, 75), (240, 76), (66, 78),
    (46, 79), (48, 80), (49, 81), (229, 82), (231, 83), (67, 84), (68, 85), (69, 86), (42, 87),
    (40, 88), (228, 89), (40, 96), (73, 99), (73, 100), (76, 101), (80, 102), (74, 103),
    (74, 104), (77, 105), (82, 106), (81, 107), (75, 108), (75, 109), (78, 110), (79, 111),
    (83, 113), (95, 114), (92, 115), (89, 116), (98, 117), (84, 119), (96, 120), (93, 121),
    (90, 122), (85, 124), (97, 125), (94, 126), (91, 127), (99, 128), (86, 129), (87, 130),
    (88, 131),
];

#[rustfmt::skip]
const PRO_LEDS: [Led; 106] = [
    (225, 0), (224, 1), (41, 2), (53, 3), (43, 4), (57, 5), (225, 6), (227, 7), (30, 8), (20, 9),
    (4, 10), (29, 11), (226, 12), (58, 13), (31, 14), (26, 15), (22, 16), (27, 17), (59, 20),
    (32, 21), (8, 22), (7, 23), (6, 24), (60, 25), (33, 26), (21, 27), (9, 28), (25, 29),
    (61, 30), (34, 31), (23, 32), (10, 33), (5, 34), (44, 35), (35, 36), (28, 37), (11, 38),
    (17, 39), (62, 40), (36, 41), (24, 42), (13, 43), (16, 44), (63, 47), (37, 48), (12, 49),
    (14, 50), (54, 51), (64, 53), (38, 54), (18, 55), (15, 56), (55, 57), (230, 58), (65, 59),
    (39, 60), (19, 61), (51, 62), (56, 63), (240, 64), (66, 65), (45, 66), (47, 67), (52, 68),
    (231, 70), (67, 71), (46, 72), (48, 73), (40, 74), (229, 75), (228, 76), (68, 77), (69, 79),
    (42, 80), (49, 81), (40, 82), (73, 83), (73, 84), (76, 85), (80, 86), (74, 87), (74, 88),
    (77, 89), (82, 90), (81, 91), (75, 92), (75, 93), (78, 94), (79, 95), (83, 97), (95, 98),
    (92, 99), (89, 100), (98, 101), (84, 103), (96, 104), (93, 105), (90, 106), (85, 108),
    (97, 109), (94, 110), (91, 111), (99, 112), (86, 114), (87, 115), (88, 117),
];

#[rustfmt::skip]
const SECOND_LEDS: [Led; 109] = [
    (225, 0), (224, 1), (41, 2), (53, 3), (43, 4), (57, 5), (225, 6), (227, 7), (30, 8), (20, 9),
    (4, 10), (29, 11), (226, 12), (58, 13), (31, 14), (26, 15), (22, 16), (27, 17), (59, 20),
    (32, 21), (8, 22), (7, 23), (6, 24), (60, 25), (33, 26), (21, 27), (9, 28), (25, 29),
    (61, 30), (34, 31), (23, 32), (10, 33), (5, 34), (44, 35), (35, 36), (28, 37), (11, 38),
    (17, 39), (62, 40), (36, 41), (24, 42), (13, 43), (16, 44), (63, 47), (37, 48), (12, 49),
    (14, 50), (54, 51), (64, 53), (38, 54), (18, 55), (15, 56), (55, 57), (230, 58), (65, 59),
    (39, 60), (19, 61), (51, 62), (56, 63), (240, 64), (66, 65), (45, 66), (47, 67), (52, 68),
    (231, 70), (67, 71), (46, 72), (48, 73), (40, 74), (229, 75), (228, 76), (68, 77), (69, 79),
    (42, 80), (49, 81), (40, 82), (73, 83), (73, 84), (76, 85), (80, 86), (74, 87), (74, 88),
    (77, 89), (82, 90), (81, 91), (75, 92), (75, 93), (78, 94), (79, 95), (83, 97), (95, 98),
    (92, 99), (89, 100), (98, 101), (84, 103), (96, 104), (93, 105), (90, 106), (85, 108),
    (97, 109), (94, 110), (91, 111), (99, 112), (86, 114), (87, 115), (88, 117), (84, 118),
    (85, 120), (86, 121),
];

#[rustfmt::skip]
const MAX_LEDS: [Led; 149] = [
    (225, 0), (224, 1), (41, 2), (53, 3), (43, 4), (57, 5), (225, 6), (227, 7), (30, 8), (20, 9),
    (4, 10), (29, 11), (226, 12), (58, 13), (31, 14), (26, 15), (22, 16), (27, 17), (59, 20),
    (32, 21), (8, 22), (7, 23), (6, 24), (60, 25), (33, 26), (21, 27), (9, 28), (10, 29),
    (34, 30), (61, 31), (23, 32), (25, 33), (5, 34), (62, 35), (35, 36), (28, 37), (11, 38),
    (17, 39), (44, 40), (36, 41), (19, 42), (13, 43), (16, 44), (63, 47), (37, 48), (12, 49),
    (14, 50), (54, 51), (64, 53), (38, 54), (18, 55), (15, 56), (55, 57), (230, 58), (65, 59),
    (39, 60), (24, 61), (51, 62), (56, 63), (240, 64), (66, 65), (45, 66), (47, 67), (52, 68),
    (231, 70), (67, 71), (46, 72), (48, 73), (40, 74), (229, 75), (228, 76), (68, 77), (69, 79),
    (42, 80), (49, 81), (40, 82), (73, 83), (73, 84), (76, 85), (80, 86), (74, 87), (74, 88),
    (77, 89), (82, 90), (81, 91), (75, 92), (75, 93), (78, 94), (79, 95), (83, 96), (95, 97),
    (92, 98), (91, 99), (98, 100), (84, 101), (96, 102), (93, 103), (90, 104), (85, 105),
    (97, 106), (94, 107), (89, 108), (99, 109), (86, 110), (87, 111), (88, 113), (84, 114),
    (85, 115), (86, 116), (73, 117), (63, 118), (76, 120), (68, 122), (59, 123), (64, 124),
    (57, 125), (74, 126), (69, 128), (60, 129), (65, 130), (227, 131), (75, 132), (73, 134),
    (61, 135), (66, 136), (58, 137), (78, 138), (83, 139), (74, 140), (62, 141), (67, 142),
    (77, 144), (75, 146), (99, 147), (80, 148), (44, 149), (224, 150), (98, 153), (228, 154),
    (44, 155), (98, 159), (240, 160), (44, 161), (79, 165), (230, 166), (226, 167), (81, 171),
    (44, 172), (227, 173),
];

#[rustfmt::skip]
const TKL_LEDS: [Led; 87] = [
    (225, 0), (224, 1), (41, 2), (53, 3), (43, 4), (57, 5), (225, 6), (227, 7), (30, 8), (20, 9),
    (4, 10), (29, 11), (226, 12), (58, 13), (31, 14), (26, 15), (22, 16), (27, 17), (59, 20),
    (32, 21), (8, 22), (7, 23), (6, 24), (60, 25), (33, 26), (21, 27), (9, 28), (25, 29),
    (61, 30), (34, 31), (23, 32), (10, 33), (5, 34), (44, 35), (35, 36), (28, 37), (11, 38),
    (17, 39), (62, 40), (36, 41), (24, 42), (13, 43), (16, 44), (63, 47), (37, 48), (12, 49),
    (14, 50), (54, 51), (64, 53), (38, 54), (18, 55), (15, 56), (55, 57), (230, 58), (65, 59),
    (39, 60), (19, 61), (51, 62), (56, 63), (240, 64), (66, 65), (45, 66), (47, 67), (52, 68),
    (231, 70), (67, 71), (46, 72), (48, 73), (40, 74), (229, 75), (228, 76), (68, 77), (69, 79),
    (42, 80), (49, 81), (40, 82), (73, 84), (76, 85), (80, 86), (74, 88), (77, 89), (82, 90),
    (81, 91), (75, 92), (75, 93), (78, 94), (79, 95),
];

#[rustfmt::skip]
const TKL_II_LEDS: [Led; 85] = [
    (41, 0), (58, 1), (59, 2), (60, 3), (61, 4), (62, 5), (63, 6), (64, 7), (65, 8), (66, 9),
    (67, 10), (68, 11), (69, 12), (53, 13), (30, 14), (31, 15), (32, 16), (33, 17), (34, 18),
    (35, 19), (36, 20), (37, 21), (38, 22), (39, 23), (45, 24), (46, 25), (42, 27), (43, 28),
    (20, 29), (26, 30), (8, 31), (21, 32), (23, 33), (28, 34), (24, 35), (12, 36), (18, 37),
    (19, 38), (47, 39), (48, 40), (57, 42), (4, 43), (22, 44), (7, 45), (9, 46), (10, 47),
    (11, 48), (13, 49), (14, 50), (15, 51), (51, 52), (52, 53), (40, 54), (40, 55), (225, 56),
    (225, 57), (29, 58), (27, 59), (6, 60), (25, 61), (5, 62), (17, 63), (16, 64), (54, 65),
    (55, 66), (56, 67), (229, 69), (224, 70), (227, 71), (226, 72), (44, 74), (230, 77),
    (240, 78), (231, 79), (228, 80), (82, 81), (80, 82), (81, 83), (79, 84), (76, 85), (77, 86),
    (78, 87), (75, 88), (74, 89), (73, 90),
];

#[rustfmt::skip]
const MINI_LEDS: [Led; 68] = [
    (41, 0), (43, 1), (57, 2), (225, 3), (224, 4), (225, 5), (30, 6), (20, 7), (4, 8), (29, 9),
    (227, 10), (226, 11), (31, 12), (32, 13), (26, 14), (22, 15), (27, 16), (33, 18), (8, 19),
    (21, 20), (7, 21), (6, 23), (34, 24), (23, 25), (9, 26), (10, 27), (25, 28), (5, 29),
    (35, 30), (36, 31), (28, 32), (11, 33), (17, 34), (44, 35), (37, 36), (12, 37), (24, 38),
    (13, 39), (16, 40), (38, 42), (18, 43), (14, 45), (54, 46), (39, 48), (19, 49), (15, 50),
    (51, 51), (55, 52), (230, 53), (45, 54), (47, 55), (52, 56), (56, 57), (240, 58), (228, 59),
    (46, 60), (48, 61), (229, 64), (80, 65), (42, 66), (40, 68), (82, 70), (81, 71), (76, 72),
    (74, 73), (75, 74), (78, 75), (79, 76),
];

#[rustfmt::skip]
const RYOS_LEDS: [Led; 111] = [
    (53, 0), (41, 1), (58, 2), (60, 3), (62, 4), (64, 5), (66, 6), (67, 7), (68, 8), (73, 9),
    (83, 10), (85, 11), (53, 12), (30, 13), (59, 14), (61, 15), (63, 16), (65, 17), (39, 18),
    (46, 19), (69, 20), (74, 21), (84, 22), (86, 23), (43, 24), (31, 25), (32, 26), (33, 27),
    (35, 28), (37, 29), (45, 30), (47, 31), (75, 33), (95, 34), (97, 35), (43, 36), (20, 37),
    (8, 38), (34, 39), (36, 40), (38, 41), (18, 42), (48, 43), (42, 44), (73, 45), (96, 46),
    (87, 47), (57, 48), (26, 49), (21, 50), (23, 51), (28, 52), (12, 53), (19, 54), (52, 55),
    (49, 56), (74, 57), (92, 58), (94, 59), (57, 60), (4, 61), (7, 62), (10, 63), (24, 64),
    (14, 65), (15, 66), (40, 67), (40, 68), (75, 69), (93, 70), (225, 72), (22, 73), (9, 74),
    (11, 75), (13, 76), (16, 77), (51, 78), (56, 79), (229, 80), (76, 81), (89, 82), (91, 83),
    (225, 84), (225, 85), (27, 86), (25, 87), (17, 88), (54, 89), (55, 90), (228, 92), (77, 93),
    (90, 94), (88, 95), (224, 96), (29, 97), (6, 98), (5, 99), (231, 103), (80, 104), (78, 105),
    (98, 106), (99, 107), (224, 108), (227, 109), (226, 110), (44, 112), (230, 114), (240, 115),
    (81, 116), (82, 117), (79, 118),
];

pub static RYOS_MK_FX: Leds = Leds {
    control: Place {
        interface: Some(1),
        usages: &[(0x000b, None), (0xff00, None), (0xff01, None)],
    },
    take: &[0x13, 0x08, 0x01, 0, 0, 0, 0, 0],
    give_back: &[0x13, 0x08, 0, 0, 0, 0, 0, 0],
    picture: Picture::Ryos,
};

pub static RYOS_PRO: Leds = Leds {
    control: RYOS_MK_FX.control,
    take: RYOS_MK_FX.take,
    give_back: RYOS_MK_FX.give_back,
    picture: Picture::RyosMono(true),
};
pub static RYOS_TKL_PRO: Leds = Leds {
    picture: Picture::RyosMono(false),
    ..RYOS_PRO
};

/// Ryos Pro uses a bit for each switch in the same scan matrix as the
/// MK FX. The byte after the length is reserved by the SDK, never a slot
/// into which the operating system should save the current animation.
pub(super) fn ryos_mono(frame: &Frame, full: bool) -> [u8; 20] {
    let mut report = [0; 20];
    report[..2].copy_from_slice(&[0x18, 20]);
    for (key, slot) in RYOS_LEDS {
        let hid = match slot {
            0 | 24 | 48 | 72 | 96 => continue, // M1–M5, no standard keyboard usage
            9 => 70,
            21 => 71,
            33 => 72,
            85 => 100,
            103 => 101,
            _ => key,
        };
        if !full && matches!(hid, 83..=99) {
            continue;
        }
        let Rgb(r, g, b) = frame.key(hid).unwrap_or_default();
        if r.max(g).max(b) >= 32 {
            report[3 + slot as usize / 8] |= 1 << (slot % 8);
        }
    }
    let sum = checksum(&report[..18]);
    report[18..].copy_from_slice(&sum);
    report
}

/// Klatka Ryos MK FX. Klawisz nie dostaje dowolnego koloru, tylko numer jednego
/// z siedmiu poziomów każdej barwy, dlatego przejścia mają widoczne stopnie.
/// Miejsca bez klawisza muszą zostać czarne, bo inaczej świecą sąsiednie.
pub fn ryos(frame: &Frame) -> Vec<u8> {
    const SLOTS: usize = 120;
    /// Szerokość impulsu, od 0 do 63. Oko widzi te poziomy jako równe.
    const LEVELS: [u8; 7] = [1, 4, 10, 18, 30, 45, 63];
    /// Najwyższy prąd dla każdego poziomu, dwa poziomy w bajcie.
    const CURRENT: [u8; 4] = [0xff, 0xff, 0xff, 0x0f];
    let mut report = vec![0x18, 0xe8];
    // Zgaszony klawisz jest czarny, ale włączony. Klatka z wyłączonymi psuła
    // obraz na prawdziwej klawiaturze.
    report.extend([0xff; SLOTS / 8]);
    for channel in [|c: Rgb| c.0, |c: Rgb| c.1, |c: Rgb| c.2] {
        let mut numbers = [0; SLOTS / 2];
        for (hid, slot) in RYOS_LEDS {
            let value = channel(frame.key(hid).unwrap_or_default());
            // Zero oznacza brak barwy, a 1–7 jej poziom.
            let level = ((u16::from(value) * 7 + 127) / 255) as u8;
            let half = 4 * (slot % 2);
            numbers[usize::from(slot / 2)] |= level << half;
        }
        report.extend(numbers);
    }
    report.extend([LEVELS; 3].as_flattened());
    report.extend([CURRENT; 3].as_flattened());
    let sum = checksum(&report);
    report.extend(sum);
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::fake::Fake;
    use std::collections::HashSet;

    const BOARDS: [(&Leds, usize); 10] = [
        (&VULCAN, 7),
        (&VULCAN_TKL, 7),
        (&VULCAN_PRO, 6),
        (&VULCAN_TKL_PRO, 6),
        (&PYRO, 6),
        (&VULCAN_II, 7),
        (&VULCAN_II_MAX, 9),
        (&VULCAN_II_MINI, 6),
        (&VULCAN_II_TKL_PRO, 5),
        (&MAGMA, 1),
    ];

    fn board(leds: &'static Leds) -> &'static Board {
        match leds.picture {
            Picture::Board(_, board) => board,
            _ => panic!("to nie jest klawiatura z ramką"),
        }
    }

    /// Czerwony klawisz A na czarnej klawiaturze.
    fn only_a() -> Frame {
        Frame {
            keys: vec![(4, Rgb(10, 20, 30))],
            zones: Vec::new(),
        }
    }

    fn lit(packets: &[[u8; 65]]) -> Vec<(usize, usize, u8)> {
        let mut lit = Vec::new();
        for (number, packet) in packets.iter().enumerate() {
            for (at, &byte) in packet.iter().enumerate().skip(5) {
                if byte != 0 {
                    lit.push((number, at, byte));
                }
            }
        }
        lit
    }

    #[test]
    fn every_led_fits_in_its_frame_and_is_listed_once() {
        for (leds, count) in BOARDS {
            let board = board(leds);
            let numbers: HashSet<_> = board.leds.iter().map(|(_, led)| led).collect();
            assert_eq!(numbers.len(), board.leds.len());
            assert_eq!(board.packets(&Frame::default(), 100).len(), count);
        }
        let slots: HashSet<_> = RYOS_LEDS.iter().map(|(_, slot)| slot).collect();
        assert_eq!(slots.len(), RYOS_LEDS.len());
        assert!(slots.iter().all(|slot| **slot < 120));
    }

    #[test]
    fn every_drawn_key_has_a_led() {
        // Tych dwóch klawiszy w części modeli nie ma na obudowie.
        const MISSING: [u8; 2] = [49, 231];
        let check = |full: bool, leds: &[Led]| {
            for key in KEYS.iter().filter(|key| full || !key.is_numpad()) {
                let found = leds.iter().any(|(hid, _)| *hid == key.hid);
                assert!(found || MISSING.contains(&key.hid), "{}", key.name);
            }
            for (hid, _) in leds {
                assert!(KEYS.iter().any(|key| key.hid == *hid), "{hid}");
            }
        };
        for (leds, _) in BOARDS {
            if let Look::Keys { full } = board(leds).look {
                check(full, board(leds).leds);
            }
        }
        check(true, &RYOS_LEDS);
    }

    #[test]
    fn the_first_vulcans_get_one_header() {
        let packets = board(&VULCAN).packets(&only_a(), 0);
        assert_eq!(packets[0][..5], [0, 0xa1, 0x01, 0x01, 0xb4]);
        // Dioda 8 pierwszego bloku po dwanaście.
        assert_eq!(lit(&packets), [(0, 13, 10), (0, 25, 20), (0, 37, 30)]);
        assert!(packets[1..].iter().all(|packet| packet[1] == 0));
    }

    #[test]
    fn newer_boards_number_every_packet() {
        let packets = board(&VULCAN_II).packets(&only_a(), 100);
        assert_eq!(packets[0][..5], [0, 0xa1, 1, 0x8c, 0x01]);
        assert_eq!(packets[6][..5], [0, 0xa1, 7, 0, 0]);
        // Dioda 10, trzy bajty na diodę.
        assert_eq!(lit(&packets), [(0, 35, 10), (0, 36, 20), (0, 37, 30)]);
    }

    #[test]
    fn newer_firmware_reads_the_size_from_the_other_end() {
        let head = |leds, firmware| {
            let packet = board(leds).packets(&Frame::default(), firmware)[0];
            [packet[3], packet[4]]
        };
        assert_eq!(head(&VULCAN_PRO, 115), [0x80, 0x01]);
        assert_eq!(head(&VULCAN_PRO, 116), [0x01, 0x80]);
        assert_eq!(head(&VULCAN_II_MINI, 116), [0x59, 0x01]);
        assert_eq!(head(&MAGMA, 116), [64, 0]);
    }

    #[test]
    fn the_second_tkl_pro_sends_whole_channels() {
        let packets = board(&VULCAN_II_TKL_PRO).packets(&only_a(), 100);
        // Dioda 43, potem o 91 i 182 dalej, po 60 bajtów w paczce.
        assert_eq!(lit(&packets), [(0, 48, 10), (2, 19, 20), (3, 50, 30)]);
    }

    #[test]
    fn the_magma_has_five_zones() {
        let zones = (1..=5).map(|n| Rgb(n, 10 + n, 20 + n)).collect();
        let frame = Frame {
            keys: Vec::new(),
            zones,
        };
        let packets = board(&MAGMA).packets(&frame, 100);
        assert_eq!(packets[0][..9], [0, 0xa1, 1, 64, 1, 2, 3, 4, 5]);
        assert_eq!(packets[0][9..19], [11, 12, 13, 14, 15, 21, 22, 23, 24, 25]);
        assert_eq!(board(&MAGMA).shape().spots().len(), 5);
    }

    #[test]
    fn the_mini_lies_inside_its_case_without_overlaps() {
        let shape = board(&VULCAN_II_MINI).shape();
        let mut taken = Vec::new();
        for (spot, (hid, _)) in shape.spots().iter().zip(MINI_LEDS) {
            assert_eq!(spot.key, Some(hid));
            assert!((0. ..=1.).contains(&spot.x) && (0. ..=1.).contains(&spot.y));
            let (x, row) = shape.board_size().grid((spot.x, spot.y));
            let clash = taken.iter().any(|&(key, other, at): &(u8, f32, f32)| {
                key != hid && at == row && (other - x).abs() < 0.9
            });
            assert!(!clash, "{hid}");
            taken.push((hid, x, row));
        }
    }

    #[test]
    fn unknown_firmware_stops_the_stream() {
        let port = |info: Option<Vec<u8>>| {
            let fake = Fake::default();
            if let Some(info) = info {
                fake.0.borrow_mut().features.insert(0x09, info);
            }
            fake
        };
        let pro = board(&VULCAN_PRO);
        let info = vec![9, 9, 116, 0, 0, 0, 0, 0, 0];
        assert_eq!(pro.firmware(&mut port(Some(info))), Ok(116));
        assert!(pro.firmware(&mut port(None)).is_err());
        assert!(pro.firmware(&mut port(Some(vec![9, 9]))).is_err());
        assert_eq!(board(&VULCAN).firmware(&mut port(None)), Ok(0));
    }

    #[test]
    fn ryos_keys_take_numbered_levels() {
        let frame = Frame {
            keys: vec![(4, Rgb(255, 0, 128))],
            zones: Vec::new(),
        };
        let report = ryos(&frame);
        // Klawisz A ma miejsce 61, czyli górną połowę bajtu 30.
        let number = |channel: usize| report[17 + 60 * channel + 30];
        assert_eq!([number(0), number(1), number(2)], [0x70, 0, 0x40]);
        assert_eq!(report[197..204], [1, 4, 10, 18, 30, 45, 63]);
        // Miejsce 71 nie ma klawisza.
        let white = Frame {
            keys: KEYS
                .iter()
                .map(|key| (key.hid, Rgb(255, 255, 255)))
                .collect(),
            zones: Vec::new(),
        };
        assert_eq!(ryos(&white)[17 + 35] >> 4, 0);
    }
}
