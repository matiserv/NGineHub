use std::collections::BTreeMap;

use ngine_core::{
    config::Rgb,
    device::{Error, Setting, Settings, Value},
};

use crate::{
    catalog,
    parts::VID,
    protocols::{
        Family,
        command::EFFECT_PART,
        fake::{Fake, Memory},
        link::{Address, Link},
        select_profile, write,
    },
};

struct Keyboard {
    profile: u8,
    effect: u8,
    effects: BTreeMap<(u8, u8), [u8; EFFECT_PART]>,
    /// `false` dla modeli, które nie podają opisu efektu.
    describes_effects: bool,
    power: [u8; 6],
    keys: BTreeMap<u16, u16>,
    screen: u8,
    rapid_trigger: bool,
    actuation: u16,
    dead_zones: [u8; 2],
    saves: u32,
}

impl Default for Keyboard {
    fn default() -> Self {
        let mut breathing = [0; EFFECT_PART];
        // Tempo, jasność, dwa kolory, czerwony, zielony i niebieskie tło.
        breathing[..14].copy_from_slice(&[30, 80, 0x10, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
        Self {
            profile: 6,
            effect: 1,
            effects: BTreeMap::from([((1, 0), breathing)]),
            describes_effects: true,
            power: [0, 64, 3, 0, 0, 20],
            keys: BTreeMap::new(),
            screen: 60,
            rapid_trigger: false,
            actuation: 100,
            dead_zones: [20, 30],
            saves: 0,
        }
    }
}

fn word(data: &[u8]) -> u16 {
    u16::from_le_bytes([data[0], data[1]])
}

impl Memory for Keyboard {
    fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>> {
        let (index, data) = ([command[2], command[3]], &command[4..]);
        let mut reply = Vec::new();
        match (command[0], command[1]) {
            (0x12, 0x00) => reply = vec![0, 0, 0, 0, 6, self.effect, self.profile],
            (0x12, 0x01) => reply = self.power.to_vec(),
            (0x12, 0x12) => reply = vec![1, 17],
            (0x23, 0x03) => reply = vec![self.screen],
            (0x25, 0x00) => reply = vec![self.rapid_trigger.into()],
            (0x25, 0x05) => reply = self.actuation.to_le_bytes().to_vec(),
            (0x25, 0x0a) => reply = self.dead_zones.to_vec(),
            (0x25, 0x0d) => {
                let key = word(data);
                let action = self.keys.get(&key).copied().unwrap_or(key);
                reply = action.to_le_bytes().to_vec();
            }
            (0x25, 0x0e) if self.describes_effects => {
                let stored = self.effects.get(&(index[0], index[1]));
                reply = stored.copied().unwrap_or([0; EFFECT_PART]).to_vec();
            }
            (0x50, 0x55) => self.saves += 1,
            (0x51, 0x00) => self.profile = if data[0] == 0 { 6 } else { data[0] },
            (0x51, 0x20) => {
                self.keys.insert(word(&index), word(data));
            }
            (0x51, 0x2c) => {
                self.effect = index[0];
                let part = data[..EFFECT_PART].try_into().unwrap();
                self.effects.insert((index[0], index[1]), part);
            }
            (0x51, 0x38) => self.power[2] = data[0],
            (0x51, 0x3a) => self.power[5] = data[0],
            (0x51, 0x50) => self.actuation = word(data),
            (0x51, 0x58) => self.dead_zones = [data[0], data[1]],
            (0x51, 0x5c) => self.rapid_trigger = data[0] == 1,
            (0x68, 0x00) => self.screen = data[0],
            _ => return None,
        }
        Some(reply)
    }
}

const ADDRESS: Address = Address {
    report: 2,
    wireless: true,
};
const AZOTH: u16 = 0x1a83;
const FLARE: u16 = 0x1875;
const SCOPE_II: u16 = 0x1ab3;

fn family(pid: u16) -> &'static dyn Family {
    catalog::find(VID, pid).unwrap().family().unwrap()
}

fn read(pid: u16, fake: &mut Fake<Keyboard>) -> Settings {
    let mut link = Link {
        port: fake,
        address: ADDRESS,
    };
    family(pid).read(&mut link, None).unwrap()
}

fn save(
    pid: u16,
    fake: &mut Fake<Keyboard>,
    changes: &[(Setting, Value)],
) -> Result<Settings, Error> {
    let before = read(pid, fake);
    let after = changes
        .iter()
        .fold(before.clone(), |mut draft, (setting, value)| {
            assert!(draft.set(*setting, *value), "{setting:?}");
            family(pid).reshape(*setting, draft)
        });
    fake.sent.clear();
    let mut link = Link {
        port: fake,
        address: ADDRESS,
    };
    write(family(pid), &mut link, &before, &after)
}

#[test]
fn a_changed_colour_keeps_the_second_one_and_the_background() {
    let mut fake = Fake::new(Keyboard::default());
    let white = Value::Colour(Rgb(255, 255, 255));
    save(AZOTH, &mut fake, &[(Setting::Colour(1), white)]).unwrap();
    let expected = [
        30, 80, 0x10, 255, 255, 255, 255, 255, 0, 255, 0, 0, 0, 255, 0, 0,
    ];
    assert_eq!(fake.memory.effects[&(1, 0)], expected);
    assert_eq!(fake.memory.saves, 1);
}

#[test]
fn waves_are_sent_whole_in_falling_parts() {
    let mut keyboard = Keyboard::default();
    for part in 0..3 {
        keyboard.effects.insert((4, part), [part + 1; EFFECT_PART]);
    }
    let mut fake = Fake::new(keyboard);
    let changes = [
        (Setting::Effect, Value::Number(4)),
        (Setting::Brightness, Value::Number(70)),
    ];
    save(AZOTH, &mut fake, &changes).unwrap();
    let parts: Vec<_> = fake
        .changes()
        .iter()
        .filter(|command| command[1] == 0x2c)
        .map(|command| (command[3], command[5], command[9]))
        .collect();
    assert_eq!(parts, [(2, 70, 3), (1, 2, 2), (0, 1, 1)]);
}

#[test]
fn a_keyboard_without_effect_details_says_so() {
    let mut fake = Fake::new(Keyboard {
        describes_effects: false,
        ..Keyboard::default()
    });
    let settings = read(FLARE, &mut fake);
    assert!(settings.not_reported.contains(&Setting::Colour(1)));
    assert!(!settings.not_reported.contains(&Setting::Effect));

    let changes = [
        (Setting::Effect, Value::Number(0)),
        (Setting::Colour(1), Value::Colour(Rgb(1, 2, 3))),
    ];
    let saved = save(FLARE, &mut fake, &changes).unwrap();
    assert_eq!(saved.colour(Setting::Colour(1)), Some(Rgb(1, 2, 3)));
    assert_eq!(
        fake.changes()[0][..12],
        [0x51, 0x2c, 0, 0, 30, 100, 0, 0, 2, 1, 2, 3]
    );
}

#[test]
fn newer_boards_known_from_g_helper_get_waves_in_parts() {
    for (pid, count) in [(SCOPE_II, 3), (FLARE, 1)] {
        let mut fake = Fake::new(Keyboard::default());
        save(pid, &mut fake, &[(Setting::Effect, Value::Number(5))]).unwrap();
        let sent = fake.changes();
        let effects = sent.iter().filter(|command| command[1] == 0x2c).count();
        assert_eq!(effects, count);
    }
}

#[test]
fn keys_use_positions_and_the_numpad_is_shown_only_where_it_exists() {
    let mut fake = Fake::new(Keyboard::default());
    let caps_lock = Setting::Key(0x39);
    let left_control = 58;
    let change = [(caps_lock, Value::Number(left_control))];
    let saved = save(AZOTH, &mut fake, &change).unwrap();
    assert_eq!(saved.number(caps_lock), Some(left_control));
    assert_eq!(fake.memory.keys, BTreeMap::from([(30, 58)]));
    assert_eq!(fake.changes()[0][..6], [0x51, 0x20, 30, 0, 58, 0]);

    let has = |settings: &Settings, hid| settings.value(Setting::Key(hid)).is_some();
    assert!(!has(&saved, 0x59) && !has(&saved, 0x64) && has(&saved, 0x31));
    let wide = read(0x1aae, &mut Fake::new(Keyboard::default()));
    assert!(has(&wide, 0x59));
}

#[test]
fn magnetic_settings_stay_inside_the_ranges_of_the_model() {
    let falchion = 0x1c7d;
    let mut fake = Fake::new(Keyboard::default());
    let changes = [
        (Setting::ActuationPoint, Value::Number(150)),
        (Setting::TopDeadZone, Value::Number(40)),
        (Setting::RapidTrigger, Value::Toggle(true)),
    ];
    let mut saved = save(falchion, &mut fake, &changes).unwrap();
    assert_eq!(fake.memory.actuation, 150);
    assert_eq!(fake.memory.dead_zones, [20, 40]);
    assert!(fake.memory.rapid_trigger);
    for outside in [5, 351] {
        assert!(!saved.set(Setting::ActuationPoint, Value::Number(outside)));
    }
    // Zakresów Falchion Ace HFX nie podaje żadne źródło.
    let unknown = read(0x1b7e, &mut fake);
    assert_eq!(unknown.number(Setting::ActuationPoint), None);
}

#[test]
fn the_last_profile_has_a_different_number_in_older_boards() {
    for (pid, expected) in [(AZOTH, 6), (FLARE, 0)] {
        let mut fake = Fake::new(Keyboard {
            profile: 2,
            ..Keyboard::default()
        });
        let mut link = Link {
            port: &mut fake,
            address: ADDRESS,
        };
        let settings = select_profile(family(pid), &mut link, 6).unwrap();
        assert_eq!(settings.profiles.unwrap().active, 6);
        assert_eq!(fake.changes()[0][..5], [0x51, 0, 0, 0, expected]);
    }
}

#[test]
fn power_and_screen_have_their_own_commands() {
    let mut fake = Fake::new(Keyboard::default());
    let changes = [
        (Setting::SleepTime, Value::Number(0xff)),
        (Setting::LowBatteryWarning, Value::Number(30)),
        (Setting::ScreenBrightness, Value::Number(10)),
    ];
    let saved = save(AZOTH, &mut fake, &changes).unwrap();
    assert_eq!(saved.battery_percent, Some(64));
    assert_eq!((fake.memory.power[2], fake.memory.power[5]), (0xff, 30));
    assert_eq!(fake.memory.screen, 10);
}
