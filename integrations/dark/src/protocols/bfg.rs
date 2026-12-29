//! KD83A i KD87A BFG Edition: QMK z VIA. Podświetlenie obsługuje wspólny
//! `QmkKeyboard`, a tu dochodzą klawisze z matrycy opublikowanej dla VIA.

use ngine_core::{
    device::{Connection, Error, Setting, Settings},
    protocols::qmk::{
        self, Firmware, Port, QmkKeyboard,
        actions::Codes,
        keymap,
        remap::{Place, Remap},
    },
    trace,
};

const MATRIX: (u8, u8) = (14, 8);
/// Tego klawisza nie pokazujemy, żeby nikt nie odciął sobie warstwy Fn.
const FN_KEY: (u8, u8) = (9, 2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    Kd83,
    Kd87,
}

pub struct Bfg {
    board: Board,
    vid: u16,
    pid: u16,
    instance: String,
    lights: QmkKeyboard,
}

impl Board {
    fn places(self) -> &'static [(u8, u8, u8)] {
        match self {
            Self::Kd83 => KD83,
            Self::Kd87 => KD87,
        }
    }

    fn remap(self, port: &mut dyn Port) -> Result<Remap, Error> {
        let identity = keymap::identify(port, false)?;
        let places = self.places().iter();
        Ok(Remap {
            matrix: MATRIX,
            layers: keymap::layer_count(port)?,
            codes: Codes::from_via(identity.via),
            places: places
                .map(|&(row, column, name)| Place { row, column, name })
                .collect(),
            fn_key: Some(FN_KEY),
        })
    }

    fn read(self, port: &mut dyn Port, settings: Settings) -> Result<Settings, Error> {
        self.remap(port)?.read(port, settings)
    }

    fn write(self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        self.remap(port)?.write(port, before, after)
    }
}

impl Bfg {
    pub fn new(board: Board, vid: u16, pid: u16, instance: String) -> Self {
        Self {
            board,
            vid,
            pid,
            lights: QmkKeyboard::new(Firmware::Via, vid, pid, instance.clone()),
            instance,
        }
    }

    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        qmk::talk(self.vid, self.pid, &self.instance, action)
    }
}

pub(super) fn is_key(setting: &Setting) -> bool {
    matches!(setting, Setting::Key(_) | Setting::FnKey(_))
}

impl Connection for Bfg {
    fn read(&self) -> Result<Settings, Error> {
        let settings = self.lights.read()?;
        // Podświetlenie działa także wtedy, gdy klawiszy nie da się odczytać.
        let with_keys = self.talk(|port| self.board.read(port, settings.clone()));
        Ok(with_keys.unwrap_or_else(|error| {
            trace::note("dark", format_args!("BFG key map: {error:?}"));
            settings
        }))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let changed = after.changed_from(before);
        if changed.iter().any(is_key) {
            self.talk(|port| self.board.write(port, before, after))?;
        }
        if changed.iter().any(|setting| !is_key(setting)) {
            self.lights.write(before, after)?;
        }
        self.read()?.confirm(before, after)
    }
}

/// Wiersz, kolumna i kod HID. Nazwy klawiszy po prawej pochodzą z nasadek.
#[rustfmt::skip]
const KD83: &[(u8, u8, u8)] = &[
    (1, 3, 0x29), (2, 6, 0x3a), (3, 6, 0x3b), (3, 1, 0x3c), (3, 3, 0x3d), (0, 7, 0x3e),
    (6, 3, 0x3f), (7, 1, 0x40), (7, 6, 0x41), (10, 6, 0x42), (10, 7, 0x43), (10, 3, 0x44),
    (10, 5, 0x45), (9, 7, 0x46), (0, 2, 0x4c), (1, 6, 0x35), (1, 7, 0x1e), (2, 7, 0x1f),
    (3, 7, 0x20), (4, 7, 0x21), (4, 6, 0x22), (5, 6, 0x23), (5, 7, 0x24), (6, 7, 0x25),
    (7, 7, 0x26), (8, 7, 0x27), (8, 6, 0x2d), (6, 6, 0x2e), (10, 1, 0x2a), (12, 6, 0x4a),
    (1, 1, 0x2b), (1, 0, 0x14), (2, 0, 0x1a), (3, 0, 0x08), (4, 0, 0x15), (4, 1, 0x17),
    (5, 1, 0x1c), (5, 0, 0x18), (6, 0, 0x0c), (7, 0, 0x12), (8, 0, 0x13), (8, 1, 0x2f),
    (6, 1, 0x30), (10, 2, 0x31), (6, 5, 0x4d), (2, 1, 0x39), (1, 2, 0x04), (2, 2, 0x16),
    (3, 2, 0x07), (4, 2, 0x09), (4, 3, 0x0a), (5, 3, 0x0b), (5, 2, 0x0d), (6, 2, 0x0e),
    (7, 2, 0x0f), (8, 2, 0x33), (8, 3, 0x34), (10, 4, 0x28), (1, 5, 0x4b), (0, 0, 0xe1),
    (1, 4, 0x1d), (2, 4, 0x1b), (3, 4, 0x06), (4, 4, 0x19), (4, 5, 0x05), (5, 5, 0x11),
    (5, 4, 0x10), (6, 4, 0x36), (7, 4, 0x37), (8, 5, 0x38), (9, 1, 0xe5), (3, 5, 0x52),
    (2, 5, 0x4e), (0, 6, 0xe0), (9, 0, 0xe3), (9, 3, 0xe2), (9, 4, 0x2c), (9, 5, 0xe6),
    (0, 4, 0xe4), (0, 3, 0x50), (7, 3, 0x51), (0, 5, 0x4f),
];

/// Jak wyżej. Różni się blokiem nawigacji i klawiszem Menu.
#[rustfmt::skip]
const KD87: &[(u8, u8, u8)] = &[
    (1, 3, 0x29), (2, 6, 0x3a), (3, 6, 0x3b), (3, 1, 0x3c), (3, 3, 0x3d), (0, 7, 0x3e),
    (6, 3, 0x3f), (7, 1, 0x40), (7, 6, 0x41), (10, 6, 0x42), (10, 7, 0x43), (10, 3, 0x44),
    (10, 5, 0x45), (9, 7, 0x46), (10, 0, 0x47), (9, 6, 0x48), (1, 6, 0x35), (1, 7, 0x1e),
    (2, 7, 0x1f), (3, 7, 0x20), (4, 7, 0x21), (4, 6, 0x22), (5, 6, 0x23), (5, 7, 0x24),
    (6, 7, 0x25), (7, 7, 0x26), (8, 7, 0x27), (8, 6, 0x2d), (6, 6, 0x2e), (10, 1, 0x2a),
    (12, 6, 0x49), (0, 2, 0x4a), (1, 5, 0x4b), (1, 1, 0x2b), (1, 0, 0x14), (2, 0, 0x1a),
    (3, 0, 0x08), (4, 0, 0x15), (4, 1, 0x17), (5, 1, 0x1c), (5, 0, 0x18), (6, 0, 0x0c),
    (7, 0, 0x12), (8, 0, 0x13), (8, 1, 0x2f), (6, 1, 0x30), (10, 2, 0x31), (6, 5, 0x4c),
    (7, 5, 0x4d), (2, 5, 0x4e), (2, 1, 0x39), (1, 2, 0x04), (2, 2, 0x16), (3, 2, 0x07),
    (4, 2, 0x09), (4, 3, 0x0a), (5, 3, 0x0b), (5, 2, 0x0d), (6, 2, 0x0e), (7, 2, 0x0f),
    (8, 2, 0x33), (8, 3, 0x34), (10, 4, 0x28), (0, 0, 0xe1), (1, 4, 0x1d), (2, 4, 0x1b),
    (3, 4, 0x06), (4, 4, 0x19), (4, 5, 0x05), (5, 5, 0x11), (5, 4, 0x10), (6, 4, 0x36),
    (7, 4, 0x37), (8, 5, 0x38), (9, 1, 0xe5), (3, 5, 0x52), (0, 6, 0xe0), (9, 0, 0xe3),
    (9, 3, 0xe2), (9, 4, 0x2c), (9, 5, 0xe6), (8, 4, 0x65), (0, 4, 0xe4), (0, 3, 0x50),
    (7, 3, 0x51), (0, 5, 0x4f),
];

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{
        device::{Origin, Storage, Value},
        protocols::qmk::Report,
    };
    use std::collections::HashSet;

    const LAYERS: usize = 4;
    const SIZE: usize = MATRIX.0 as usize * MATRIX.1 as usize;

    struct FakeKeyboard {
        keymap: Vec<u16>,
        written: Vec<Report>,
    }

    impl FakeKeyboard {
        fn new() -> Self {
            let mut keymap = vec![0; SIZE * LAYERS];
            // Caps Lock i Fn trzymający warstwę 1.
            keymap[2 * 8 + 1] = 0x39;
            keymap[9 * 8 + 2] = 0x5221;
            keymap[SIZE + 2 * 8 + 6] = 0xa8;
            Self {
                keymap,
                written: Vec::new(),
            }
        }
    }

    impl Port for FakeKeyboard {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = request;
            let [layer, row, column] = [1, 2, 3].map(|n| usize::from(request[n]));
            let at = layer * SIZE + row * 8 + column;
            match request[0] {
                0x01 => reply[1..3].copy_from_slice(&[0, 12]),
                0x04 => reply[4..6].copy_from_slice(&self.keymap[at].to_be_bytes()),
                0x05 => {
                    self.keymap[at] = u16::from_be_bytes([request[4], request[5]]);
                    self.written.push(request);
                }
                0x11 => reply[1] = LAYERS as u8,
                0x12 => {
                    let start = usize::from(u16::from_be_bytes([request[1], request[2]]));
                    let bytes: Vec<_> = self.keymap.iter().flat_map(|c| c.to_be_bytes()).collect();
                    let length = usize::from(request[3]);
                    reply[4..4 + length].copy_from_slice(&bytes[start..start + length]);
                }
                _ => panic!("niedozwolone polecenie {request:02x?}"),
            }
            Ok(reply)
        }
    }

    #[test]
    fn keys_and_the_layer_under_fn_are_changed_one_by_one() {
        let mut port = FakeKeyboard::new();
        let empty = || Settings::new(Storage::Device, Origin::Device);
        let before = Board::Kd87.read(&mut port, empty()).unwrap();
        assert_eq!(before.number(Setting::Key(0x39)), Some(0x39));
        assert_eq!(before.number(Setting::FnKey(0x3a)), Some(0xa8));
        assert_eq!(before.number(Setting::Key(240)), None);
        let mut after = before.clone();
        assert!(after.set(Setting::Key(0x39), Value::Number(0xe0)));
        assert!(after.set(Setting::FnKey(0x3a), Value::Number(0xae)));
        Board::Kd87.write(&mut port, &before, &after).unwrap();
        let sent: Vec<_> = port.written.iter().map(|report| &report[..6]).collect();
        assert_eq!(sent, [[5, 0, 2, 1, 0, 0xe0], [5, 1, 2, 6, 0, 0xae]]);
    }

    #[test]
    fn every_key_has_its_own_place_and_fn_is_left_out() {
        for (board, count) in [(Board::Kd83, 82), (Board::Kd87, 86)] {
            let places: HashSet<_> = board.places().iter().map(|p| (p.0, p.1)).collect();
            let names: HashSet<_> = board.places().iter().map(|p| p.2).collect();
            assert_eq!((places.len(), names.len()), (count, count));
            assert!(!places.contains(&FN_KEY) && !names.contains(&240));
            assert!(places.iter().all(|p| p.0 < MATRIX.0 && p.1 < MATRIX.1));
        }
    }
}
