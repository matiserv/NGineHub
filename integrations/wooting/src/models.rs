//! Modele Wooting i miejsca ich diod. Wszystkie modele dzielą jedną siatkę
//! 6 na 21 pól, a różnią się tym, które pola mają diodę i jaki to klawisz.

use ngine_core::{
    keys::KEYS,
    lights::{Board, Shape, Spot},
};

pub const ROWS: usize = 6;
pub const COLUMNS: usize = 21;

const VID: u16 = 0x31e3;
/// Pierwsze klawiatury przed aktualizacją, która zmieniła protokół i numer USB.
const OLD_VID: u16 = 0x03eb;

/// Które pola siatki są klawiszami.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Full,
    Tenkeyless,
    Eighty,
    Sixty,
    /// Trzy klawisze i listwa dookoła.
    Pad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lights {
    Board(Plan),
    None,
}

pub struct Model {
    pub(crate) vid: u16,
    pub(crate) pid: u16,
    name: &'static str,
    pub lights: Lights,
}

const fn model(pid: u16, name: &'static str, lights: Lights) -> Model {
    Model {
        vid: VID,
        pid,
        name,
        lights,
    }
}

const fn old(pid: u16, name: &'static str) -> Model {
    Model {
        vid: OLD_VID,
        pid,
        name,
        lights: Lights::Board(if pid == 0xff01 {
            Plan::Tenkeyless
        } else {
            Plan::Full
        }),
    }
}

pub const MODELS: [Model; 15] = [
    old(0xff01, "One (firmware 1.x)"),
    old(0xff02, "Two (firmware 1.x)"),
    model(0x1100, "One", Lights::Board(Plan::Tenkeyless)),
    model(0x1200, "Two", Lights::Board(Plan::Full)),
    model(0x1210, "Two Lekker Edition", Lights::Board(Plan::Full)),
    model(0x1220, "Two HE", Lights::Board(Plan::Full)),
    model(0x1230, "Two HE (ARM)", Lights::Board(Plan::Full)),
    model(0x1300, "60HE", Lights::Board(Plan::Sixty)),
    model(0x1310, "60HE (ARM)", Lights::Board(Plan::Sixty)),
    model(0x1320, "60HE+", Lights::Board(Plan::Sixty)),
    model(0x1340, "60HE v2", Lights::Board(Plan::Sixty)),
    model(0x1400, "80HE", Lights::Board(Plan::Eighty)),
    model(0x1410, "80HE+", Lights::Board(Plan::Eighty)),
    model(0x1500, "UwU", Lights::None),
    model(0x1510, "UwU RGB", Lights::Board(Plan::Pad)),
];

impl Model {
    pub fn legacy(&self) -> bool {
        self.vid == OLD_VID
    }

    /// Tryb kontrolera do gier zmienia ostatnią cyfrę numeru na 1 albo 2.
    /// Cyfra F oznacza tryb aktualizacji i takiego urządzenia nie ruszamy.
    pub fn find(vid: u16, pid: u16) -> Option<&'static Self> {
        let is_same = |model: &&Self| {
            let modes = if model.vid == VID { 0..=2 } else { 0..=0 };
            vid == model.vid
                && pid
                    .checked_sub(model.pid)
                    .is_some_and(|n| modes.contains(&n))
        };
        MODELS.iter().find(is_same)
    }

    pub fn title(&self) -> String {
        format!("Wooting {}", self.name)
    }

    pub fn shape(&self) -> Option<Shape> {
        let Lights::Board(plan) = self.lights else {
            return None;
        };
        let lamps = plan.lamps();
        let spots = lamps.iter().map(|lamp| lamp.spot);
        Some(match plan.size() {
            Some(size) => Shape::board(size, spots),
            None => Shape::zones(spots),
        })
    }
}

/// Dioda na rysunku i pola siatki, które dostają jej kolor.
#[derive(Clone, Debug, PartialEq)]
pub struct Lamp {
    pub cells: Vec<usize>,
    pub spot: Spot,
}

const fn cell(row: usize, column: usize) -> usize {
    row * COLUMNS + column
}

const ENTER: u8 = 40;
const LEFT_SHIFT: u8 = 225;
const SPACE: u8 = 44;
/// Miejsce Fn na wspólnym rysunku klawiatury.
const FN: u8 = 240;

/// Kolejne klawisze od pierwszej kolumny, wspólne dla wszystkich klawiatur.
const MAIN: [(usize, &[u8]); 4] = [
    (1, &[53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46]),
    (2, &[43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48]),
    (3, &[57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52]),
    (5, &[224, 227, 226]),
];
/// Od trzeciej kolumny, bo druga to dodatkowy klawisz ISO.
const LETTERS_BELOW: [u8; 10] = [29, 27, 6, 25, 5, 17, 16, 54, 55, 56];

impl Plan {
    fn size(self) -> Option<Board> {
        match self {
            Self::Full => Some(Board::FULL),
            Self::Tenkeyless => Some(Board::TENKEYLESS),
            Self::Eighty => Some(Board {
                columns: 17.25,
                first_row: 0,
            }),
            Self::Sixty => Some(Board {
                columns: 15.,
                first_row: 1,
            }),
            Self::Pad => None,
        }
    }

    pub fn lamps(self) -> Vec<Lamp> {
        let Some(size) = self.size() else {
            return pad();
        };
        let mut keys = Keys {
            size,
            lamps: Vec::new(),
        };
        for (row, codes) in MAIN {
            for (column, hid) in codes.iter().enumerate() {
                keys.add(row, column, *hid);
            }
        }
        for (column, hid) in (2..).zip(LETTERS_BELOW) {
            keys.add(4, column, hid);
        }
        keys.add(4, 0, LEFT_SHIFT);
        // Dłuższa spacja ma kilka diod, a puste pola nikomu nie szkodzą.
        keys.add(5, 6, SPACE);
        let last = if self == Self::Eighty { 14 } else { 13 };
        for (row, hid) in [(1, 42), (2, 49), (3, ENTER), (4, 229)] {
            keys.add(row, last, hid);
        }
        match self {
            Self::Full | Self::Tenkeyless => keys.navigation(),
            Self::Eighty => keys.eighty(),
            _ => keys.sixty(),
        }
        if self == Self::Full {
            keys.numpad();
        }
        keys.lamps
    }
}

struct Keys {
    size: Board,
    lamps: Vec<Lamp>,
}

impl Keys {
    /// Klawisz na swoim zwykłym miejscu.
    fn add(&mut self, row: usize, column: usize, hid: u8) {
        let x = KEYS.iter().find(|key| key.hid == hid).map(|key| key.x);
        self.put(row, column, x.unwrap_or_default(), Some(hid));
    }

    fn put(&mut self, row: usize, column: usize, x: f32, hid: Option<u8>) {
        let first = f32::from(self.size.first_row);
        let y = (row as f32 - first) / (5. - first);
        let spot = Spot::new(x / self.size.columns, y);
        // Wersje ISO mają klawisz obok lewego Shiftu i obok Entera. Siatka jest
        // wspólna, więc te pola świecą jak sąsiad także tam, gdzie są puste.
        let columns = match hid {
            Some(LEFT_SHIFT) => vec![0, 1],
            Some(ENTER) => vec![column, 12],
            Some(SPACE) => vec![6, 4, 5, 7, 8],
            _ => vec![column],
        };
        self.lamps.push(Lamp {
            cells: columns
                .into_iter()
                .map(|column| cell(row, column))
                .collect(),
            spot: hid.map_or(spot, |hid| spot.under(hid)),
        });
    }

    fn navigation(&mut self) {
        self.add(0, 0, 41);
        for (column, hid) in (2..).zip(58..=69) {
            self.add(0, column, hid);
        }
        // PrtSc, Pause i klawisz trybu nie mają miejsca na wspólnym rysunku.
        for (column, x) in (14..).zip([15.75, 16.75, 17.75]) {
            self.put(0, column, x, None);
        }
        for (column, hid) in (14..).zip([73, 74, 75]) {
            self.add(1, column, hid);
        }
        for (column, hid) in (14..).zip([76, 77, 78]) {
            self.add(2, column, hid);
        }
        self.add(4, 15, 82);
        for (column, hid) in (10..).zip([230, 231, FN, 228, 80, 81, 79]) {
            self.add(5, column, hid);
        }
    }

    fn numpad(&mut self) {
        for (column, x) in (17..COLUMNS).zip([19., 20., 21., 22.]) {
            self.put(0, column, x, None);
        }
        let rows: [(usize, usize, &[u8]); 5] = [
            (1, 17, &[83, 84, 85, 86]),
            (2, 17, &[95, 96, 97, 87]),
            (3, 17, &[92, 93, 94]),
            (4, 17, &[89, 90, 91, 88]),
            (5, 18, &[98, 99]),
        ];
        for (row, first, codes) in rows {
            for (column, hid) in (first..).zip(codes) {
                self.add(row, column, *hid);
            }
        }
    }

    /// Klawisze stoją ciasno, bez przerw między blokami. Źródła podają pola
    /// siatki, a położenie prawej strony jest z nich odczytane w przybliżeniu.
    fn eighty(&mut self) {
        self.put(0, 0, 0.5, Some(41));
        for (column, hid) in (1..=8).chain(10..=13).zip(58..=69) {
            self.put(0, column, column as f32 + 0.5, Some(hid));
        }
        for (column, x) in (14..).zip([14.5, 15.75, 16.75]) {
            self.put(0, column, x, None);
        }
        for (row, hid) in [(1, 73), (2, 76), (4, 82)] {
            self.put(row, 15, 15.75, Some(hid));
        }
        for (row, hid) in [(1, 74), (2, 77)] {
            self.put(row, 16, 16.75, Some(hid));
        }
        for (column, hid) in (10..).zip([230, 231, FN]) {
            self.add(5, column, hid);
        }
        for (column, (x, hid)) in (14..).zip([(14.75, 80), (15.75, 81), (16.75, 79)]) {
            self.put(5, column, x, Some(hid));
        }
    }

    fn sixty(&mut self) {
        // W rogu jest Esc, a nie znak spod cyfr.
        self.lamps.retain(|lamp| lamp.spot.key != Some(53));
        self.add(1, 0, 41);
        let ends = [(10.625, 230), (11.875, 231), (13.125, 228), (14.375, FN)];
        for (column, (x, hid)) in (10..).zip(ends) {
            self.put(5, column, x, Some(hid));
        }
    }
}

/// Producent sam pisze, że siatka UwU nie oddaje dokładnie położenia diod.
fn pad() -> Vec<Lamp> {
    const LAST: (f32, f32) = (4., 6.);
    let places = [
        (0, 0),
        (0, 2),
        (0, 4),
        (0, 6),
        (1, 6),
        (2, 6),
        (3, 6),
        (4, 5),
        (4, 4),
        (4, 2),
        (4, 1),
        (3, 0),
        (2, 0),
        (1, 0),
        (2, 1),
        (2, 3),
        (2, 5),
    ];
    places
        .map(|(row, column)| Lamp {
            cells: vec![cell(row, column)],
            spot: Spot::new(column as f32 / LAST.1, row as f32 / LAST.0),
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const PLANS: [Plan; 5] = [
        Plan::Full,
        Plan::Tenkeyless,
        Plan::Eighty,
        Plan::Sixty,
        Plan::Pad,
    ];

    #[test]
    fn gamepad_modes_are_the_same_keyboard_and_update_mode_is_not() {
        for pid in [0x1320, 0x1321, 0x1322] {
            assert_eq!(Model::find(VID, pid).unwrap().title(), "Wooting 60HE+");
        }
        for (vid, pid) in [
            (VID, 0x132f),
            (VID, 0x1323),
            (VID, 0xff01),
            (OLD_VID, 0x1100),
        ] {
            assert!(Model::find(vid, pid).is_none(), "{vid:04x}:{pid:04x}");
        }
        assert!(Model::find(OLD_VID, 0xff02).unwrap().shape().is_some());
    }

    #[test]
    fn every_lamp_has_its_own_place_on_the_board() {
        for plan in PLANS {
            let lamps = plan.lamps();
            let cells: Vec<_> = lamps.iter().flat_map(|lamp| &lamp.cells).collect();
            assert_eq!(cells.iter().collect::<HashSet<_>>().len(), cells.len());
            assert!(cells.iter().all(|cell| **cell < ROWS * COLUMNS));
            let keys: Vec<_> = lamps.iter().filter_map(|lamp| lamp.spot.key).collect();
            assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len());
            for Spot { x, y, .. } in lamps.iter().map(|lamp| lamp.spot) {
                assert!(
                    (0. ..=1.).contains(&x) && (0. ..=1.).contains(&y),
                    "{plan:?}"
                );
            }
        }
    }

    #[test]
    fn keys_lie_on_the_cells_from_the_manufacturers_table() {
        let at = |plan: Plan, hid| {
            let lamps = plan.lamps();
            let lamp = lamps.iter().find(|lamp| lamp.spot.key == Some(hid));
            let cell = lamp.unwrap().cells[0];
            (cell / COLUMNS, cell % COLUMNS)
        };
        assert_eq!(at(Plan::Full, 41), (0, 0));
        assert_eq!(at(Plan::Full, 69), (0, 13));
        assert_eq!(at(Plan::Full, 88), (4, 20));
        assert_eq!(at(Plan::Full, 98), (5, 18));
        assert_eq!(at(Plan::Tenkeyless, 82), (4, 15));
        assert_eq!(at(Plan::Tenkeyless, 56), (4, 11));
        assert_eq!(at(Plan::Eighty, 66), (0, 10));
        assert_eq!(at(Plan::Eighty, 40), (3, 14));
        assert_eq!(at(Plan::Sixty, 41), (1, 0));
        assert_eq!(at(Plan::Sixty, 240), (5, 13));
        assert_eq!(Plan::Full.lamps().len(), 101 + 7);
        assert_eq!(Plan::Sixty.lamps().len(), 61);
    }
}
