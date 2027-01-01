//! Terra Nova i Terra Nostra z fabrycznym oprogramowaniem (0C45:8006 i
//! FEFE:003D). To starszy krewny SONiX: ma te same ramki AA i 55, ale inne numery
//! efektów, a zapis klawiszy kończy osobnym poleceniem. Snap Tap to ten sam
//! wpis w mapie u obu klawiszy pary.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Topic, Unit},
    lights::{Shape, form::Form},
    t, trace,
};

use super::{
    Family,
    entries::{self, Action},
    pairs,
    port::Port,
};

const REQUEST: u8 = 0xaa;
const REPLY: u8 = 0x55;
/// Raport bez numeru, więc zaczyna się dodatkowym zerem.
const REPORT_SIZE: usize = 65;
const HEADER: usize = 8;
const CHUNK: usize = 56;
const REPLY_TIME: Duration = Duration::from_secs(1);
const ATTEMPTS: usize = 3;
/// Tyle powiadomień pomijamy, czekając na odpowiedź.
const REPLY_ATTEMPTS: usize = 8;

const INFO: u8 = 0x10;
const KEYS: u8 = 0x12;
const LIGHTING: u8 = 0x13;
const COLOURS: u8 = 0x14;
const FN_KEYS: u8 = 0x16;
/// Zapis ma ten sam numer co odczyt, przesunięty o 0x10.
const WRITE: u8 = 0x10;
const FINISH_KEYS: u8 = 0x00;
const RESTORE: u8 = 0x0f;
const RESTORE_EVERYTHING: u8 = 0xff;

/// 126 miejsc po cztery bajty.
const TABLE: usize = 504;
/// Zapis klawiszy jest dłuższy o stały znacznik.
const KEYS_END: [u8; 8] = [0, 0, 0, 0, 0, 0, 0xaa, 0x55];

/// Położenie pól w bloku podświetlenia.
mod field {
    pub const EFFECT: usize = 0;
    pub const COLOUR: usize = 1;
    pub const MULTICOLOUR: usize = 8;
    pub const BRIGHTNESS: usize = 9;
    pub const SPEED: usize = 10;
    pub const MARKERS: [(usize, u8); 3] = [(4, 0xff), (14, 0xaa), (15, 0x55)];
}

const EFFECT_COUNT: u8 = 21;
const PER_KEY: u8 = 20;
const HIGHEST_LEVEL: u8 = 5;

pub struct Terra;

/// Odpowiedź powtarza cały nagłówek pytania.
fn exchange(
    port: &mut dyn Port,
    command: u8,
    length: u8,
    offset: usize,
    data: &[u8],
) -> Result<Vec<u8>, Error> {
    let [low, high] = (offset as u16).to_le_bytes();
    let mut report = vec![0; REPORT_SIZE];
    report[1..6].copy_from_slice(&[REQUEST, command, length, low, high]);
    report[1 + HEADER..1 + HEADER + data.len()].copy_from_slice(data);
    for _ in 0..ATTEMPTS {
        port.send_output(&report)?;
        for _ in 0..REPLY_ATTEMPTS {
            let Some(reply) = port.input(REPLY_TIME)? else {
                break;
            };
            if reply.starts_with(&[REPLY, command, length, low, high]) {
                return Ok(reply);
            }
        }
    }
    Err(Error::Unavailable)
}

fn read(port: &mut dyn Port, command: u8, size: usize) -> Result<Vec<u8>, Error> {
    let mut data = Vec::with_capacity(size);
    while data.len() < size {
        let length = (size - data.len()).min(CHUNK);
        let reply = exchange(port, command, length as u8, data.len(), &[])?;
        let part = reply.get(HEADER..HEADER + length);
        data.extend(part.ok_or(Error::UnexpectedReply)?);
    }
    Ok(data)
}

fn write(port: &mut dyn Port, command: u8, data: &[u8]) -> Result<(), Error> {
    for (number, part) in data.chunks(CHUNK).enumerate() {
        exchange(
            port,
            command + WRITE,
            part.len() as u8,
            number * CHUNK,
            part,
        )?;
    }
    Ok(())
}

/// Pod tym samym numerem USB są klawiatury innych marek, a sama ramka to za
/// mało. Zanim cokolwiek zapiszemy, blok podświetlenia musi mieć sens.
fn read_lighting(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let info = read(port, INFO, CHUNK)?;
    if info.iter().all(|&byte| byte == 0 || byte == 0xff) {
        return Err(Error::UnexpectedReply);
    }
    let lighting = read(port, LIGHTING, CHUNK)?;
    let known = lighting[field::EFFECT] < EFFECT_COUNT
        && lighting[field::BRIGHTNESS] <= HIGHEST_LEVEL
        && lighting[field::SPEED] <= HIGHEST_LEVEL;
    known.then_some(lighting).ok_or(Error::UnexpectedReply)
}

fn read_colours(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let table = read(port, COLOURS, TABLE)?;
    if entries::has_valid_colours(&table, PLACES.iter().map(|&(slot, _)| slot)) {
        Ok(table)
    } else {
        Err(Error::UnexpectedReply)
    }
}

fn describe_lighting(lighting: &[u8]) -> Settings {
    let level = |offset: usize| {
        Input::range(
            lighting[offset].into(),
            0..=HIGHEST_LEVEL.into(),
            1,
            Unit::Level,
        )
    };
    let colour = &lighting[field::COLOUR..field::COLOUR + 3];
    Settings::new(Storage::Device, Origin::Device)
        .with(
            Setting::Effect,
            Input::choice(lighting[field::EFFECT].into(), &effects()),
        )
        .with(Setting::Brightness, level(field::BRIGHTNESS))
        .with(Setting::Speed, level(field::SPEED))
        .with(
            Setting::RandomColour,
            Input::Toggle(lighting[field::MULTICOLOUR] != 0),
        )
        .with(
            Setting::Colour(1),
            Input::Colour(Rgb(colour[0], colour[1], colour[2])),
        )
}

fn apply_lighting(lighting: &mut [u8], changed: &[Setting], after: &Settings) {
    for &setting in changed {
        let number = after.number(setting).unwrap_or_default() as u8;
        match setting {
            Setting::Effect => lighting[field::EFFECT] = number,
            Setting::Brightness => lighting[field::BRIGHTNESS] = number,
            Setting::Speed => lighting[field::SPEED] = number,
            Setting::RandomColour => {
                lighting[field::MULTICOLOUR] = u8::from(after.is_on(setting) == Some(true));
            }
            Setting::Colour(1) => {
                let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                lighting[field::COLOUR..field::COLOUR + 3].copy_from_slice(&[red, green, blue]);
            }
            _ => {}
        }
    }
    for (offset, marker) in field::MARKERS {
        lighting[offset] = marker;
    }
}

fn save_keys(
    port: &mut dyn Port,
    changed: &[Setting],
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    let mut wrote = false;
    for (command, setting) in [
        (KEYS, Setting::Key as fn(u8) -> Setting),
        (FN_KEYS, Setting::FnKey),
    ] {
        let touched = |code| changed.contains(&setting(code));
        let pairs = command == KEYS && pairs::is_changed(changed);
        if !pairs && !PLACES.iter().any(|&(_, code)| touched(code)) {
            continue;
        }
        let mut table = read(port, command, TABLE)?;
        for &(slot, code) in PLACES.iter().filter(|(_, code)| touched(*code)) {
            entries::assign(&mut table, slot, setting(code), before, after)?;
        }
        if pairs {
            pairs::write_entries(&mut table, &PLACES, before, after)?;
        }
        table.extend(KEYS_END);
        write(port, command, &table)?;
        wrote = true;
    }
    if wrote {
        exchange(port, FINISH_KEYS, CHUNK as u8, 0, &[])?;
    }
    Ok(())
}

impl Family for Terra {
    fn keyboard_shape(&self) -> Option<Shape> {
        let keys = PLACES.iter().map(|&(_, code)| code);
        Some(Form::Compact.shape(keys.chain([entries::FN])))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let lighting = read_lighting(port)?;
        let mut settings = describe_lighting(&lighting);
        settings.can_restore_factory = true;
        if lighting[field::EFFECT] == PER_KEY {
            match read_colours(port) {
                Ok(table) => {
                    for (slot, code) in PLACES {
                        let colour = entries::colour(&table, slot);
                        settings = settings.with(Setting::KeyColour(code), colour);
                    }
                }
                Err(error) => trace::note("dark", format_args!("Terra key colours: {error:?}")),
            }
        }
        let layers = [read(port, KEYS, TABLE)?, read(port, FN_KEYS, TABLE)?];
        settings = pairs::read_entries(&layers[0], &PLACES).describe(settings);
        let options = actions();
        for (slot, code) in PLACES {
            let input = |layer: &[u8]| Input::choice(entries::action(layer, slot), &options);
            settings = settings.with(Setting::FnKey(code), input(&layers[1]));
            // Działanie klawisza z pary wybiera się przełącznikiem Snap Tap.
            if !pairs::is_taken(&settings, code) {
                settings = settings.with(Setting::Key(code), input(&layers[0]));
            }
        }
        Ok(settings)
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        pairs::reshape_entries(stored, changed, draft)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let changed = after.changed_from(before);
        let old = read_lighting(port)?;
        // Efekt mógł się zmienić skrótem na klawiaturze, a suwaki są wspólne.
        if before.number(Setting::Effect) != Some(old[field::EFFECT].into()) {
            return Err(Error::ChangedMeanwhile);
        }
        let colours = entries::changed_colours(&changed, after);
        if !colours.is_empty() {
            let mut table = read_colours(port)?;
            for (slot, code) in PLACES {
                if let Some((_, colour)) = colours.iter().find(|(key, _)| *key == code) {
                    entries::set_colour(&mut table, slot, *colour);
                }
            }
            write(port, COLOURS, &table)?;
        }
        // Nowe kolory klawiszy widać dopiero po ponownym zapisie efektu.
        if !colours.is_empty() || changed.iter().any(|own| own.topic() == Topic::Lighting) {
            let mut lighting = old;
            apply_lighting(&mut lighting, &changed, after);
            write(port, LIGHTING, &lighting)?;
        }
        save_keys(port, &changed, before, after)
    }

    fn restore_factory(&self, port: &mut dyn Port) -> Result<(), Error> {
        read_lighting(port)?;
        exchange(port, RESTORE, RESTORE_EVERYTHING, 0, &[]).map(drop)
    }
}

/// Kierunku nie pokazujemy, bo program producenta inaczej go zapisuje, a inaczej
/// odczytuje.
fn effects() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.light.off")),
        (1, t!("device.light.static")),
        (2, t!("device.light.trigger")),
        (3, t!("device.light.press_on")),
        (4, t!("device.light.stars")),
        (5, t!("device.light.rain")),
        (6, t!("device.light.random")),
        (7, t!("device.light.breathing")),
        (8, t!("device.light.spectrum")),
        (9, t!("device.light.fountain")),
        (10, t!("device.light.vertical")),
        (11, t!("device.light.horizontal")),
        (12, t!("device.light.spiral")),
        (13, t!("device.light.discharge")),
        (14, t!("device.light.shots")),
        (15, t!("device.light.ripples")),
        (16, t!("device.light.flow")),
        (17, t!("device.light.sine")),
        (18, t!("device.light.slanted")),
        (19, t!("device.light.sweep")),
        (PER_KEY.into(), t!("device.light.per_key")),
    ])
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

/// Miejsca w pamięci i kody HID układu 75% ANSI, bez Fn.
#[rustfmt::skip]
const PLACES: [(usize, u8); 80] = [
    (0, 0x29), (1, 0x3a), (2, 0x3b), (3, 0x3c), (4, 0x3d), (5, 0x3e), (6, 0x3f), (7, 0x40),
    (8, 0x41), (9, 0x42), (10, 0x43), (11, 0x44), (12, 0x45), (16, 0x35), (17, 0x1e), (18, 0x1f),
    (19, 0x20), (20, 0x21), (21, 0x22), (22, 0x23), (23, 0x24), (24, 0x25), (25, 0x26),
    (26, 0x27), (27, 0x2d), (28, 0x2e), (32, 0x2b), (33, 0x14), (34, 0x1a), (35, 0x08),
    (36, 0x15), (37, 0x17), (38, 0x1c), (39, 0x18), (40, 0x0c), (41, 0x12), (42, 0x13),
    (43, 0x2f), (44, 0x30), (48, 0x39), (49, 0x04), (50, 0x16), (51, 0x07), (52, 0x09),
    (53, 0x0a), (54, 0x0b), (55, 0x0d), (56, 0x0e), (57, 0x0f), (58, 0x33), (59, 0x34),
    (64, 0xe1), (65, 0x1d), (66, 0x1b), (67, 0x06), (68, 0x19), (69, 0x05), (70, 0x11),
    (71, 0x10), (72, 0x36), (73, 0x37), (74, 0x38), (75, 0xe5), (76, 0x28), (80, 0xe0),
    (81, 0xe3), (82, 0xe2), (83, 0x2c), (84, 0xe6), (88, 0x50), (89, 0x51), (90, 0x52),
    (91, 0x4f), (92, 0x2a), (98, 0x31), (104, 0x4a), (105, 0x4b), (106, 0x4c), (107, 0x4d),
    (108, 0x4e),
];

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{SnapPair, Value};
    use std::collections::{HashMap, HashSet, VecDeque};

    struct FakeKeyboard {
        blocks: HashMap<u8, Vec<u8>>,
        sent: Vec<(u8, u8, u16)>,
        replies: VecDeque<Vec<u8>>,
    }

    impl FakeKeyboard {
        fn new(effect: u8) -> Self {
            let mut info = vec![0; CHUNK];
            info[8..10].copy_from_slice(&[5, 1]);
            let mut lighting = vec![0; CHUNK];
            lighting[..12].copy_from_slice(&[effect, 9, 8, 7, 0xff, 0, 0, 0, 1, 4, 3, 1]);
            lighting[30] = 0x42;
            Self {
                blocks: HashMap::from([
                    (INFO, info),
                    (LIGHTING, lighting),
                    (COLOURS, vec![0; TABLE]),
                    (KEYS, vec![0; TABLE + 8]),
                    (FN_KEYS, vec![0; TABLE + 8]),
                ]),
                sent: Vec::new(),
                replies: VecDeque::new(),
            }
        }

        fn writes(&self) -> Vec<u8> {
            let mut codes: Vec<_> = self.sent.iter().map(|sent| sent.0).collect();
            codes.retain(|code| !self.blocks.contains_key(code));
            codes.dedup();
            codes
        }
    }

    impl Port for FakeKeyboard {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report.len(), report[1]), (REPORT_SIZE, REQUEST));
            let (command, length) = (report[2], usize::from(report[3]));
            let offset = u16::from_le_bytes([report[4], report[5]]);
            self.sent.push((command, report[3], offset));
            let at = usize::from(offset);
            let mut reply = vec![0; REPORT_SIZE - 1];
            reply[..5].copy_from_slice(&report[1..6]);
            reply[0] = REPLY;
            if let Some(data) = self.blocks.get(&command) {
                reply[HEADER..HEADER + length].copy_from_slice(&data[at..at + length]);
            } else if let Some(data) = self.blocks.get_mut(&command.wrapping_sub(WRITE)) {
                data[at..at + length].copy_from_slice(&report[9..9 + length]);
            } else {
                assert!(matches!(command, FINISH_KEYS | RESTORE));
            }
            // Powiadomienie nie może zostać wzięte za odpowiedź.
            self.replies
                .extend([vec![0xa6, 1, 0, 0, 0, 0, 0, 0], reply]);
            Ok(())
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }

        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn save(port: &mut FakeKeyboard, setting: Setting, value: Value) -> Result<(), Error> {
        let before = Terra.read(port)?;
        let mut after = before.clone();
        assert!(after.set(setting, value));
        let after = Terra.reshape_from(&before, setting, after);
        port.sent.clear();
        Terra.write(port, &before, &after)?;
        let sent = std::mem::take(&mut port.sent);
        Terra.read(port)?.confirm(&before, &after)?;
        port.sent = sent;
        Ok(())
    }

    #[test]
    fn lighting_keeps_the_bytes_we_do_not_know() {
        let mut port = FakeKeyboard::new(1);
        save(&mut port, Setting::Effect, Value::Number(15)).unwrap();
        let light = &port.blocks[&LIGHTING];
        assert_eq!(light[..12], [15, 9, 8, 7, 0xff, 0, 0, 0, 1, 4, 3, 1]);
        assert_eq!((light[14], light[15], light[30]), (0xaa, 0x55, 0x42));
        assert_eq!(port.writes(), [LIGHTING + WRITE]);
    }

    #[test]
    fn a_key_save_ends_with_the_marker_and_the_closing_command() {
        let mut port = FakeKeyboard::new(1);
        const MACRO: [u8; 4] = [6, 0, 1, 1];
        port.blocks.get_mut(&FN_KEYS).unwrap()[8..12].copy_from_slice(&MACRO);
        let mute = Value::Number(u32::from_be_bytes([3, 0xe2, 0, 0]));
        save(&mut port, Setting::FnKey(0x31), mute).unwrap();
        let table = &port.blocks[&FN_KEYS];
        assert_eq!(table[98 * 4..99 * 4], [3, 0xe2, 0, 0]);
        assert_eq!(table[8..12], MACRO);
        assert_eq!(table[TABLE..], KEYS_END);
        assert_eq!(port.writes(), [FN_KEYS + WRITE, FINISH_KEYS]);
        assert_eq!(port.sent.last(), Some(&(FINISH_KEYS, 56, 0)));
        assert!(port.blocks[&KEYS].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn snap_tap_is_the_same_entry_under_both_keys() {
        const SNAP_TAP: u8 = pairs::ENTRY;
        const FACTORY: Action = [0; 4];
        let mut port = FakeKeyboard::new(1);
        let at = |code| {
            let mut all = PLACES.iter();
            all.find(|place| place.1 == code).unwrap().0 * 4
        };
        let keys = |port: &FakeKeyboard, code| {
            let table = &port.blocks[&KEYS];
            <[u8; 4]>::try_from(&table[at(code)..at(code) + 4]).unwrap()
        };
        let sides = Setting::SnapTap(SnapPair::LeftRight);
        let mode = Setting::SnapTapMode(SnapPair::LeftRight);
        // Program producenta połączył A z Q, a W z S zostaje tak, jak było.
        for (code, entry) in [
            (0x04, [SNAP_TAP, 3, 0x04, 0x14]),
            (0x14, [SNAP_TAP, 3, 0x04, 0x14]),
            (0x1a, [SNAP_TAP, 4, 0x1a, 0x16]),
            (0x16, [SNAP_TAP, 4, 0x1a, 0x16]),
        ] {
            port.blocks.get_mut(&KEYS).unwrap()[at(code)..at(code) + 4].copy_from_slice(&entry);
        }
        save(&mut port, sides, Value::Toggle(true)).unwrap();
        for code in [0x04, 0x07] {
            assert_eq!(keys(&port, code), [SNAP_TAP, 3, 0x04, 0x07]);
        }
        assert_eq!(keys(&port, 0x14), FACTORY);
        let read = Terra.read(&mut port).unwrap();
        let other = Setting::SnapTapMode(SnapPair::ForwardBack);
        assert_eq!((read.number(mode), read.number(other)), (Some(0), Some(3)));
        assert_eq!(read.number(Setting::Key(0x04)), None);

        save(&mut port, mode, Value::Number(2)).unwrap();
        assert_eq!(keys(&port, 0x07), [SNAP_TAP, 2, 0x04, 0x07]);
        save(&mut port, sides, Value::Toggle(false)).unwrap();
        assert_eq!([keys(&port, 0x04), keys(&port, 0x07)], [FACTORY; 2]);
        assert_eq!(keys(&port, 0x1a), [SNAP_TAP, 4, 0x1a, 0x16]);
    }

    #[test]
    fn key_colours_are_followed_by_the_effect() {
        let mut port = FakeKeyboard::new(PER_KEY);
        let colour = Value::Colour(Rgb(1, 2, 3));
        save(&mut port, Setting::KeyColour(0x29), colour).unwrap();
        assert_eq!(port.blocks[&COLOURS][..4], [0, 1, 2, 3]);
        assert_eq!(port.writes(), [COLOURS + WRITE, LIGHTING + WRITE]);
        let plain = Terra.read(&mut FakeKeyboard::new(1)).unwrap();
        assert_eq!(plain.colour(Setting::KeyColour(0x29)), None);
    }

    #[test]
    fn a_stranger_that_speaks_the_same_frames_receives_no_write() {
        for (offset, value) in [(field::EFFECT, 0x80), (field::BRIGHTNESS, 200)] {
            let mut port = FakeKeyboard::new(1);
            port.blocks.get_mut(&LIGHTING).unwrap()[offset] = value;
            assert_eq!(Terra.read(&mut port), Err(Error::UnexpectedReply));
            assert!(Terra.restore_factory(&mut port).is_err());
            assert!(port.writes().is_empty());
        }
    }

    #[test]
    fn every_key_has_its_own_place() {
        let slots: HashSet<_> = PLACES.iter().map(|(slot, _)| slot).collect();
        let codes: HashSet<_> = PLACES.iter().map(|(_, code)| code).collect();
        assert_eq!((slots.len(), codes.len()), (80, 80));
        assert!(!codes.contains(&entries::FN));
    }
}
