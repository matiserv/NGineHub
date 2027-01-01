//! DP One 87 (1A2C:1513 i 1514): efekty i klawisze z trwałym zapisem.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Topic, Unit, key_name},
    lights::{Shape, form::Form},
    t, trace,
};

use super::{
    Family,
    entries::{FN, changed_colours},
    macros::{Bank, Edit, Event, Macro, Repeat},
    onboard,
    pairs::{self, Pair, SnapTap},
    port::Port,
};

/// Raport bez numeru, więc zaczyna się dodatkowym zerem.
const REPORT_SIZE: usize = 521;
const HEADER: usize = 9;
const DELAY: Duration = Duration::from_millis(50);

const ACTIVE_EFFECT: u8 = 0x04;
const EFFECT_SETTINGS: u8 = 0x05;
const KEY_COLOURS: u8 = 0x07;
const KEYS: u8 = 0x09;
const MACRO: u8 = 0x0a;
const SNAP_TAP: u8 = 0x0b;
const READ: u8 = 0x80;

const ACTIVE_EFFECT_SIZE: usize = 1;
const EFFECT_READ_SIZE: usize = 12;
const EFFECT_WRITE_SIZE: usize = 9;
/// Dwa bajty na każde ze 109 miejsc.
const KEYS_SIZE: usize = 218;
/// Cztery bajty na każde ze 108 miejsc: R, G, B i stały znacznik.
const KEY_COLOURS_SIZE: usize = 432;
const COLOUR_MARKER: u8 = 0x70;
/// Włącznik, liczba par i pary {klawisz, klawisz, rodzaj}.
const SNAP_TAP_SIZE: usize = 122;
const SNAP_PAIRS: usize = (SNAP_TAP_SIZE - 2) / 3;
/// Te same dane mają inny indeks przy odczycie niż przy zapisie.
const SNAP_TAP_READ_INDEX: u8 = 1;

/// Nazwa, liczba powtórzeń, liczba kroków i kroki {klawisz, pauza}.
const MACRO_SIZE: usize = 367;
const MACRO_NAME: usize = 38;
const MACRO_REPEAT: usize = 38;
const MACRO_COUNT: usize = 39;
const MACRO_STEPS: usize = 40;
/// Najwyższy bit pauzy oznacza wciśnięcie.
const PRESS: u16 = 0x8000;
/// Rodzaj działania klawisza, który uruchamia makro.
const MACRO_KIND: u8 = 0x30;
/// Konfigurator zna dziesięć makr. W jednym mieści się 109 kroków, ale tylu
/// nikt nie ułoży na stronie.
const BANK: Bank = Bank {
    count: 10,
    most: 64,
    times: 1..=255,
    shortest: 0,
    has_toggle: false,
    has_hold: false,
};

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
/// Nie ma jasności, tempa ani kierunku, a jego kolory leżą w osobnej tabeli.
const PER_KEY: u8 = 0x0a;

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

fn read_key_colours(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    ask(port, KEY_COLOURS, 0, KEY_COLOURS_SIZE)
}

fn read_snap_tap(port: &mut dyn Port) -> Result<SnapTap, Error> {
    let data = ask(port, SNAP_TAP, SNAP_TAP_READ_INDEX, SNAP_TAP_SIZE)?;
    let count = usize::from(data[1]);
    if data[0] > 1 || count > SNAP_PAIRS {
        return Err(Error::UnexpectedReply);
    }
    let entries = data[2..].as_chunks::<3>().0.iter().take(count);
    Ok(SnapTap {
        on: data[0] == 1,
        pairs: entries
            .map(|&[first, second, kind]| Pair {
                kind,
                keys: [first, second],
            })
            .collect(),
    })
}

fn save_snap_tap(port: &mut dyn Port, snap: &SnapTap) -> Result<(), Error> {
    if snap.pairs.len() > SNAP_PAIRS {
        return Err(Error::NoRoom);
    }
    let mut data = vec![snap.on.into(), snap.pairs.len() as u8];
    for pair in &snap.pairs {
        data.extend([pair.keys[0], pair.keys[1], pair.kind]);
    }
    send(port, &report(SNAP_TAP, 0, SNAP_TAP_SIZE, &data))
}

fn read_macro(port: &mut dyn Port, number: u8) -> Result<Vec<u8>, Error> {
    ask(port, MACRO, number - 1, MACRO_SIZE)
}

/// `None`, gdy makro ma kroki, których nie znamy, np. przyciski myszy.
fn decode_macro(data: &[u8]) -> Option<Macro> {
    let is_blank = data.iter().all(|&byte| byte == 0xff);
    let count = if is_blank { 0 } else { data[MACRO_COUNT] };
    let steps = data[MACRO_STEPS..].as_chunks::<3>().0;
    let steps = steps.get(..count.into()).filter(|s| s.len() <= BANK.most)?;
    let events = steps.iter().map(|&[code, low, high]| {
        let pause = u16::from_le_bytes([low, high]);
        onboard::is_key(code).then_some(Event {
            code,
            is_press: pause & PRESS != 0,
            pause: pause & !PRESS,
        })
    });
    Some(Macro {
        repeat: Some(match data[MACRO_REPEAT] {
            _ if is_blank => Repeat::Once,
            0 | 1 => Repeat::Once,
            times => Repeat::Times(times.into()),
        }),
        events: events.collect::<Option<_>>()?,
    })
}

fn save_macro(port: &mut dyn Port, edit: &Edit) -> Result<(), Error> {
    let mut data = read_macro(port, edit.number)?;
    if data.iter().all(|&byte| byte == 0xff) {
        data.fill(0);
    }
    // Program producenta pokazuje makra po nazwach.
    if data[0] == 0 {
        let name = format!("Macro {}", edit.number);
        data[..MACRO_NAME].fill(0);
        data[..name.len()].copy_from_slice(name.as_bytes());
    }
    if let Some(repeat) = edit.repeat {
        data[MACRO_REPEAT] = match repeat {
            Repeat::Times(times) => times as u8,
            _ => 1,
        };
    }
    data[MACRO_REPEAT] = data[MACRO_REPEAT].max(1);
    if let Some(events) = &edit.events {
        data[MACRO_COUNT] = events.len() as u8;
        data[MACRO_STEPS..].fill(0);
        let steps = data[MACRO_STEPS..].as_chunks_mut::<3>().0;
        for (step, event) in steps.iter_mut().zip(events) {
            let direction = if event.is_press { PRESS } else { 0 };
            let [low, high] = (event.pause & !PRESS | direction).to_le_bytes();
            *step = [event.code, low, high];
        }
    }
    send(port, &report(MACRO, edit.number - 1, MACRO_SIZE, &data))
}

/// Makra, które da się pokazać. `None`, gdy klawiatura ich nie oddaje.
fn read_macros(port: &mut dyn Port) -> Option<Vec<(u8, Macro)>> {
    let mut macros = Vec::new();
    for number in 1..=BANK.count {
        match read_macro(port, number) {
            Ok(data) => macros.extend(decode_macro(&data).map(|own| (number, own))),
            Err(error) => {
                trace::note("dark", format_args!("DP One macros: {error:?}"));
                return None;
            }
        }
    }
    Some(macros)
}

impl DpOne {
    fn save_key_colours(
        &self,
        port: &mut dyn Port,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<(), Error> {
        let colours = changed_colours(changed, after);
        if colours.is_empty() {
            return Ok(());
        }
        // Tabela należy do efektu, który w tym czasie mógł zmienić skrót.
        if active_effect(port)? != PER_KEY {
            return Err(Error::ChangedMeanwhile);
        }
        let mut table = read_key_colours(port)?;
        for (slot, code) in keys(self.iso) {
            if let Some((_, Rgb(red, green, blue))) = colours.iter().find(|(key, _)| *key == code) {
                table[slot * 4..slot * 4 + 3].copy_from_slice(&[*red, *green, *blue]);
            }
        }
        for entry in table.as_chunks_mut::<4>().0 {
            entry[3] = COLOUR_MARKER;
        }
        send(port, &report(KEY_COLOURS, 0, KEY_COLOURS_SIZE, &table))
    }
}

impl Family for DpOne {
    fn keyboard_shape(&self) -> Option<Shape> {
        let keys = keys(self.iso).map(|(_, code)| code);
        Some(Form::Tenkeyless.shape(keys.chain([FN])))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let effect = active_effect(port)?;
        let mut settings = if effect == PER_KEY {
            let settings = choose_effect(effect);
            match read_key_colours(port) {
                Ok(table) => keys(self.iso).fold(settings, |settings, (slot, code)| {
                    let at = slot * 4;
                    let colour = Rgb(table[at], table[at + 1], table[at + 2]);
                    settings.with(Setting::KeyColour(code), Input::Colour(colour))
                }),
                Err(error) => {
                    trace::note("dark", format_args!("DP One key colours: {error:?}"));
                    settings
                }
            }
        } else {
            let lighting = ask(port, EFFECT_SETTINGS, effect, EFFECT_READ_SIZE)?;
            describe_lighting(effect, &lighting)
        };
        let map = read_keys(port)?;
        let macros = read_macros(port);
        let actions = actions(macros.is_some());
        for (number, own) in macros.into_iter().flatten() {
            settings = BANK.describe(settings, number, &own);
        }
        for (slot, code) in keys(self.iso) {
            let at = slot * 2;
            let current = action(map[at], map[at + 1]);
            settings = settings.with(Setting::Key(code), Input::choice(current, &actions));
        }
        match read_snap_tap(port) {
            Ok(snap) => settings = snap.describe(settings),
            Err(error) => trace::note("dark", format_args!("DP One Snap Tap: {error:?}")),
        }
        Ok(settings)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let changed = after.changed_from(before);
        let is_key = |setting: &Setting| matches!(setting, Setting::Key(_));
        // Najpierw sprawdzenie, a dopiero potem pierwszy zapis.
        let edits = BANK.edits(before, after, |number| {
            read_macro(port, number).map(|data| decode_macro(&data))
        })?;
        self.save_key_colours(port, &changed, after)?;
        if changed.iter().any(|own| own.topic() == Topic::Lighting) {
            write_lighting(port, &changed, after)?;
        }
        if pairs::is_changed(&changed) {
            let mut snap = read_snap_tap(port)?;
            snap.apply(before, after)?;
            save_snap_tap(port, &snap)?;
        }
        if changed.iter().any(is_key) {
            let mut map = read_keys(port)?;
            for (slot, code) in keys(self.iso) {
                let setting = Setting::Key(code);
                if let Some(action) = after.number(setting).filter(|_| changed.contains(&setting)) {
                    let [.., code, kind] = action.to_be_bytes();
                    map[slot * 2..slot * 2 + 2].copy_from_slice(&[code, kind]);
                }
            }
            send(port, &report(KEYS, 0, KEYS_SIZE, &map))?;
        }
        edits.iter().try_for_each(|edit| save_macro(port, edit))
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        let mut draft = BANK.reshape(changed, pairs::reshape(stored, changed, draft));
        let Some(effect) = draft
            .number(Setting::Effect)
            .filter(|_| changed == Setting::Effect)
        else {
            return draft;
        };
        let has_levels = draft.number(Setting::Brightness).is_some();
        if effect == u32::from(PER_KEY) {
            draft.retain(|own| own.topic() != Topic::Lighting || own == Setting::Effect);
        } else if !has_levels {
            draft.retain(|own| own.topic() != Topic::Lighting);
            draft = with_levels(draft, effect as u8, &USUAL_LIGHTING);
        }
        draft
    }
}

/// Pełna jasność i średnie tempo, gdy strona nie zna jeszcze ustawień efektu.
const USUAL_LIGHTING: [u8; EFFECT_WRITE_SIZE] = [BRIGHTEST as u8, 0xff, 2, 255, 0, 0, 0, 0, 0];

fn choose_effect(effect: u8) -> Settings {
    Settings::new(Storage::Device, Origin::Device)
        .with(Setting::Effect, Input::choice(effect.into(), &effects()))
}

fn describe_lighting(effect: u8, lighting: &[u8]) -> Settings {
    let empty = Settings::new(Storage::Device, Origin::Device);
    with_levels(empty, effect, lighting)
}

fn with_levels(settings: Settings, effect: u8, lighting: &[u8]) -> Settings {
    let flags = lighting[field::FLAGS];
    let brightness = u32::from(lighting[field::BRIGHTNESS]).min(BRIGHTEST);
    let colour = &lighting[field::COLOUR..field::COLOUR + 3];
    settings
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
    let select = |port| {
        send(
            port,
            &report(ACTIVE_EFFECT, 0, ACTIVE_EFFECT_SIZE, &[effect]),
        )
    };
    if effect == PER_KEY {
        return select(port);
    }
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
        select(port)?;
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
        (PER_KEY.into(), t!("device.light.per_key")),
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

fn actions(has_macros: bool) -> Arc<[Choice]> {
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
    let macros = BANK.actions(|number| action(number - 1, MACRO_KIND));
    special
        .into_iter()
        .chain(keys)
        .map(|(value, label)| Choice { value, label })
        .chain(macros.filter(|_| has_macros))
        .collect()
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
                ((KEY_COLOURS, 0), vec![0; KEY_COLOURS_SIZE]),
                ((SNAP_TAP, 1), vec![0; SNAP_TAP_SIZE]),
            ]);
            memory.extend((0..10).map(|index| ((MACRO, index), vec![0xff; MACRO_SIZE])));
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
                // Zapis Snap Tap ma indeks 0, a odczyt 1.
                let index = if command == SNAP_TAP { 1 } else { index };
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

    fn save(port: &mut FakeKeyboard, change: impl Fn(&mut Settings)) -> Settings {
        let keyboard = DpOne { iso: false };
        let before = keyboard.read(port).unwrap();
        let mut after = before.clone();
        change(&mut after);
        for setting in after.changed_from(&before) {
            after = keyboard.reshape_from(&before, setting, after);
        }
        port.writes.clear();
        keyboard.write(port, &before, &after).unwrap();
        let read = keyboard.read(port).unwrap();
        read.confirm(&before, &after).unwrap()
    }

    #[test]
    fn key_colours_belong_to_their_own_effect() {
        let mut port = FakeKeyboard::new();
        let settings = save(&mut port, |draft| {
            assert_eq!(draft.colour(Setting::KeyColour(0x29)), None);
            assert!(draft.set(Setting::Effect, Value::Number(PER_KEY.into())));
        });
        // Program producenta nie zapisuje ustawień tego efektu.
        assert_eq!(port.writes, [ACTIVE_EFFECT]);
        assert_eq!(settings.number(Setting::Brightness), None);
        save(&mut port, |draft| {
            let red = Value::Colour(Rgb(255, 1, 2));
            assert!(draft.set(Setting::KeyColour(0x39), red));
        });
        assert_eq!(port.writes, [KEY_COLOURS]);
        let table = &port.memory[&(KEY_COLOURS, 0)];
        assert_eq!(table[58 * 4..58 * 4 + 4], [255, 1, 2, COLOUR_MARKER]);
        assert_eq!(table[59 * 4..59 * 4 + 4], [0, 0, 0, COLOUR_MARKER]);

        let back = save(&mut port, |draft| {
            assert!(draft.set(Setting::Effect, Value::Number(1)));
        });
        assert_eq!(back.number(Setting::Brightness), Some(100));
        assert_eq!(back.colour(Setting::KeyColour(0x39)), None);
    }

    #[test]
    fn snap_tap_keeps_other_pairs_and_counts_them() {
        use ngine_core::device::SnapPair;
        let mut port = FakeKeyboard::new();
        let stored = port.memory.get_mut(&(SNAP_TAP, 1)).unwrap();
        stored[..5].copy_from_slice(&[1, 1, 0x14, 0x08, 2]);
        save(&mut port, |draft| {
            let pair = Setting::SnapTap(SnapPair::ForwardBack);
            assert!(draft.set(pair, Value::Toggle(true)));
        });
        assert_eq!(port.writes, [SNAP_TAP]);
        let stored = &port.memory[&(SNAP_TAP, 1)];
        assert_eq!(stored[..9], [1, 2, 0x14, 0x08, 2, 0x1a, 0x16, 0, 0]);
    }

    #[test]
    fn a_macro_is_assigned_with_its_steps_and_keeps_its_name() {
        use ngine_core::device::{MacroPart, Step};
        let step = |number| Setting::Macro(2, MacroPart::Step(number, Step::Event));
        let mut port = FakeKeyboard::new();
        save(&mut port, |draft| {
            assert_eq!(draft.number(step(1)), Some(0));
            assert!(draft.set(step(1), Value::Number(0x104)));
            let second = Value::Number(action(1, MACRO_KIND));
            assert!(draft.set(Setting::Key(0x39), second));
        });
        assert_eq!(port.writes, [KEYS, MACRO]);
        assert_eq!(port.memory[&(KEYS, 0)][58 * 2..58 * 2 + 2], [1, 0x30]);
        let stored = &port.memory[&(MACRO, 1)];
        assert_eq!(stored[..8], *b"Macro 2\0");
        assert_eq!(stored[38..47], [1, 2, 4, 50, 0x80, 4, 50, 0, 0]);
        assert!(port.memory[&(MACRO, 0)].iter().all(|&byte| byte == 0xff));

        port.memory.get_mut(&(MACRO, 1)).unwrap()[..3].copy_from_slice(b"Abc");
        save(&mut port, |draft| {
            let repeat = Setting::Macro(2, MacroPart::Repeat);
            assert!(draft.set(repeat, Value::Number(1)));
        });
        assert_eq!(port.writes, [MACRO]);
        let stored = &port.memory[&(MACRO, 1)];
        assert_eq!((&stored[..7], stored[38]), (&b"Abcro 2"[..], 2));
        assert_eq!(stored[39..46], [2, 4, 50, 0x80, 4, 50, 0]);
    }

    #[test]
    fn a_macro_with_unknown_steps_is_not_shown() {
        let mut data = vec![0; MACRO_SIZE];
        data[MACRO_COUNT] = 1;
        data[MACRO_STEPS] = 0xf1;
        assert_eq!(decode_macro(&data), None);
        data[MACRO_COUNT] = 110;
        assert_eq!(decode_macro(&data), None);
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
