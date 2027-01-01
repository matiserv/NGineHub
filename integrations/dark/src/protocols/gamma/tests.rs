use super::*;
use ngine_core::device::{Calibration, Step, Stroke, Value};
use std::collections::{BTreeMap, VecDeque};

/// Klawiatura w pamięci. Na każde polecenie odpowiada tak, jak czyta to
/// konfigurator, a po zapisie dokłada potwierdzenie z tym samym numerem.
struct FakeKeyboard {
    lighting: Data,
    travel: Data,
    /// Tabela, z której klawiatura rysuje klawisze.
    colours: BTreeMap<u8, [u8; 3]>,
    /// Ta sama tabela w pamięci trwałej i liczba jej kasowań.
    flash: BTreeMap<u8, [u8; 3]>,
    erased: usize,
    version: &'static [u8],
    parameters: BTreeMap<(u8, u8), [u8; 2]>,
    replies: VecDeque<Vec<u8>>,
    writes: Vec<(u8, Vec<u8>)>,
    has_fn_layers: bool,
    /// Kroki makr według adresu.
    macros: BTreeMap<u16, [u8; 4]>,
    gives_macros: bool,
    /// Pomiary przełączników i rodzaj, o który ostatnio zapytano.
    samples: Vec<u16>,
    sampled: Option<u8>,
    sampled_halves: Vec<u8>,
    truncate_half: Option<u8>,
}

impl FakeKeyboard {
    fn new() -> Self {
        let mut lighting = [0; DATA_SIZE];
        lighting[light::COLOUR..][..7].copy_from_slice(&[30, 20, 10, 0, 7, 8, 9]);
        lighting[light::FLAGS] = ON_BIT | DIRECTION_BIT;
        lighting[light::BRIGHTNESS] = 3;
        lighting[light::EFFECT] = 4;
        lighting[light::SPEED] = 2;
        let mut travel = [0; DATA_SIZE];
        travel[3..9].copy_from_slice(&[0xb0, 4, 100, 0, 50, 0]);
        let base = KEYS.iter().map(|&key| ((key, attribute::BASE), [key, 0]));
        Self {
            lighting,
            travel,
            colours: BTreeMap::new(),
            flash: BTreeMap::new(),
            erased: 0,
            version: b"App V1.0.7",
            parameters: base.collect(),
            replies: VecDeque::new(),
            writes: Vec::new(),
            has_fn_layers: true,
            macros: BTreeMap::new(),
            gives_macros: true,
            samples: vec![0; 178],
            sampled: None,
            sampled_halves: Vec::new(),
            truncate_half: None,
        }
    }

    /// Polecenia, które ustawiają tryb klawisza razem z jego danymi.
    fn function(&mut self, function: u16, attributes: &[u8], data: &[u8]) {
        let key = data[0];
        self.set(key, attribute::MODE, function);
        for (&attribute, &value) in attributes.iter().zip(&data[1..]) {
            self.set(key, attribute, value.into());
        }
    }

    fn macro_steps(&mut self, data: &mut [u8]) {
        let start = u16::from_le_bytes([data[1], data[2]]);
        let count = usize::from(data[3]);
        let is_write = data[0] == WRITE;
        let steps = data[4..].as_chunks_mut::<4>().0;
        for (address, step) in (start..).zip(steps).take(count) {
            if is_write {
                self.macros.insert(address, *step);
            } else {
                *step = self.macros.get(&address).copied().unwrap_or_default();
            }
        }
    }

    fn send_samples(&mut self, kind: u8, half: u8) {
        let half = &self.samples[usize::from(half - 1) * 89..][..89];
        let bytes: Vec<u8> = half.iter().flat_map(|value| value.to_le_bytes()).collect();
        let mut first = vec![1, kind];
        first.extend(&bytes[..58]);
        self.sampled = Some(kind);
        self.reply(0x12, &first);
        for rest in bytes[58..].chunks(60) {
            let mut report = vec![0; REPORT_SIZE - 1];
            report[..rest.len()].copy_from_slice(rest);
            self.replies.push_back(report);
        }
    }

    fn set(&mut self, key: u8, attribute: u8, value: u16) {
        self.parameters
            .insert((key, attribute), value.to_le_bytes());
    }

    fn get(&self, key: u8, attribute: u8) -> u16 {
        let value = self.parameters.get(&(key, attribute));
        u16::from_le_bytes(value.copied().unwrap_or_default())
    }

    fn reply(&mut self, command: u8, data: &[u8]) {
        let mut reply = vec![0; REPORT_SIZE - 1];
        reply[..3].copy_from_slice(&[MARK, 60, command | REPLY]);
        reply[HEADER..][..data.len()].copy_from_slice(data);
        self.replies.push_back(reply);
    }

    /// Polecenia zapisu bez danych, w kolejności wysłania.
    fn written(&self) -> Vec<u8> {
        self.writes.iter().map(|(command, _)| *command).collect()
    }

    fn unplug(&mut self) {
        self.colours = self.flash.clone();
        self.replies.clear();
    }

    fn table(&mut self, command: u8, data: &mut [u8]) {
        let is_write = data[0] == WRITE;
        let first = data[1..5].to_vec();
        let entries = data[1..TABLE_SIZE].as_chunks_mut::<4>().0;
        for (number, entry) in entries.iter_mut().enumerate() {
            let [key, attribute] = [entry[0], entry[1]];
            if !KEYS.contains(&key) && (command, key) != (KEY_COLOURS, FN_LIGHT) {
                // Tak samo decyduje firmware 1.0.7 pod adresem 0800D144,
                // także przy zwykłym odczycie.
                let ends = first == [0xfe; 4] || (number, *entry) == (1, [0xff; 4]);
                if command == KEY_COLOURS && ends {
                    self.flash = self.colours.clone();
                    self.erased += 1;
                }
                continue;
            }
            match (command, is_write) {
                (KEY_COLOURS, true) => {
                    let colour = entry[1..].try_into().unwrap();
                    self.colours.insert(key, colour);
                }
                (KEY_COLOURS, false) => {
                    let colour = self.colours.get(&key).copied();
                    entry[1..].copy_from_slice(&colour.unwrap_or_default());
                }
                (_, true) => {
                    let value = entry[2..].try_into().unwrap();
                    self.parameters.insert((key, attribute), value);
                }
                (_, false) => {
                    let value = self.get(key, attribute).to_le_bytes();
                    entry[2..].copy_from_slice(&value);
                }
            }
        }
    }
}

impl Port for FakeKeyboard {
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!((report.len(), report[0], report[1]), (REPORT_SIZE, 0, MARK));
        let (length, command) = (usize::from(report[2]), report[3]);
        let last = report[HEADER + length];
        let sum = 0x35 + 0x5c + length + usize::from(command) + usize::from(last);
        assert_eq!(report[4], sum as u8);
        let mut data = report[1 + HEADER..].to_vec();
        let is_write = match command {
            LIGHTING | TRAVEL | PARAMETERS | KEY_COLOURS | 0x20 => data[0] == WRITE,
            _ => !matches!(command, VERSION | 0x12),
        };
        if is_write {
            self.writes.push((command, data[..length].to_vec()));
        }
        match command {
            LIGHTING if is_write => {
                self.lighting[..LIGHTING_SIZE].copy_from_slice(&data[..LIGHTING_SIZE]);
            }
            LIGHTING => data = self.lighting.to_vec(),
            TRAVEL if is_write => self.travel[..TRAVEL_SIZE].copy_from_slice(&data[..TRAVEL_SIZE]),
            TRAVEL => data = self.travel.to_vec(),
            PARAMETERS if !self.has_fn_layers && matches!(data[2], 1..=3) => return Ok(()),
            PARAMETERS | KEY_COLOURS => self.table(command, &mut data),
            PAIRS => {
                for entry in data[1..length].as_chunks::<2>().0 {
                    let mode = self.get(entry[0], attribute::MODE) & !mode::FUNCTION;
                    self.set(entry[0], attribute::MODE, mode | mode::PAIR);
                    self.set(entry[0], attribute::PARTNER, entry[1].into());
                }
            }
            VERSION => {
                data = vec![0; DATA_SIZE];
                data[26..][..self.version.len()].copy_from_slice(self.version);
            }
            0x24 => self.function(3, &[9, 10, 19], &data[1..length]),
            0x25 => self.function(4, &[9, 19], &data[1..length]),
            0x26 => self.function(1, &[9, 10, 11, 12, 13, 14, 15, 16], &data[1..length]),
            0x28 => self.function(5, &[9], &data[1..length]),
            0x20 if !self.gives_macros && !is_write => return Ok(()),
            0x20 => self.macro_steps(&mut data),
            0x12 => {
                self.send_samples(data[0], data[1]);
                self.sampled_halves.push(data[1]);
                if self.truncate_half == Some(data[1]) {
                    self.replies.pop_back();
                }
                return Ok(());
            }
            SYSTEM => {}
            _ => panic!("nieznane polecenie {command:02x}"),
        }
        self.reply(command, &data);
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

fn gamma() -> Gamma {
    Gamma("test".into())
}

fn save(port: &mut FakeKeyboard, change: impl FnOnce(&mut Settings)) -> Settings {
    let before = gamma().read(port).unwrap();
    let mut after = before.clone();
    change(&mut after);
    port.writes.clear();
    gamma().write(port, &before, &after).unwrap();
    let saved = gamma().read(port).unwrap();
    saved.confirm(&before, &after).unwrap()
}

fn magnetic(key: u8, field: Magnetic) -> Setting {
    Setting::Magnetic(key.into(), field)
}

/// Zmiana taka jak na stronie: po każdej kontrolki dopasowują się do niej.
fn choose(stored: &Settings, draft: &mut Settings, setting: Setting, value: u32) {
    assert!(draft.set(setting, Value::Number(value)), "{setting:?}");
    *draft = gamma().reshape_from(stored, setting, draft.clone());
}

fn edit(port: &mut FakeKeyboard, changes: &[(Setting, u32)]) -> Settings {
    save(port, |draft| {
        let stored = draft.clone();
        for &(setting, value) in changes {
            choose(&stored, draft, setting, value);
        }
    })
}

const CTRL: u8 = 0xe0;
const DOWN: u32 = 0x100;

fn step(key: u8, number: u8) -> Setting {
    magnetic(key, Magnetic::Macro(number, Step::Event))
}

#[test]
fn the_checksum_matches_the_frames_of_the_vendor() {
    // Pytanie o wersję: 35 + 5C + 2 + 1 + FF, ucięte do bajtu.
    let version = report(VERSION, 2, &[0xff, 0xff]);
    assert_eq!(version[..7], [0, 0x5c, 2, 1, 0x93, 0xff, 0xff]);
    let system = report(SYSTEM, 4, &[0x61, 1, 0xff, 0xff]);
    assert_eq!(system[..5], [0, 0x5c, 4, 0, 0x94]);
}

#[test]
fn a_read_shows_everything_and_changes_nothing() {
    let mut port = FakeKeyboard::new();
    port.colours.insert(0x04, [1, 2, 3]);
    let settings = gamma().read(&mut port).unwrap();
    assert!(port.writes.is_empty());
    assert_eq!(port.erased, 0);
    assert_eq!(settings.details[0].1, "App V1.0.7");
    assert_eq!(settings.number(Setting::Effect), Some(4));
    assert_eq!(settings.colour(Setting::Colour(1)), Some(Rgb(10, 20, 30)));
    let key = settings.colour(Setting::KeyColour(0x04));
    assert_eq!(key, Some(Rgb(1, 2, 3)));
    assert_eq!(settings.number(Setting::ActuationPoint), Some(120));
    assert_eq!(settings.number(Setting::TopDeadZone), Some(10));
    assert_eq!(settings.number(Setting::BottomDeadZone), Some(5));
    let own = settings.number(magnetic(0x04, Magnetic::Actuation));
    assert_eq!(own, Some(120));
    assert_eq!(settings.number(Setting::LayerKey(0, 0x04)), Some(4));
    assert!(settings.value(Setting::LayerKey(3, 0x04)).is_some());
}

#[test]
fn lighting_keeps_the_colours_without_controls_and_can_be_turned_off() {
    let mut port = FakeKeyboard::new();
    let saved = save(&mut port, |draft| {
        assert!(draft.set(Setting::Effect, Value::Number(OFF)));
        assert!(draft.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3))));
    });
    assert_eq!(port.written(), [LIGHTING]);
    assert_eq!(saved.number(Setting::Effect), Some(OFF));
    let data = &port.writes[0].1;
    assert_eq!(data[..12], [1, 0, 0, 0, 0, 3, 2, 1, 0, 7, 8, 9]);
    assert_eq!(data[37..], [DIRECTION_BIT, 3, 4, 2, 0, 0, 0xff]);
    let saved = save(&mut port, |draft| {
        assert!(draft.set(Setting::Effect, Value::Number(PER_KEY.into())));
    });
    assert_eq!(saved.number(Setting::Effect), Some(PER_KEY.into()));
}

#[test]
fn only_the_changed_keys_are_sent() {
    let mut port = FakeKeyboard::new();
    save(&mut port, |draft| {
        let mute = Value::Number(media(0xe2));
        assert!(draft.set(Setting::LayerKey(0, 0x39), mute));
        assert!(draft.set(Setting::LayerKey(2, 0x3a), Value::Number(action(0x73, 9))));
        assert!(draft.set(Setting::KeyColour(0x29), Value::Colour(Rgb(9, 8, 7))));
    });
    assert_eq!(port.written(), [KEY_COLOURS, PARAMETERS]);
    let (_, colours) = &port.writes[0];
    assert_eq!(colours[..6], [1, 0x29, 9, 8, 7, 0xff]);
    let (_, keys) = &port.writes[1];
    assert_eq!(keys[..10], [1, 0x39, 0, 0xe2, 0x10, 0x3a, 2, 9, 0x73, 0]);
    assert_eq!(port.get(0x04, attribute::BASE), 4);
}

#[test]
fn fn_has_a_colour_of_its_own_but_no_action_to_take_away() {
    let mut port = FakeKeyboard::new();
    port.colours.insert(FN_LIGHT, [9, 8, 7]);
    let own = Setting::KeyColour(FN);
    let saved = save(&mut port, |draft| {
        assert_eq!(draft.colour(own), Some(Rgb(9, 8, 7)));
        assert!(draft.set(own, Value::Colour(Rgb(1, 2, 3))));
    });
    assert_eq!(port.written(), [KEY_COLOURS]);
    assert_eq!(port.writes[0].1[..6], [WRITE, FN_LIGHT, 1, 2, 3, 0xff]);
    assert_eq!(saved.number(Setting::LayerKey(0, FN)), None);
}

#[test]
fn one_switch_gets_its_own_point_and_the_shared_one_covers_the_rest() {
    let mut port = FakeKeyboard::new();
    save(&mut port, |draft| {
        let own = magnetic(0x1a, Magnetic::Actuation);
        assert!(draft.set(own, Value::Number(80)));
    });
    assert_eq!(port.written(), [PARAMETERS]);
    assert_eq!(port.get(0x1a, attribute::ACTUATION), 800);
    assert_eq!(port.get(0x1a, attribute::MODE), mode::OWN_POINT);
    assert_eq!(port.get(0x04, attribute::MODE), 0);

    let saved = save(&mut port, |draft| {
        assert!(draft.set(Setting::ActuationPoint, Value::Number(200)));
        assert!(draft.set(Setting::BottomDeadZone, Value::Number(21)));
    });
    assert_eq!(port.written(), [TRAVEL, PARAMETERS]);
    assert_eq!(
        port.writes[0].1,
        [1, 0, 0, 0xd0, 7, 100, 0, 210, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(port.get(0x1a, attribute::MODE), 0);
    let point = saved.number(magnetic(0x1a, Magnetic::Actuation));
    assert_eq!(point, Some(200));
}

#[test]
fn rapid_trigger_covers_all_keys_except_those_with_other_functions() {
    const DKS: u16 = 1;
    let mut port = FakeKeyboard::new();
    port.set(0x05, attribute::MODE, DKS);
    port.set(0x06, attribute::MODE, 0x0100);
    let saved = save(&mut port, |draft| {
        assert_eq!(draft.value(magnetic(0x05, Magnetic::Rapid)), None);
        assert_eq!(draft.value(Setting::LayerKey(0, 0x05)), None);
        assert_eq!(draft.value(magnetic(0x06, Magnetic::Rapid)), None);
        assert!(draft.set(Setting::RapidTrigger, Value::Toggle(true)));
        assert!(draft.set(Setting::RapidTriggerPress, Value::Number(50)));
        let own = magnetic(0x1a, Magnetic::Press);
        assert!(draft.set(own, Value::Number(10)));
    });
    assert_eq!(saved.is_on(magnetic(0x1a, Magnetic::Rapid)), Some(true));
    assert_eq!(port.get(0x1a, attribute::PRESS), 100);
    assert_eq!(port.get(0x07, attribute::PRESS), 500);
    assert_eq!(port.get(0x07, attribute::RELEASE), 300);
    assert_eq!(port.get(0x07, attribute::MODE), mode::RAPID);
    assert_eq!(port.get(0x05, attribute::MODE), DKS);
    assert_eq!(port.get(0x05, attribute::PRESS), 0);
    assert_eq!(port.get(0x06, attribute::MODE), 0x0100);

    save(&mut port, |draft| {
        assert!(draft.set(magnetic(0x07, Magnetic::Rapid), Value::Toggle(false)));
    });
    assert_eq!(port.get(0x07, attribute::MODE), 0);
    assert_eq!(port.get(0x1a, attribute::MODE), mode::RAPID);
}

#[test]
fn a_pair_joins_the_others_and_leaves_without_taking_them_away() {
    let mut port = FakeKeyboard::new();
    // Para strzałek ustawiona w konfiguratorze producenta.
    for (key, partner) in [(0x50, 0x4f), (0x4f, 0x50)] {
        port.set(key, attribute::MODE, mode::PAIR);
        port.set(key, attribute::PARTNER, partner);
    }
    port.set(0x04, attribute::MODE, mode::RAPID);
    let pair = Setting::SnapTap(SnapPair::LeftRight);
    save(&mut port, |draft| {
        assert!(draft.set(pair, Value::Toggle(true)));
    });
    assert_eq!(port.written(), [PAIRS, SYSTEM]);
    assert_eq!(
        port.writes[0].1,
        [1, 0x50, 0x4f, 0x4f, 0x50, 0x04, 0x07, 0x07, 0x04]
    );
    assert_eq!(port.writes[1].1, [0x61, 1, 0xff, 0xff]);
    save(&mut port, |draft| {
        assert_eq!(draft.is_on(pair), Some(true));
        assert!(draft.set(pair, Value::Toggle(false)));
    });
    assert_eq!(port.written(), [PAIRS, SYSTEM, PARAMETERS]);
    assert_eq!(port.get(0x04, attribute::MODE), mode::RAPID);
    assert_eq!(port.get(0x07, attribute::MODE), 0);
    assert_eq!(port.get(0x50, attribute::MODE), mode::PAIR);
}

#[test]
fn a_change_made_on_the_keyboard_stops_the_save() {
    let mut port = FakeKeyboard::new();
    let before = gamma().read(&mut port).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::Brightness, Value::Number(1)));
    port.lighting[light::EFFECT] = 9;
    let refused = gamma().write(&mut port, &before, &after);
    assert_eq!(refused, Err(Error::ChangedMeanwhile));
    assert!(port.writes.is_empty());
}

#[test]
fn an_older_firmware_without_fn_layers_still_shows_the_rest() {
    let mut port = FakeKeyboard::new();
    port.has_fn_layers = false;
    let settings = gamma().read(&mut port).unwrap();
    assert!(settings.value(Setting::LayerKey(0, 0x04)).is_some());
    assert_eq!(settings.value(Setting::LayerKey(1, 0x04)), None);
    assert_eq!(settings.number(Setting::ActuationPoint), Some(120));
}

#[test]
fn replies_out_of_range_never_lead_to_a_write() {
    let mut port = FakeKeyboard::new();
    let before = gamma().read(&mut port).unwrap();
    port.travel[4] = 0xff;
    let refused = gamma().write(&mut port, &before, &before);
    assert_eq!(refused, Err(Error::UnexpectedReply));
    assert_eq!(
        gamma().restore_factory(&mut port),
        Err(Error::UnexpectedReply)
    );
    assert!(port.writes.is_empty());
}

#[test]
fn the_factory_reset_is_sent_once() {
    let mut port = FakeKeyboard::new();
    gamma().restore_factory(&mut port).unwrap();
    assert_eq!(port.writes, [(SYSTEM, vec![0x11, 0xff, 0xff])]);
}

#[test]
fn every_key_is_listed_once_and_has_a_name() {
    use std::collections::HashSet;
    let keys: HashSet<_> = KEYS.iter().collect();
    assert_eq!(keys.len(), KEYS.len());
    assert!(KEYS.iter().all(|&key| key_name(key) != "?"));
    let actions = actions();
    let values: HashSet<_> = actions.iter().map(|choice| choice.value).collect();
    assert_eq!(values.len(), actions.len());
}

#[test]
fn every_key_function_is_sent_the_way_the_vendor_sends_it() {
    let function = magnetic(0x05, Magnetic::Function);
    let stroke = |number, part| magnetic(0x05, Magnetic::Dks(number, part));
    let mut port = FakeKeyboard::new();
    let saved = edit(
        &mut port,
        &[
            (function, functions::DKS.into()),
            (stroke(1, Stroke::Moment), 0x1f),
            (stroke(2, Stroke::Key), CTRL.into()),
            (stroke(2, Stroke::Moment), 0x80),
        ],
    );
    assert_eq!(
        port.writes,
        [(
            0x26,
            vec![1, 5, 5, CTRL, 0, 0, 0x1f, 0x80, 0, 0, 0x78, 0x05]
        )]
    );
    assert_eq!(saved.number(stroke(1, Stroke::Moment)), Some(0x1f));
    // Zmiana jednego pola wysyła całość razem z resztą odczytaną z klawiatury.
    edit(&mut port, &[(stroke(2, Stroke::Moment), 0x04)]);
    assert_eq!(port.writes[0].1[6..10], [0x1f, 0x04, 0, 0]);

    let changes = [
        (function, functions::MOD_TAP.into()),
        (magnetic(0x05, Magnetic::HoldKey), CTRL.into()),
        (magnetic(0x05, Magnetic::HoldTime), 150),
    ];
    edit(&mut port, &changes);
    assert_eq!(port.writes, [(0x24, vec![1, 5, CTRL, 5, 15])]);

    let changes = [
        (function, functions::TOGGLE.into()),
        (magnetic(0x05, Magnetic::Output), 0x1a),
    ];
    edit(&mut port, &changes);
    assert_eq!(port.writes, [(0x25, vec![1, 5, 0x1a, 20])]);

    edit(&mut port, &[(function, functions::END.into())]);
    assert_eq!(port.writes, [(0x28, vec![1, 5, 5])]);

    let saved = edit(&mut port, &[(function, functions::NONE.into())]);
    assert_eq!(port.written(), [PARAMETERS]);
    assert_eq!(port.get(0x05, attribute::MODE), 0);
    assert!(saved.value(Setting::LayerKey(0, 0x05)).is_some());
}

#[test]
fn a_time_between_the_steps_of_the_slider_survives_other_changes() {
    let mut port = FakeKeyboard::new();
    port.set(0x05, attribute::MODE, functions::MOD_TAP);
    port.set(0x05, attribute::OUTPUTS, 5);
    port.set(0x05, attribute::TIME, 200);
    edit(&mut port, &[(magnetic(0x05, Magnetic::TapKey), 6)]);
    assert_eq!(port.writes, [(0x24, vec![1, 5, 5, 6, 200])]);
}

#[test]
fn undoing_a_function_brings_back_what_it_had_hidden() {
    let mut port = FakeKeyboard::new();
    port.set(0x05, attribute::BASE, 0x06);
    let stored = gamma().read(&mut port).unwrap();
    let mut draft = stored.clone();
    let function = magnetic(0x05, Magnetic::Function);
    choose(&stored, &mut draft, function, functions::DKS.into());
    assert_eq!(draft.value(Setting::LayerKey(0, 0x05)), None);
    assert_eq!(draft.value(magnetic(0x05, Magnetic::Actuation)), None);
    assert!(draft.value(Setting::LayerKey(1, 0x05)).is_some());
    choose(&stored, &mut draft, function, functions::NONE.into());
    assert_eq!(draft, stored);
}

#[test]
fn a_key_in_a_pair_has_no_other_function() {
    let mut port = FakeKeyboard::new();
    let stored = gamma().read(&mut port).unwrap();
    let mut draft = stored.clone();
    let pair = Setting::SnapTap(SnapPair::LeftRight);
    let function = magnetic(0x04, Magnetic::Function);
    choose(&stored, &mut draft, function, functions::DKS.into());
    assert_eq!(draft.value(pair), None);
    choose(&stored, &mut draft, function, functions::NONE.into());
    assert_eq!(draft, stored);
    assert!(draft.set(pair, Value::Toggle(true)));
    draft = gamma().reshape_from(&stored, pair, draft);
    assert_eq!(draft.value(function), None);
    assert!(draft.set(pair, Value::Toggle(false)));
    assert_eq!(gamma().reshape_from(&stored, pair, draft), stored);
}

#[test]
fn a_function_the_panel_does_not_know_stays() {
    const MULTI: u16 = 2;
    let mut port = FakeKeyboard::new();
    port.set(0x05, attribute::MODE, MULTI);
    port.set(0x05, attribute::OUTPUTS, 0x1a);
    port.set(0x06, attribute::MODE, 0x0100 | MULTI);
    let saved = edit(&mut port, &[(Setting::ActuationPoint, 200)]);
    let function = magnetic(0x05, Magnetic::Function);
    assert_eq!(saved.number(function), Some(MULTI.into()));
    assert_eq!(saved.value(magnetic(0x06, Magnetic::Function)), None);
    assert_eq!(port.get(0x05, attribute::MODE), MULTI);
    assert_eq!(port.get(0x05, attribute::OUTPUTS), 0x1a);
}

#[test]
fn a_macro_always_lets_go_of_its_keys() {
    let mut port = FakeKeyboard::new();
    let function = magnetic(0x05, Magnetic::Function);
    let saved = edit(
        &mut port,
        &[
            (function, functions::MACRO.into()),
            (step(0x05, 1), DOWN | u32::from(CTRL)),
            (step(0x05, 2), DOWN | 0x06),
            (magnetic(0x05, Magnetic::Macro(1, Step::Pause)), 300),
        ],
    );
    let steps: Vec<_> = (1..=5).map(|n| saved.number(step(0x05, n))).collect();
    let released = [Some(0x06), Some(u32::from(CTRL)), Some(0)];
    assert_eq!(steps[..2], [Some(DOWN | 0xe0), Some(DOWN | 0x06)]);
    assert_eq!(steps[2..], released);
    let (command, data) = &port.writes[0];
    assert_eq!((*command, data.len()), (0x20, 60));
    assert_eq!(data[..4], [1, 0, 1, 4]);
    assert_eq!(data[4..12], [CTRL, 0, 0x2c, 0x81, 6, 0, 50, 0x80]);
    assert_eq!(
        data[12..24],
        [6, 0, 50, 0x10, CTRL, 0, 50, 0x10, 0, 0, 0, 0x80]
    );
    let (command, data) = &port.writes[1];
    assert_eq!(*command, PARAMETERS);
    assert_eq!(data[..13], [1, 5, 8, 6, 0, 5, 17, 0, 1, 5, 18, 4, 0]);
    // Zamiana klawisza zmienia też jego puszczenie.
    let mut draft = saved.clone();
    choose(&saved, &mut draft, step(0x05, 2), DOWN | 0x19);
    let steps: Vec<_> = (2..=5).map(|n| draft.number(step(0x05, n))).collect();
    assert_eq!(steps[1..], [Some(0x19), Some(u32::from(CTRL)), Some(0)]);
    // Skrócenie makra nie może zostawić wciśniętego klawisza.
    let saved = edit(&mut port, &[(step(0x05, 3), 0)]);
    assert_eq!(saved.number(step(0x05, 4)), Some(CTRL.into()));
}

#[test]
fn macros_get_separate_places_and_keep_their_exact_pauses() {
    let mut port = FakeKeyboard::new();
    // Konfigurator zapisał jedno makro i dał je dwóm klawiszom.
    for (address, code, flags) in [(0x0100, 7, 0x80), (0x0101, 7, 0x10)] {
        port.macros.insert(address, [code, 0, 33, flags]);
    }
    for key in [0x05, 0x06] {
        port.set(key, attribute::MODE, functions::MACRO);
        port.set(key, attribute::MACRO_START, 0x0100);
        port.set(key, attribute::MACRO_COUNT, 2);
    }
    let changes = [
        (step(0x05, 3), DOWN | 0x08),
        (magnetic(0x09, Magnetic::Function), functions::MACRO.into()),
    ];
    edit(&mut port, &changes);
    assert_eq!(port.get(0x09, attribute::MACRO_START), 0x0120);
    assert_eq!(port.get(0x05, attribute::MACRO_START), 0x0140);
    assert_eq!(port.get(0x06, attribute::MACRO_START), 0x0100);
    assert_eq!(port.macros[&0x0100], [7, 0, 33, 0x80]);
    assert_eq!(port.macros[&0x0140], [7, 0, 33, 0x80]);
    assert_eq!(port.get(0x05, attribute::MACRO_COUNT), 4);
}

#[test]
fn a_full_memory_stops_the_save_before_anything_is_sent() {
    let mut port = FakeKeyboard::new();
    let before = gamma().read(&mut port).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::Brightness, Value::Number(1)));
    for &key in &KEYS[..8] {
        let function = magnetic(key, Magnetic::Function);
        choose(&before, &mut after, function, functions::MACRO.into());
    }
    let refused = gamma().write(&mut port, &before, &after);
    assert_eq!(refused, Err(Error::NoRoom));
    assert!(port.writes.is_empty());
}

#[test]
fn a_long_macro_fits_in_its_place() {
    let mut port = FakeKeyboard::new();
    let mut changes = vec![(magnetic(0x05, Magnetic::Function), functions::MACRO.into())];
    changes.extend((1..=16).map(|n| (step(0x05, n), DOWN | u32::from(KEYS[usize::from(n)]))));
    let saved = edit(&mut port, &changes);
    assert_eq!(port.get(0x05, attribute::MACRO_COUNT), 32);
    assert_eq!(port.written(), [0x20, 0x20, 0x20, PARAMETERS]);
    let steps: Vec<_> = (1..=32)
        .filter_map(|n| saved.number(step(0x05, n)))
        .collect();
    assert_eq!(steps.iter().filter(|step| **step > DOWN).count(), 16);
    assert!(steps[31] < DOWN && steps[31] != 0);
    assert_eq!(port.macros.keys().next_back(), Some(&0x011f));
}

#[test]
fn macros_need_a_keyboard_that_gives_them_back() {
    let mut port = FakeKeyboard::new();
    port.gives_macros = false;
    port.set(0x05, attribute::MODE, functions::MACRO);
    let mut settings = gamma().read(&mut port).unwrap();
    let wanted = Value::Number(functions::MACRO.into());
    assert!(!settings.set(magnetic(0x04, Magnetic::Function), wanted));
    let function = settings.number(magnetic(0x05, Magnetic::Function));
    assert_eq!(function, Some(functions::MACRO.into()));
    assert_eq!(settings.value(step(0x05, 1)), None);
}

#[test]
fn the_travel_preview_reads_the_switch_of_the_chosen_key() {
    let mut port = FakeKeyboard::new();
    let sensors = gamma().sensors().unwrap();
    // Escape jest w pierwszej połowie, a strzałka w prawo na końcu drugiej.
    (port.samples[0], port.samples[147]) = (1900, 9000);
    assert_eq!((sensors.travel)(&mut port, 0x29), Ok(Some(50)));
    assert_eq!((sensors.travel)(&mut port, 0x4f), Ok(Some(100)));
    assert_eq!((sensors.travel)(&mut port, 0x04), Ok(Some(0)));
    assert_eq!((sensors.travel)(&mut port, 0x68), Err(Error::OtherModel));
    assert_eq!(port.sampled, Some(2));
    assert!(port.writes.is_empty());
}

#[test]
fn calibration_waits_for_every_key_and_always_ends() {
    use crate::protocols::Calibrating;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Shared(Arc<Mutex<FakeKeyboard>>);

    impl Port for Shared {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            self.0.lock().unwrap().send_output(report)
        }
        fn input(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
            self.0.lock().unwrap().input(wait)
        }
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }
        fn pause(&mut self, _: Duration) {}
    }

    let keyboard = Shared(Arc::new(Mutex::new(FakeKeyboard::new())));
    let set = |place: usize, value| keyboard.0.lock().unwrap().samples[place] = value;
    let mut calibration = Calibrating::start(
        keyboard.clone(),
        gamma().sensors().unwrap(),
        "calibration-test".into(),
    )
    .unwrap();
    assert_eq!(calibration.remaining().unwrap().len(), 87);
    // 200 i więcej to klawisz w połowie drogi.
    set(0, 200);
    set(1, 199);
    set(142, 1);
    let left = calibration.remaining().unwrap();
    assert_eq!(left.len(), 85);
    assert!(left.contains(&0x29) && !left.contains(&0x3a) && !left.contains(&0xf0));
    // Puszczony klawisz nie wraca na listę.
    set(1, 0);
    assert_eq!(calibration.remaining().unwrap().len(), 85);
    (0..178).for_each(|place| set(place, 50));
    assert!(calibration.remaining().unwrap().is_empty());
    drop(calibration);
    let keyboard = keyboard.0.lock().unwrap();
    let start_and_stop = [
        (SYSTEM, vec![0x0c, 0xff, 0xff]),
        (SYSTEM, vec![0x0d, 0xff, 0xff]),
    ];
    assert_eq!(keyboard.writes, start_and_stop);
    assert_eq!(keyboard.sampled, Some(6));
}

#[test]
fn saved_key_colours_survive_unplugging_and_erase_the_memory_once() {
    for count in [1, 2, 14, 15, 29, KEYS.len()] {
        let mut port = FakeKeyboard::new();
        let picked = Rgb(count as u8, 2, 3);
        save(&mut port, |draft| {
            for &key in &KEYS[..count] {
                assert!(draft.set(Setting::KeyColour(key), Value::Colour(picked)));
            }
        });
        assert_eq!(port.erased, 1, "{count}");
        port.unplug();
        let settings = gamma().read(&mut port).unwrap();
        for (index, &key) in KEYS.iter().enumerate() {
            let expected = if index < count { picked } else { Rgb(0, 0, 0) };
            assert_eq!(settings.colour(Setting::KeyColour(key)), Some(expected));
        }
    }
}

/// Każda liczba zmienionych klawiszy, także jeden i piętnaście, czyli pakiet
/// z jednym klawiszem na końcu.
#[test]
fn live_frames_never_touch_the_permanent_memory() {
    use crate::protocols::retention::Board as _;
    let mut port = FakeKeyboard::new();
    port.colours.insert(KEYS[3], [9, 8, 7]);
    port.flash = port.colours.clone();
    let board = live::Board::identify(&mut port).unwrap();
    let own = board.stored(&mut port).unwrap().unwrap();
    let mut shown = own.clone();
    board.show(&mut port, &shown, None).unwrap();
    for changed in 1..=shown.len() {
        let mut frame = shown.clone();
        // Biel to same FF, tak jak wypełnienie pakietu.
        frame[..changed].fill(match changed % 2 {
            0 => Rgb(0xff, 0xff, 0xff),
            _ => Rgb(0xfe, 0xfe, 0xfe),
        });
        board.show(&mut port, &frame, Some(&shown)).unwrap();
        assert_eq!(board.stored(&mut port).unwrap().unwrap(), frame);
        shown = frame;
    }
    assert_eq!(port.erased, 0);
    port.unplug();
    assert_eq!(board.stored(&mut port).unwrap().unwrap(), own);
}

#[test]
fn only_the_firmware_we_have_read_skips_the_unplug_test() {
    use crate::protocols::retention::Board as _;
    let id = "firmware versions";
    let sessions = live::Board::sessions();
    for (version, is_known) in [
        (&b"App V1.0.6"[..], true),
        (b"App V1.0.7", true),
        (b"App V1.0.5", false),
        (b"App V1.0.71", false),
        (b"App V1.1.0", false),
    ] {
        let mut port = FakeKeyboard::new();
        port.version = version;
        let board = live::Board::identify(&mut port).unwrap();
        for ready in [false, true] {
            sessions.observe(id, &board, ready);
            assert_eq!(sessions.state(id).unwrap().live(), is_known && ready);
        }
        assert_eq!(Gamma(id.into()).paints_live(), is_known);
    }
}

/// Kolory, które zostały po próbie i animacji, mają być kolorami użytkownika.
#[test]
fn live_colours_send_only_changes_and_never_hide_the_choice_of_the_user() {
    use crate::protocols::retention::Board as _;
    let mut port = FakeKeyboard::new();
    port.colours.insert(KEYS[0], [1, 2, 3]);
    port.colours.insert(FN_LIGHT, [4, 5, 6]);
    let board = live::Board::identify(&mut port).unwrap();
    assert_eq!(board.version, "App V1.0.7");
    assert!(!board.is_ready(&mut port).unwrap());
    port.lighting[light::EFFECT] = PER_KEY;
    assert!(board.is_ready(&mut port).unwrap());
    port.lighting[light::BRIGHTNESS] = 0;
    assert!(!board.is_ready(&mut port).unwrap());
    port.lighting[light::BRIGHTNESS] = 2;

    let own = board.stored(&mut port).unwrap().unwrap();
    assert_eq!(own.len(), board.shape().spots().len());
    assert_eq!((own[0], own[86]), (Rgb(1, 2, 3), Rgb(4, 5, 6)));
    let mut frame = vec![Rgb(7, 7, 7); own.len()];
    board.show(&mut port, &frame, None).unwrap();
    assert_eq!(port.written(), [KEY_COLOURS; 7]);
    assert_eq!(board.stored(&mut port).unwrap().unwrap(), frame);
    port.writes.clear();
    let shown = frame.clone();
    frame[86] = Rgb(8, 8, 8);
    board.show(&mut port, &frame, Some(&shown)).unwrap();
    assert_eq!(port.written(), [KEY_COLOURS]);
    // Dwa wpisy, bo pakiet z jednym klawiszem zapisałby klatkę na stałe.
    let twice = [FN_LIGHT, 8, 8, 8, FN_LIGHT, 8, 8, 8, 0xff];
    assert_eq!(port.writes[0].1[1..10], twice);
    assert!(board.show(&mut port, &frame[1..], None).is_err());

    // Strona pokazuje i zapisuje kolory użytkownika, a nie klatkę.
    let family = Gamma("live colours".into());
    let sessions = live::Board::sessions();
    sessions.observe(&family.0, &board, true);
    sessions.keep(&family.0, Some(own));
    let before = family.read(&mut port).unwrap();
    let first = Setting::KeyColour(KEYS[0]);
    assert_eq!(before.colour(first), Some(Rgb(1, 2, 3)));
    let mut after = before.clone();
    assert!(after.set(first, Value::Colour(Rgb(9, 9, 9))));
    family.write(&mut port, &before, &after).unwrap();
    let saved = family.read(&mut port).unwrap();
    assert_eq!(
        saved.confirm(&before, &after).unwrap().colour(first),
        Some(Rgb(9, 9, 9))
    );
    assert_eq!(sessions.own(&family.0).unwrap()[0], Rgb(9, 9, 9));
    // Zapis w trakcie animacji utrwala kolory użytkownika, a nie klatkę.
    assert_eq!(port.erased, 1);
    port.unplug();
    let kept = board.stored(&mut port).unwrap().unwrap();
    assert_eq!(Some(kept), sessions.own(&family.0));
}

#[test]
fn analogue_scan_batches_switches_and_drops_incomplete_halves() {
    use axes::Selection;
    let mut board = FakeKeyboard::new();
    board.samples[0] = 1900;
    board.samples[147] = 4200;
    let group = Selection::new([41, 79, 0, 26, 4, 22, 7, 0, 0, 0]).unwrap();
    let sample = group.poll(&mut board).unwrap();
    assert_eq!(&sample[..3], &[32768, 65535, 0]);
    assert_eq!(board.sampled_halves, [1, 2]);
    assert_eq!(board.sampled, Some(2));
    board.samples.fill(0);
    assert_eq!(group.poll(&mut board), Ok([0; 10]));
    board.truncate_half = Some(2);
    assert_eq!(group.poll(&mut board), Err(Error::UnexpectedReply));
    board.sampled_halves.clear();
    let one = Selection::new([41, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(one.poll(&mut board), Ok([0; 10]));
    assert_eq!(board.sampled_halves, [1]);
    assert!(board.writes.is_empty());
    assert!(Selection::new([0; 10]).is_err());
    assert!(Selection::new([0xf0; 10]).is_err());
}
