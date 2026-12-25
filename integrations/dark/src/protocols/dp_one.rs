//! DP One 87 (1A2C:1513 i 1514): efekty i klawisze z trwałym zapisem.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Unit, key_name},
    t,
};

use super::{Family, port::Port};

/// Raport bez numeru, więc zaczyna się dodatkowym zerem.
const REPORT_SIZE: usize = 521;
const HEADER: usize = 9;
const DELAY: Duration = Duration::from_millis(50);

const ACTIVE_EFFECT: u8 = 0x04;
const EFFECT_SETTINGS: u8 = 0x05;
const KEYS: u8 = 0x09;
const READ: u8 = 0x80;

const ACTIVE_EFFECT_SIZE: usize = 1;
const EFFECT_READ_SIZE: usize = 12;
const EFFECT_WRITE_SIZE: usize = 9;
/// Dwa bajty na każde ze 109 miejsc.
const KEYS_SIZE: usize = 218;

/// Położenie pól w ustawieniach efektu.
mod field {
    pub const BRIGHTNESS: usize = 0;
    pub const FLAGS: usize = 2;
    pub const COLOUR: usize = 3;
}

const SPEED_BITS: u8 = 0x07;
const DIRECTION_BITS: u8 = 0x30;
const RAINBOW_BIT: u8 = 0x80;
/// Skala konfiguratora producenta.
const BRIGHTEST: u32 = 127;
const EFFECT_COUNT: u8 = 9;

pub struct DpOne {
    pub iso: bool,
}

fn report(command: u8, index: u8, length: usize, data: &[u8]) -> Vec<u8> {
    let mut report = vec![0; REPORT_SIZE];
    report[5..7].copy_from_slice(&(length as u16).to_le_bytes());
    report[7] = command;
    report[8] = index;
    report[HEADER..HEADER + data.len()].copy_from_slice(data);
    report
}

fn send(port: &mut dyn Port, report: &[u8]) -> Result<(), Error> {
    port.send_feature(report)?;
    port.pause(DELAY);
    Ok(())
}

fn ask(port: &mut dyn Port, command: u8, index: u8, length: usize) -> Result<Vec<u8>, Error> {
    let command = command | READ;
    send(port, &report(command, index, length, &[]))?;
    let reply = port.feature(0, REPORT_SIZE)?;
    if reply.len() < HEADER + length || reply[7] != command || reply[8] != index {
        return Err(Error::UnexpectedReply);
    }
    Ok(reply[HEADER..HEADER + length].to_vec())
}

fn active_effect(port: &mut dyn Port) -> Result<u8, Error> {
    Ok(ask(port, ACTIVE_EFFECT, 0, ACTIVE_EFFECT_SIZE)?[0])
}

fn read_keys(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    ask(port, KEYS, 0, KEYS_SIZE)
}

impl Family for DpOne {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let effect = active_effect(port)?;
        let lighting = ask(port, EFFECT_SETTINGS, effect, EFFECT_READ_SIZE)?;
        let map = read_keys(port)?;
        let mut settings = describe_lighting(effect, &lighting);
        let actions = actions();
        for (slot, code) in keys(self.iso) {
            let at = slot * 2;
            let current = action(map[at], map[at + 1]);
            settings = settings.with(Setting::Key(code), Input::choice(current, &actions));
        }
        Ok(settings)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let changed = after.changed_from(before);
        let is_key = |setting: &Setting| matches!(setting, Setting::Key(_));
        if changed.iter().any(|setting| !is_key(setting)) {
            write_lighting(port, &changed, after)?;
        }
        if !changed.iter().any(is_key) {
            return Ok(());
        }
        let mut map = read_keys(port)?;
        for (slot, code) in keys(self.iso) {
            let setting = Setting::Key(code);
            if let Some(action) = after.number(setting).filter(|_| changed.contains(&setting)) {
                let [.., code, kind] = action.to_be_bytes();
                map[slot * 2..slot * 2 + 2].copy_from_slice(&[code, kind]);
            }
        }
        send(port, &report(KEYS, 0, KEYS_SIZE, &map))
    }
}

fn describe_lighting(effect: u8, lighting: &[u8]) -> Settings {
    let flags = lighting[field::FLAGS];
    let brightness = u32::from(lighting[field::BRIGHTNESS]).min(BRIGHTEST);
    let colour = &lighting[field::COLOUR..field::COLOUR + 3];
    Settings::new(Storage::Device, Origin::Device)
        .with(Setting::Effect, Input::choice(effect.into(), &effects()))
        .with(
            Setting::Brightness,
            Input::range(brightness * 100 / BRIGHTEST, 0..=100, 5, Unit::Percent),
        )
        .with(
            Setting::Speed,
            Input::range((flags & SPEED_BITS).into(), 0..=4, 1, Unit::Level),
        )
        .with(
            Setting::Direction,
            Input::choice((flags & DIRECTION_BITS).into(), &directions()),
        )
        .with(
            Setting::RandomColour,
            Input::Toggle(flags & RAINBOW_BIT != 0),
        )
        .with(
            Setting::Colour(1),
            Input::Colour(Rgb(colour[0], colour[1], colour[2])),
        )
}

/// Każdy efekt ma własne ustawienia, więc zmieniamy te od wybranego efektu.
fn write_lighting(port: &mut dyn Port, changed: &[Setting], after: &Settings) -> Result<(), Error> {
    let effect = after.number(Setting::Effect).unwrap_or_default() as u8;
    if changed.contains(&Setting::Effect) && effect >= EFFECT_COUNT {
        return Err(Error::UnexpectedReply);
    }
    let old = ask(port, EFFECT_SETTINGS, effect, EFFECT_READ_SIZE)?;
    let mut lighting = old.clone();
    for &setting in changed {
        let number = after.number(setting).unwrap_or_default();
        let flags = &mut lighting[field::FLAGS];
        match setting {
            Setting::Brightness => {
                // Zaokrąglenie w górę, żeby odczyt dał ten sam procent.
                lighting[field::BRIGHTNESS] = (number * BRIGHTEST).div_ceil(100) as u8;
            }
            Setting::Speed => *flags = *flags & !SPEED_BITS | number as u8,
            Setting::Direction => *flags = *flags & !DIRECTION_BITS | number as u8,
            Setting::RandomColour => {
                let rainbow = after.is_on(setting) == Some(true);
                let bit = if rainbow { RAINBOW_BIT } else { 0 };
                *flags = *flags & !RAINBOW_BIT | bit;
            }
            Setting::Colour(1) => {
                let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                lighting[field::COLOUR..field::COLOUR + 3].copy_from_slice(&[red, green, blue]);
            }
            _ => {}
        }
    }
    if lighting != old {
        let data = &lighting[..EFFECT_WRITE_SIZE];
        send(
            port,
            &report(EFFECT_SETTINGS, effect, EFFECT_WRITE_SIZE, data),
        )?;
    }
    if changed.contains(&Setting::Effect) {
        send(
            port,
            &report(ACTIVE_EFFECT, 0, ACTIVE_EFFECT_SIZE, &[effect]),
        )?;
    }
    Ok(())
}

fn effects() -> Arc<[Choice]> {
    Choice::list(&[
        (1, t!("device.light.static")),
        (2, t!("device.light.breathing")),
        (0, t!("device.light.waves")),
        (5, t!("device.light.spectrum")),
        (3, t!("device.light.press_on")),
        (4, t!("device.light.windmill")),
        (6, t!("device.light.flowers")),
        (7, t!("device.light.shots")),
        (8, t!("device.light.spiral")),
    ])
}

/// W efektach wirujących pierwsze dwie wartości oznaczają kierunek obrotu.
fn directions() -> Arc<[Choice]> {
    Choice::list(&[
        (0x00, t!("device.direction.right")),
        (0x20, t!("device.direction.left")),
        (0x10, t!("device.direction.up")),
        (0x30, t!("device.direction.down")),
    ])
}

const fn action(code: u8, kind: u8) -> u32 {
    (code as u32) << 8 | kind as u32
}

fn actions() -> Arc<[Choice]> {
    const KEY: u8 = 0x20;
    let special = [
        (action(0, 0), t!("device.key.factory")),
        (action(0xe8, KEY), t!("device.key.volume_up")),
        (action(0xe9, KEY), t!("device.key.volume_down")),
        (action(0xec, KEY), t!("device.key.play")),
        (action(0xed, KEY), t!("device.key.next")),
        (action(0xee, KEY), t!("device.key.previous")),
    ];
    let mut codes: Vec<u8> = keys(false)
        .chain(keys(true))
        .map(|(_, code)| code)
        .collect();
    codes.sort_unstable();
    codes.dedup();
    let keys = codes
        .into_iter()
        .map(|code| (action(code, KEY), key_name(code)));
    let all: Vec<_> = special.into_iter().chain(keys).collect();
    Choice::list(&all)
}

/// Kolejne miejsca w pamięci i kody HID klawiszy. Zero oznacza puste miejsce,
/// blok numeryczny innego modelu albo Fn, którego nie wolno zabrać.
#[rustfmt::skip]
const PLACES: [u8; 107] = [
    0x29, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x35, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a, 0x49, 0x4a,
    0x4b, 0, 0, 0, 0, 0x2b, 0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30,
    0x28, 0x4c, 0x4d, 0x4e, 0, 0, 0, 0, 0x39, 0x04, 0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f,
    0x33, 0x34, 0x31, 0, 0, 0, 0, 0xe1, 0, 0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37,
    0x38, 0, 0xe5, 0x52, 0, 0, 0, 0, 0xe0, 0xe3, 0xe2, 0, 0x2c, 0, 0xe6, 0, 0x65, 0xe4, 0x50, 0x51,
    0x4f,
];

/// Układ ISO ma # w miejscu ukośnika i dodatkowy klawisz przy lewym Shifcie.
fn keys(iso: bool) -> impl Iterator<Item = (usize, u8)> {
    const BACKSLASH: usize = 70;
    const NEXT_TO_SHIFT: usize = 76;
    let places = PLACES.iter().copied().enumerate();
    places
        .map(move |(slot, code)| match slot {
            BACKSLASH if iso => (slot, 0x32),
            NEXT_TO_SHIFT if iso => (slot, 0x64),
            _ => (slot, code),
        })
        .filter(|&(_, code)| code != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::HashMap;

    struct FakeKeyboard {
        memory: HashMap<(u8, u8), Vec<u8>>,
        reply: Vec<u8>,
        writes: Vec<u8>,
    }

    impl FakeKeyboard {
        fn new() -> Self {
            let mut memory = HashMap::from([
                ((ACTIVE_EFFECT, 0), vec![1]),
                ((KEYS, 0), vec![0; KEYS_SIZE]),
            ]);
            for effect in 0..EFFECT_COUNT {
                let settings = [127, 0xff, 0x82, 9, 9, 9, 0, 0, 0, 0, 0, 0];
                memory.insert((EFFECT_SETTINGS, effect), settings.to_vec());
            }
            Self {
                memory,
                reply: Vec::new(),
                writes: Vec::new(),
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), REPORT_SIZE);
            let (command, index) = (report[7], report[8]);
            if command & READ != 0 {
                self.reply = report.to_vec();
                let data = &self.memory[&(command & !READ, index)];
                self.reply[HEADER..HEADER + data.len()].copy_from_slice(data);
            } else {
                self.writes.push(command);
                let length = usize::from(u16::from_le_bytes([report[5], report[6]]));
                let data = self.memory.get_mut(&(command, index)).unwrap();
                data[..length].copy_from_slice(&report[HEADER..HEADER + length]);
            }
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok(self.reply.clone())
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn effect_packet_matches_the_published_example() {
        let packet = report(5, 1, 9, &[0x7f, 0xff, 0x83, 0x10, 0x20, 0x30]);
        let expected = [
            0, 0, 0, 0, 0, 9, 0, 5, 1, 0x7f, 0xff, 0x83, 0x10, 0x20, 0x30, 0,
        ];
        assert_eq!(packet[..16], expected);
    }

    #[test]
    fn lighting_and_keys_are_saved_separately() {
        let keyboard = DpOne { iso: false };
        let mut port = FakeKeyboard::new();
        let before = keyboard.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Direction, Value::Number(0x30)));
        assert!(after.set(Setting::Brightness, Value::Number(35)));
        assert!(after.set(Setting::RandomColour, Value::Toggle(false)));
        keyboard.write(&mut port, &before, &after).unwrap();
        assert_eq!(port.writes, [EFFECT_SETTINGS]);
        assert_eq!(port.memory[&(EFFECT_SETTINGS, 1)][2], 0x32);
        let now = keyboard.read(&mut port).unwrap();
        now.clone().confirm(&before, &after).unwrap();

        let mut caps_as_ctrl = now.clone();
        let control = Value::Number(action(0xe0, 0x20));
        assert!(caps_as_ctrl.set(Setting::Key(0x39), control));
        port.writes.clear();
        keyboard.write(&mut port, &now, &caps_as_ctrl).unwrap();
        assert_eq!(port.writes, [KEYS]);
        assert_eq!(port.memory[&(KEYS, 0)][58 * 2..58 * 2 + 2], [0xe0, 0x20]);
    }

    #[test]
    fn every_key_has_its_own_code() {
        use std::collections::HashSet;
        for (iso, count) in [(false, 86), (true, 87)] {
            let codes: HashSet<_> = keys(iso).map(|key| key.1).collect();
            assert_eq!((keys(iso).count(), codes.len()), (count, count));
        }
        assert!(keys(false).any(|key| key == (106, 0x4f)));
    }
}
