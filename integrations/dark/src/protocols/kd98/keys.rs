//! Klawisze KD98A Sunset i kolory zapisane w klawiaturze. Każda tabela to dziewięć
//! stron po 16 wpisów, a na końcu ma stały znacznik AA 55.

use std::sync::Arc;

use ngine_core::{
    device::{Choice, Error, Input, Setting, Settings},
    t, trace,
};

use super::{APPLY, BEGIN, DELAY, END, Page, command, receive, send};
use crate::protocols::{
    entries::{self, Action},
    port::Port,
};

const READ_KEYS: u8 = 0x10;
const WRITE_KEYS: u8 = 0x11;
const READ_COLOURS: u8 = 0x22;
const WRITE_COLOURS: u8 = 0x23;

const PAGE: usize = size_of::<Page>();
const PAGES: usize = 9;
const MARKER: [u8; 2] = [0xaa, 0x55];

/// Miejsca w pamięci i kody HID klawiatury o nazwie USB `SUNS_ANSI_EN`, bez Fn.
#[rustfmt::skip]
pub(super) const SUNSET: [(usize, u8); 95] = [
    (0, 0x29), (1, 0x3a), (2, 0x3b), (3, 0x3c), (4, 0x3d), (5, 0x3e), (6, 0x3f), (7, 0x40),
    (8, 0x41), (9, 0x42), (10, 0x43), (11, 0x44), (12, 0x45), (16, 0x35), (17, 0x1e), (18, 0x1f),
    (19, 0x20), (20, 0x21), (21, 0x22), (22, 0x23), (23, 0x24), (24, 0x25), (25, 0x26),
    (26, 0x27), (27, 0x2d), (28, 0x2e), (29, 0x53), (30, 0x54), (31, 0x55), (32, 0x2b),
    (33, 0x14), (34, 0x1a), (35, 0x08), (36, 0x15), (37, 0x17), (38, 0x1c), (39, 0x18),
    (40, 0x0c), (41, 0x12), (42, 0x13), (43, 0x2f), (44, 0x30), (45, 0x5f), (46, 0x60),
    (47, 0x61), (48, 0x39), (49, 0x04), (50, 0x16), (51, 0x07), (52, 0x09), (53, 0x0a),
    (54, 0x0b), (55, 0x0d), (56, 0x0e), (57, 0x0f), (58, 0x33), (59, 0x34), (60, 0x31),
    (61, 0x5c), (62, 0x5d), (63, 0x5e), (64, 0xe1), (65, 0x1d), (66, 0x1b), (67, 0x06),
    (68, 0x19), (69, 0x05), (70, 0x11), (71, 0x10), (72, 0x36), (73, 0x37), (74, 0x38),
    (75, 0xe5), (76, 0x28), (77, 0x59), (78, 0x5a), (79, 0x5b), (80, 0xe0), (81, 0xe3),
    (82, 0xe2), (83, 0x2c), (84, 0xe6), (87, 0xe4), (88, 0x50), (89, 0x51), (90, 0x52),
    (91, 0x4f), (92, 0x2a), (93, 0x62), (94, 0x63), (95, 0x58), (104, 0x4a), (106, 0x4c),
    (109, 0x56), (110, 0x57),
];

fn read_table(port: &mut dyn Port, code: u8) -> Result<Vec<u8>, Error> {
    let received = receive_pages(port, code);
    // Przerwany odczyt też trzeba zamknąć.
    let closed = command(port, END, 0, DELAY);
    let table = received?;
    closed?;
    if table.ends_with(&MARKER) {
        Ok(table)
    } else {
        Err(Error::UnexpectedReply)
    }
}

fn receive_pages(port: &mut dyn Port, code: u8) -> Result<Vec<u8>, Error> {
    /// Tyle razy klawiatura może powtórzyć przyjęcie polecenia przed danymi.
    const REPEATS: usize = 10;
    command(port, code, PAGES as u8, DELAY)?;
    let mut table = Vec::with_capacity(PAGES * PAGE);
    let mut repeats = 0;
    while table.len() < PAGES * PAGE {
        let page = receive(port)?;
        port.pause(DELAY);
        if table.is_empty() && page[..2] == [super::COMMAND, code] {
            repeats += 1;
            if repeats == REPEATS {
                return Err(Error::UnexpectedReply);
            }
            continue;
        }
        table.extend(page);
    }
    Ok(table)
}

fn write_table(port: &mut dyn Port, code: u8, table: &[u8]) -> Result<(), Error> {
    command(port, BEGIN, 0, DELAY)?;
    command(port, code, PAGES as u8, DELAY)?;
    for page in table.as_chunks::<PAGE>().0 {
        send(port, page, DELAY)?;
    }
    command(port, END, 0, DELAY)
}

/// Producent zapisuje klawisze, ale odczytanej tabeli nie używa. Pokazujemy je
/// tylko wtedy, gdy klawiatura naprawdę odda całą tabelę ze znacznikiem.
pub(super) fn describe_keys(
    port: &mut dyn Port,
    places: &[(usize, u8)],
    settings: Settings,
) -> Settings {
    let table = match read_table(port, READ_KEYS) {
        Ok(table) => table,
        Err(error) => {
            trace::note("dark", format_args!("KD98 key map: {error:?}"));
            return settings;
        }
    };
    let options = actions();
    places.iter().fold(settings, |settings, &(slot, code)| {
        let current = entries::action(&table, slot);
        settings.with(Setting::Key(code), Input::choice(current, &options))
    })
}

pub(super) fn save_keys(
    port: &mut dyn Port,
    places: &[(usize, u8)],
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    let changed = after.changed_from(before);
    if !changed.iter().any(|own| matches!(own, Setting::Key(_))) {
        return Ok(());
    }
    let mut table = read_table(port, READ_KEYS)?;
    for &(slot, code) in places {
        let setting = Setting::Key(code);
        if changed.contains(&setting) {
            entries::assign(&mut table, slot, setting, before, after)?;
        }
    }
    write_table(port, WRITE_KEYS, &table)
}

fn read_colours(port: &mut dyn Port, places: &[(usize, u8)]) -> Result<Vec<u8>, Error> {
    let table = read_table(port, READ_COLOURS)?;
    if entries::has_valid_colours(&table, places.iter().map(|&(slot, _)| slot)) {
        Ok(table)
    } else {
        Err(Error::UnexpectedReply)
    }
}

pub(super) fn describe_colours(
    port: &mut dyn Port,
    places: &[(usize, u8)],
    settings: Settings,
) -> Settings {
    match read_colours(port, places) {
        Ok(table) => places.iter().fold(settings, |settings, &(slot, code)| {
            settings.with(Setting::KeyColour(code), entries::colour(&table, slot))
        }),
        Err(error) => {
            trace::note("dark", format_args!("KD98 key colours: {error:?}"));
            settings
        }
    }
}

pub(super) fn save_colours(
    port: &mut dyn Port,
    places: &[(usize, u8)],
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    let chosen = entries::changed_colours(&after.changed_from(before), after);
    if chosen.is_empty() {
        return Ok(());
    }
    let mut table = read_colours(port, places)?;
    for &(slot, code) in places {
        if let Some((_, colour)) = chosen.iter().find(|(key, _)| *key == code) {
            entries::set_colour(&mut table, slot, *colour);
        }
    }
    write_table(port, WRITE_COLOURS, &table)?;
    command(port, APPLY, 0, DELAY)
}

/// Kodów głośności nie ma, bo w programie producenta wyglądają na przesunięte.
fn actions() -> Arc<[Choice]> {
    const fn media(usage: u8) -> Action {
        [0x03, usage, 0, 0]
    }
    const fn click(button: u8) -> Action {
        [0x01, 1, button, 0]
    }
    entries::choices(
        &[
            ([0; 4], t!("device.key.factory")),
            ([0x05, 0x03, 0, 0], t!("device.key.disabled")),
            (media(0xe2), t!("device.key.mute")),
            (media(0xcd), t!("device.key.play")),
            (media(0xb5), t!("device.key.next")),
            (media(0xb6), t!("device.key.previous")),
            (click(1), t!("device.key.left_click")),
            (click(2), t!("device.key.right_click")),
            (click(4), t!("device.key.middle_click")),
            (click(8), t!("device.mouse.back")),
            (click(16), t!("device.mouse.forward")),
        ],
        |code| [0x02, 0, code, 0],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{Family, kd98::Kd98};
    use ngine_core::{config::Rgb, device::Value};
    use std::{collections::HashMap, collections::HashSet, time::Duration};

    /// Trzyma tabele pod numerem polecenia odczytu.
    struct FakeKeyboard {
        tables: HashMap<u8, Vec<u8>>,
        sent: Vec<u8>,
        replies: Vec<Page>,
        incoming: Option<(u8, usize)>,
    }

    impl FakeKeyboard {
        fn new(effect: u8) -> Self {
            let mut lighting = vec![0; PAGE];
            lighting[0] = effect;
            let mut table = vec![0; PAGES * PAGE];
            table[PAGES * PAGE - 2..].copy_from_slice(&MARKER);
            Self {
                tables: HashMap::from([
                    (super::super::READ_LIGHTING, lighting),
                    (READ_KEYS, table.clone()),
                    (READ_COLOURS, table),
                ]),
                sent: Vec::new(),
                replies: Vec::new(),
                incoming: None,
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            let page: Page = report[1..].try_into().unwrap();
            if let Some((code, number)) = self.incoming.take() {
                let table = self.tables.get_mut(&code).unwrap();
                table[number * PAGE..][..PAGE].copy_from_slice(&page);
                if (number + 1) * PAGE < table.len() {
                    self.incoming = Some((code, number + 1));
                }
                return Ok(());
            }
            let code = page[1];
            self.sent.push(code);
            let mut accepted = page;
            accepted[3] = 1;
            self.replies = vec![accepted];
            if let Some(table) = self.tables.get(&code) {
                assert_eq!(usize::from(page[8]) * PAGE, table.len());
                // Kolejka czytana od końca, a przyjęcie bywa powtórzone.
                self.replies.push(accepted);
                self.replies.extend(table.as_chunks::<PAGE>().0);
                self.replies.reverse();
                if table.len() == PAGE {
                    self.replies.remove(self.replies.len() - 2);
                }
            } else if self.tables.contains_key(&(code - u8::from(code > 0x10))) {
                self.incoming = Some((code - 1, 0));
            }
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok([&[0], &self.replies.pop().unwrap()[..]].concat())
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn save(port: &mut FakeKeyboard, setting: Setting, value: Value) -> Result<(), Error> {
        let before = Kd98::SUNSET.read(port)?;
        let mut after = before.clone();
        assert!(after.set(setting, value));
        port.sent.clear();
        Kd98::SUNSET.write(port, &before, &after)?;
        let codes = port.sent.clone();
        Kd98::SUNSET
            .read(port)?
            .confirm(&before, &after)
            .map(|_| port.sent = codes)
    }

    #[test]
    fn a_remapped_key_keeps_the_rest_of_the_table() {
        let mut port = FakeKeyboard::new(1);
        port.tables.get_mut(&READ_KEYS).unwrap()[40..44].copy_from_slice(&[6, 1, 2, 0]);
        let mut expected = port.tables[&READ_KEYS].clone();
        expected[48 * 4..49 * 4].copy_from_slice(&[2, 0, 0xe0, 0]);
        let control = Value::Number(u32::from_be_bytes([2, 0, 0xe0, 0]));
        save(&mut port, Setting::Key(0x39), control).unwrap();
        assert_eq!(port.tables[&READ_KEYS], expected);
        assert_eq!(port.sent, [0x12, READ_KEYS, END, BEGIN, WRITE_KEYS, END]);
    }

    #[test]
    fn colours_are_shown_only_with_their_effect() {
        let mut port = FakeKeyboard::new(1);
        let settings = Kd98::SUNSET.read(&mut port).unwrap();
        assert_eq!(settings.colour(Setting::KeyColour(0x39)), None);
        let mut port = FakeKeyboard::new(super::super::PER_KEY);
        let blue = Value::Colour(Rgb(1, 2, 250));
        save(&mut port, Setting::KeyColour(0x39), blue).unwrap();
        let table = &port.tables[&READ_COLOURS];
        assert_eq!(table[48 * 4..49 * 4], [48, 1, 2, 250]);
        assert!(port.sent.ends_with(&[BEGIN, WRITE_COLOURS, END, APPLY]));
    }

    #[test]
    fn a_table_without_the_marker_hides_the_keys_but_not_the_lighting() {
        let mut port = FakeKeyboard::new(1);
        port.tables.get_mut(&READ_KEYS).unwrap().fill(0);
        let settings = Kd98::SUNSET.read(&mut port).unwrap();
        assert_eq!(settings.number(Setting::Key(0x39)), None);
        assert_eq!(settings.number(Setting::Effect), Some(1));
    }

    #[test]
    fn every_key_of_the_sunset_board_has_its_own_place() {
        let slots: HashSet<_> = SUNSET.iter().map(|(slot, _)| slot).collect();
        let codes: HashSet<_> = SUNSET.iter().map(|(_, code)| code).collect();
        assert_eq!((slots.len(), codes.len()), (SUNSET.len(), SUNSET.len()));
        assert!(!codes.contains(&entries::FN));
        assert!(slots.iter().all(|slot| **slot < PAGES * 16 - 1));
    }
}
