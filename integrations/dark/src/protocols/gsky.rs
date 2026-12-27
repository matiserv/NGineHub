//! ALU87 z trzema profilami w pamięci (342D:E40F i E410). Zapis jest trwały
//! od razu, więc nie nadaje się do efektów na żywo.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Error, Input, Origin, Profiles, Setting, Settings, Storage, Topic, Unit, key_name,
    },
    t,
};

use super::{Family, port::Port};

const REPORT: u8 = 0x07;
const REPORT_SIZE: usize = 256;
/// Klawiatura potrzebuje około 20 ms, czasem kilku prób.
const REPLY_DELAY: Duration = Duration::from_millis(40);
const REPLY_ATTEMPTS: usize = 6;
const PROFILES: u8 = 3;
/// Tyle opisów klawiszy mieści się w jednej warstwie.
const SLOTS: usize = 96;

/// Odczyt ma ten sam numer co zapis i ustawiony najwyższy bit.
#[derive(Clone, Copy)]
enum Command {
    ActiveProfile = 0x01,
    Lighting = 0x02,
    Keys = 0x03,
    Timing = 0x0b,
}

/// Położenie pól liczone od numeru polecenia.
mod field {
    pub const EFFECT: usize = 8;
    pub const BRIGHTNESS: usize = 9;
    pub const SPEED: usize = 23;
    pub const MULTICOLOUR: usize = 37;
    pub const DIRECTION: usize = 51;
    pub const KEY_COLOURS: usize = 52;
    pub const RED: usize = 58;
    pub const GREEN: usize = 66;
    pub const BLUE: usize = 74;
    pub const KEY_CODES: usize = 7;
    pub const KEY_KINDS: usize = 7 + super::SLOTS;
    pub const BATTERY: usize = 3;
}

const MULTICOLOUR: u8 = 8;
const PER_KEY: u32 = 14;
const EFFECT_COUNT: u8 = 15;

pub struct Gsky {
    pub iso: bool,
    pub wireless: bool,
}
pub mod receiver;

/// Zawartość raportu bez jego numeru.
type Record = Vec<u8>;

fn ask(port: &mut dyn Port, command: Command, arguments: &[u8]) -> Result<Record, Error> {
    let code = command as u8 | 0x80;
    let mut request = vec![0; REPORT_SIZE];
    request[..2].copy_from_slice(&[REPORT, code]);
    request[2..2 + arguments.len()].copy_from_slice(arguments);
    port.send_feature(&request)?;
    for _ in 0..REPLY_ATTEMPTS {
        port.pause(REPLY_DELAY);
        let reply = port.feature(REPORT, REPORT_SIZE)?;
        let ours =
            reply.len() == REPORT_SIZE && reply[1] == code && reply[2..].starts_with(arguments);
        if ours {
            return Ok(reply[1..].to_vec());
        }
    }
    Err(Error::UnexpectedReply)
}

fn store(port: &mut dyn Port, command: Command, record: &[u8]) -> Result<(), Error> {
    let mut report = vec![REPORT];
    report.extend(record);
    report[1] = command as u8;
    port.send_feature(&report)?;
    port.pause(REPLY_DELAY);
    Ok(())
}

fn active_profile(port: &mut dyn Port) -> Result<u8, Error> {
    let number = ask(port, Command::ActiveProfile, &[])?[1];
    if (1..=PROFILES).contains(&number) {
        Ok(number)
    } else {
        Err(Error::UnexpectedReply)
    }
}

fn effect(lighting: &Record) -> Result<usize, Error> {
    let effect = lighting[field::EFFECT];
    if effect < EFFECT_COUNT {
        Ok(effect.into())
    } else {
        Err(Error::UnexpectedReply)
    }
}

/// Warstwa zwykła i warstwa z klawiszem Fn.
struct Layers([Record; 2]);

impl Layers {
    fn read(port: &mut dyn Port, profile: u8) -> Result<Self, Error> {
        Ok(Self([
            ask(port, Command::Keys, &[profile, 1])?,
            ask(port, Command::Keys, &[profile, 2])?,
        ]))
    }

    fn action(&self, layer: usize, slot: usize) -> u32 {
        let keys = &self.0[layer];
        action(keys[field::KEY_KINDS + slot], keys[field::KEY_CODES + slot])
    }

    fn assign(&mut self, layer: usize, slot: usize, action: u32) {
        let keys = &mut self.0[layer];
        keys[field::KEY_KINDS + slot] = (action >> 8) as u8;
        keys[field::KEY_CODES + slot] = action as u8;
    }

    /// Klawiatura potwierdza zapis warstwy zwykłej, ale zapomina go, jeśli
    /// zaraz potem nie dostanie warstwy Fn.
    fn store(&self, port: &mut dyn Port) -> Result<(), Error> {
        for layer in &self.0 {
            // Za tabelą w odpowiedzi zostają resztki poprzedniego raportu.
            let mut record = layer.clone();
            record[field::KEY_KINDS + SLOTS..].fill(0);
            store(port, Command::Keys, &record)?;
        }
        Ok(())
    }
}

impl Family for Gsky {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let profile = active_profile(port)?;
        let lighting = ask(port, Command::Lighting, &[profile])?;
        let layers = Layers::read(port, profile)?;
        let mut settings = describe_lighting(&lighting)?;
        let actions = actions();
        for &(slot, code) in keys(self.iso) {
            let input = |layer| Input::choice(layers.action(layer, slot.into()), &actions);
            settings = settings
                .with(Setting::Key(code), input(0))
                .with(Setting::FnKey(code), input(1));
        }
        settings.profiles = Some(Profiles {
            active: profile,
            count: PROFILES,
        });
        if self.wireless {
            let level = ask(port, Command::Timing, &[])?[field::BATTERY];
            settings.battery_percent = (level <= 100).then_some(level);
        }
        Ok(settings)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let profile = active_profile(port)?;
        // Inny profil niż na stronie dostałby zmiany, których nikt dla niego nie wybrał.
        if before.profiles.is_some_and(|shown| shown.active != profile) {
            return Err(Error::ChangedMeanwhile);
        }
        let changed = after.changed_from(before);
        if changed.iter().any(|own| own.topic() == Topic::Lighting) {
            let old = ask(port, Command::Lighting, &[profile])?;
            let mut lighting = old.clone();
            apply_lighting(&mut lighting, before, after)?;
            if lighting != old {
                store(port, Command::Lighting, &lighting)?;
            }
        }

        let is_key = |setting: &Setting| matches!(setting, Setting::Key(_) | Setting::FnKey(_));
        if !changed.iter().any(is_key) {
            return Ok(());
        }
        let mut layers = Layers::read(port, profile)?;
        for &(slot, code) in keys(self.iso) {
            for (layer, setting) in [Setting::Key(code), Setting::FnKey(code)]
                .into_iter()
                .enumerate()
            {
                if let Some(action) = after.number(setting).filter(|_| changed.contains(&setting)) {
                    layers.assign(layer, slot.into(), action);
                }
            }
        }
        layers.store(port)
    }

    fn select_profile(&self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        // Numer 255 kasuje pamięć, dlatego zakres sprawdzamy tuż przed wysłaniem.
        if !(1..=PROFILES).contains(&number) {
            return Err(Error::UnexpectedReply);
        }
        let mut record = vec![0; REPORT_SIZE - 1];
        record[1] = number;
        store(port, Command::ActiveProfile, &record)?;
        if active_profile(port)? == number {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }
}

fn describe_lighting(lighting: &Record) -> Result<Settings, Error> {
    let effect = effect(lighting)?;
    let field = |offset: usize| u32::from(lighting[offset]);
    let colour = Rgb(
        lighting[field::RED],
        lighting[field::GREEN],
        lighting[field::BLUE],
    );
    Ok(Settings::new(Storage::Device, Origin::Device)
        .with(Setting::Effect, Input::choice(effect as u32, &effects()))
        .with(
            Setting::Brightness,
            Input::range(field(field::BRIGHTNESS + effect), 0..=4, 1, Unit::Level),
        )
        .with(
            Setting::Speed,
            // W pamięci 1 oznacza najszybciej, a 5 najwolniej.
            Input::range(
                6 - field(field::SPEED + effect).clamp(1, 5),
                1..=5,
                1,
                Unit::Level,
            ),
        )
        .with(
            Setting::Direction,
            Input::choice(field(field::DIRECTION), &directions()),
        )
        .with(
            Setting::RandomColour,
            Input::Toggle(lighting[field::MULTICOLOUR + effect] == MULTICOLOUR),
        )
        .with(Setting::Colour(1), Input::Colour(colour)))
}

/// Jasność, tempo i barwy każdy efekt pamięta osobno. Sam efekt mógł się
/// zmienić poza panelem, więc bez wyboru użytkownika zostaje taki, jaki jest.
fn apply_lighting(lighting: &mut Record, before: &Settings, after: &Settings) -> Result<(), Error> {
    let shown = before.number(Setting::Effect);
    let chosen = after.number(Setting::Effect);
    if chosen == shown {
        // Suwaki na stronie należą do innego efektu niż ten, który teraz świeci.
        if shown != Some(effect(lighting)? as u32) {
            return Err(Error::ChangedMeanwhile);
        }
    } else if let Some(chosen) = chosen {
        lighting[field::EFFECT] = chosen as u8;
        if chosen != PER_KEY {
            lighting[field::KEY_COLOURS] = 0;
        } else if lighting[field::KEY_COLOURS] == 0 {
            lighting[field::KEY_COLOURS] = 1;
        }
    }
    let effect = effect(lighting)?;
    for setting in after.changed_from(before) {
        let number = after.number(setting).unwrap_or_default() as u8;
        match setting {
            Setting::Brightness => lighting[field::BRIGHTNESS + effect] = number,
            Setting::Speed => lighting[field::SPEED + effect] = 6 - number,
            Setting::Direction => lighting[field::DIRECTION] = number,
            Setting::RandomColour => {
                let many = after.is_on(setting) == Some(true);
                lighting[field::MULTICOLOUR + effect] = if many { MULTICOLOUR } else { 0 };
            }
            Setting::Colour(1) => {
                let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                lighting[field::RED] = red;
                lighting[field::GREEN] = green;
                lighting[field::BLUE] = blue;
            }
            _ => {}
        }
    }
    Ok(())
}

fn effects() -> Arc<[Choice]> {
    Choice::list(&[
        (5, t!("device.light.static")),
        (3, t!("device.light.breathing")),
        (0, t!("device.light.waves")),
        (6, t!("device.light.spiral")),
        (1, t!("device.light.spectrum")),
        (2, t!("device.light.random")),
        (7, t!("device.light.stars")),
        (4, t!("device.light.press_on")),
        (8, t!("device.light.river")),
        (9, t!("device.light.ripples")),
        (10, t!("device.light.trigger")),
        (11, t!("device.light.discharge")),
        (12, t!("device.light.sine")),
        (13, t!("device.light.rain")),
        (PER_KEY, t!("device.light.per_key")),
    ])
}

fn directions() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.direction.right")),
        (1, t!("device.direction.left")),
        (3, t!("device.direction.up")),
        (2, t!("device.direction.down")),
    ])
}

const fn action(kind: u8, code: u8) -> u32 {
    (kind as u32) << 8 | code as u32
}

fn actions() -> Arc<[Choice]> {
    const KEY: u8 = 1;
    const MEDIA: u8 = 3;
    const MOUSE: u8 = 9;
    let special = [
        (action(0, 0), t!("device.key.disabled")),
        (action(MEDIA, 3), t!("device.key.volume_up")),
        (action(MEDIA, 4), t!("device.key.volume_down")),
        (action(MEDIA, 2), t!("device.key.mute")),
        (action(MEDIA, 1), t!("device.key.play")),
        (action(MEDIA, 7), t!("device.key.next")),
        (action(MEDIA, 6), t!("device.key.previous")),
        (action(MOUSE, 1), t!("device.key.left_click")),
        (action(MOUSE, 2), t!("device.key.right_click")),
        (action(MOUSE, 3), t!("device.key.middle_click")),
    ];
    let keys = COMMON_KEYS.iter().chain(ANSI).chain(ISO);
    let mut codes: Vec<u8> = keys.map(|&(_, code)| code).collect();
    codes.sort_unstable();
    codes.dedup();
    let keys = codes
        .into_iter()
        .map(|code| (action(KEY, code), key_name(code)));
    let all: Vec<_> = special.into_iter().chain(keys).collect();
    Choice::list(&all)
}

/// Miejsce w pamięci i kod HID klawisza.
type Place = (u8, u8);

fn keys(iso: bool) -> impl Iterator<Item = &'static Place> {
    COMMON_KEYS.iter().chain(if iso { ISO } else { ANSI })
}

const ANSI: &[Place] = &[(80, 0x31)];
const ISO: &[Place] = &[(80, 0x32), (4, 0x64)];
/// Bez Fn, którego nie wolno zabrać.
#[rustfmt::skip]
const COMMON_KEYS: &[Place] = &[
    (0, 0x29), (6, 0x3a), (12, 0x3b), (18, 0x3c), (24, 0x3d), (30, 0x3e), (36, 0x3f),
    (42, 0x40), (48, 0x41), (54, 0x42), (60, 0x43), (66, 0x44), (72, 0x45), (78, 0x46),
    (84, 0x47), (90, 0x48), (1, 0x35), (7, 0x1e), (13, 0x1f), (19, 0x20), (25, 0x21),
    (31, 0x22), (37, 0x23), (43, 0x24), (49, 0x25), (55, 0x26), (61, 0x27), (67, 0x2d),
    (73, 0x2e), (79, 0x2a), (85, 0x49), (91, 0x4a), (87, 0x4b), (2, 0x2b), (8, 0x14),
    (14, 0x1a), (20, 0x08), (26, 0x15), (32, 0x17), (38, 0x1c), (44, 0x18), (50, 0x0c),
    (56, 0x12), (62, 0x13), (68, 0x2f), (74, 0x30), (86, 0x4c), (92, 0x4d), (93, 0x4e),
    (3, 0x39), (9, 0x04), (15, 0x16), (21, 0x07), (27, 0x09), (33, 0x0a), (39, 0x0b),
    (45, 0x0d), (51, 0x0e), (57, 0x0f), (63, 0x33), (69, 0x34), (75, 0x28), (5, 0xe1),
    (10, 0x1d), (16, 0x1b), (22, 0x06), (28, 0x19), (34, 0x05), (40, 0x11), (46, 0x10),
    (52, 0x36), (58, 0x37), (64, 0x38), (70, 0xe5), (76, 0x52), (11, 0xe0), (17, 0xe3),
    (23, 0xe2), (29, 0x2c), (65, 0xe6), (77, 0x65), (83, 0xe4), (89, 0x50), (95, 0x51),
    (82, 0x4f),
];

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::HashMap;

    /// Klawiatura w pamięci razem z opisaną pułapką warstwy zwykłej.
    struct FakeKeyboard {
        records: HashMap<Vec<u8>, Record>,
        pending: Option<(Vec<u8>, Record)>,
        reply: Vec<u8>,
        writes: Vec<u8>,
        profile: u8,
    }

    impl FakeKeyboard {
        fn new() -> Self {
            let mut records = HashMap::new();
            for profile in 1..=3 {
                let mut lighting = vec![0; REPORT_SIZE - 1];
                lighting[1] = profile;
                lighting[field::EFFECT] = 5;
                lighting[field::SPEED + 5] = 2;
                lighting[85] = 0x68;
                records.insert(vec![2, profile], lighting);
                for layer in [1, 2] {
                    let mut keys = vec![0; REPORT_SIZE - 1];
                    keys[1..3].copy_from_slice(&[profile, layer]);
                    for &(slot, code) in COMMON_KEYS {
                        keys[field::KEY_KINDS + usize::from(slot)] = 1;
                        keys[field::KEY_CODES + usize::from(slot)] = code;
                    }
                    records.insert(vec![3, profile, layer], keys);
                }
            }
            Self {
                records,
                pending: None,
                reply: Vec::new(),
                writes: Vec::new(),
                profile: 1,
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report.len(), report[0]), (REPORT_SIZE, REPORT));
            let record = report[1..].to_vec();
            let key = |command: u8| match command {
                2 => vec![2, record[1]],
                _ => vec![3, record[1], record[2]],
            };
            match record[0] {
                0x81 => {
                    self.reply = record.clone();
                    self.reply[1] = self.profile;
                }
                read @ (0x82 | 0x83) => {
                    self.reply = self.records[&key(read & 0x7f)].clone();
                    self.reply[0] = read;
                }
                write => {
                    self.writes.push(write);
                    match (write, record[2]) {
                        (1, _) => self.profile = record[1],
                        (3, 1) => self.pending = Some((key(3), record)),
                        (2 | 3, _) => {
                            self.records.extend(self.pending.take());
                            self.records.insert(key(write), record);
                        }
                        _ => panic!("niedozwolone polecenie {write:02x}"),
                    }
                }
            }
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok([&[REPORT], &self.reply[..]].concat())
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    const KEYBOARD: Gsky = Gsky {
        iso: false,
        wireless: false,
    };

    fn save(port: &mut FakeKeyboard, change: impl FnOnce(&mut Settings)) -> Settings {
        let before = KEYBOARD.read(port).unwrap();
        let mut after = before.clone();
        change(&mut after);
        KEYBOARD.write(port, &before, &after).unwrap();
        KEYBOARD
            .read(port)
            .unwrap()
            .confirm(&before, &after)
            .unwrap()
    }

    #[test]
    fn a_remapped_key_survives_because_both_layers_are_written() {
        let mut port = FakeKeyboard::new();
        let mute = action(3, 2);
        save(&mut port, |draft| {
            assert!(draft.set(Setting::Key(0x39), Value::Number(mute)));
        });
        assert_eq!(port.writes, [3, 3]);
        assert!(port.pending.is_none());
    }

    #[test]
    fn lighting_changes_keep_unknown_bytes_and_leave_keys_alone() {
        let mut port = FakeKeyboard::new();
        let saved = save(&mut port, |draft| {
            assert_eq!(draft.number(Setting::Speed), Some(4));
            assert!(draft.set(Setting::Effect, Value::Number(3)));
            assert!(draft.set(Setting::Brightness, Value::Number(4)));
            assert!(draft.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3))));
        });
        assert_eq!(saved.number(Setting::Effect), Some(3));
        assert_eq!(port.writes, [2]);
        let lighting = &port.records[&vec![2, 1]];
        assert_eq!((lighting[85], lighting[field::BRIGHTNESS + 3]), (0x68, 4));
        assert_eq!(lighting[field::BRIGHTNESS + 5], 0);
    }

    /// Zmienia stronę odczytaną, zanim coś zmieniło się na klawiaturze.
    fn save_late(
        port: &mut FakeKeyboard,
        meanwhile: impl FnOnce(&mut FakeKeyboard),
        (setting, value): (Setting, u32),
    ) -> Result<(), Error> {
        let before = KEYBOARD.read(port).unwrap();
        let mut after = before.clone();
        assert!(after.set(setting, Value::Number(value)));
        meanwhile(port);
        KEYBOARD.write(port, &before, &after)
    }

    #[test]
    fn a_remapped_key_does_not_undo_an_effect_chosen_on_the_keyboard() {
        let choose_effect = |port: &mut FakeKeyboard| {
            let lighting = port.records.get_mut(&vec![2, 1]).unwrap();
            (lighting[field::EFFECT], lighting[field::KEY_COLOURS]) = (3, 1);
        };
        let mut port = FakeKeyboard::new();
        let mute = (Setting::Key(0x39), action(3, 2));
        save_late(&mut port, choose_effect, mute).unwrap();
        assert_eq!(port.writes, [3, 3]);
        let lighting = &port.records[&vec![2, 1]];
        assert_eq!(
            (lighting[field::EFFECT], lighting[field::KEY_COLOURS]),
            (3, 1)
        );

        // Jasność ze strony dotyczyła poprzedniego efektu.
        let mut port = FakeKeyboard::new();
        let refused = save_late(&mut port, choose_effect, (Setting::Brightness, 4));
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(port.writes.is_empty());
    }

    #[test]
    fn a_profile_switched_on_the_keyboard_stops_the_save() {
        let mut port = FakeKeyboard::new();
        let mute = (Setting::Key(0x39), action(3, 2));
        let refused = save_late(&mut port, |port| port.profile = 2, mute);
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(port.writes.is_empty());
    }

    #[test]
    fn only_real_profiles_can_be_selected() {
        let mut port = FakeKeyboard::new();
        KEYBOARD.select_profile(&mut port, 3).unwrap();
        assert_eq!(
            KEYBOARD.read(&mut port).unwrap().profiles.unwrap().active,
            3
        );
        for number in [0, 4, 0xff] {
            assert!(KEYBOARD.select_profile(&mut port, number).is_err());
        }
        assert_eq!(port.writes, [1]);
    }

    #[test]
    fn every_key_has_its_own_place() {
        use std::collections::HashSet;
        for (iso, count) in [(false, 86), (true, 87)] {
            let slots: HashSet<_> = keys(iso).map(|key| key.0).collect();
            let codes: HashSet<_> = keys(iso).map(|key| key.1).collect();
            assert_eq!((slots.len(), codes.len()), (count, count));
        }
    }
}
