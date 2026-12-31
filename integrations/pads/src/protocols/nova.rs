//! Ustawienia GameSir Nova 2 Lite i Super Nova. Te pady nie mają wspólnej mapy
//! pamięci, tylko osobne polecenie na każdą rzecz. Polecenia pochodzą
//! z deadband (MIT), opis: docs/review-pads.md.

use std::{ops::Range, time::Duration};

use ngine_core::{
    device::{
        Choice, Error, Hand, Input, Origin, Setting, Settings, StickPart, Storage, TravelPart,
        Unit, Value,
    },
    gamepad::{Button, Extra, Marks, Motor},
    protocols::reports::Port,
    t,
};

use super::memory::{self, Image, Memory, byte, number, toggle};

const PATIENCE: Duration = Duration::from_millis(400);
const TRIES: usize = 3;
const SPACING: Duration = Duration::from_millis(20);

/// Oba pady znają tylko pięć poziomów wibracji i zaokrąglają resztę w dół.
fn strength(value: u8) -> Input {
    Input::range(value.into(), 0..=100, 25, Unit::Percent)
}

/// Przycisk i jego kod w obu padach. Tylne przyciski nic nie znaczą dla gry,
/// dopóki użytkownik ich nie przypisze.
struct Key {
    setting: Setting,
    lite: u8,
    super_nova: u8,
}

const fn key(button: Button, lite: u8, super_nova: u8) -> Key {
    let setting = Setting::PadButton(button);
    Key {
        setting,
        lite,
        super_nova,
    }
}

const fn extra(button: Extra, lite: u8, super_nova: u8) -> Key {
    let setting = Setting::PadExtra(button);
    Key {
        setting,
        lite,
        super_nova,
    }
}

const KEYS: [Key; 19] = [
    key(Button::South, 0xb4, 0x01),
    key(Button::East, 0xb5, 0x00),
    key(Button::West, 0xb7, 0x03),
    key(Button::North, 0xb8, 0x02),
    key(Button::Up, 0xb0, 0x0e),
    key(Button::Down, 0xb1, 0x0f),
    key(Button::Left, 0xb2, 0x0c),
    key(Button::Right, 0xb3, 0x0d),
    key(Button::LeftShoulder, 0xba, 0x04),
    key(Button::RightShoulder, 0xbb, 0x07),
    key(Button::LeftTrigger, 0xbe, 0x05),
    key(Button::RightTrigger, 0xbf, 0x08),
    key(Button::LeftStick, 0xc0, 0x06),
    key(Button::RightStick, 0xc1, 0x09),
    key(Button::Select, 0xbc, 0x0a),
    key(Button::Start, 0xbd, 0x0b),
    key(Button::Capture, 0xd4, 0x2d),
    extra(Extra::L4, 0xcb, 0x24),
    extra(Extra::R4, 0xcd, 0x25),
];

/// Zwykłe przyciski jako możliwe czynności.
fn targets(code: impl Fn(&Key) -> u8) -> Vec<Choice> {
    KEYS.iter()
        .filter_map(|key| match key.setting {
            Setting::PadButton(button) => Some(Choice {
                value: code(key).into(),
                label: button.label(Marks::Letters),
            }),
            _ => None,
        })
        .collect()
}

fn disabled(value: u8) -> Choice {
    Choice {
        value: value.into(),
        label: t!("device.key.disabled"),
    }
}

fn position(setting: Setting) -> Option<usize> {
    KEYS.iter().position(|key| key.setting == setting)
}

/// Nova 2 Lite. Raporty nie mają numeru, a ostatni bajt polecenia to suma
/// poprzednich.
pub struct Lite;

/// Miejsca w kopii: wibracje, cztery przełączniki, cztery granice spustów,
/// szybkie puszczanie, dwie gałki po 12 bajtów i przypisania.
const VIBRATION: Range<usize> = 0..2;
const OPTIONS: usize = 2;
const TRAVEL: usize = 6;
const HAIR: Range<usize> = 10..12;
const STICKS: usize = 12;
const STICK_SIZE: usize = 12;
const REMAPS: usize = STICKS + 2 * STICK_SIZE;
const LITE_SIZE: usize = REMAPS + 2 * KEYS.len();

const NO_DIAGONALS: usize = OPTIONS;
const DPAD_SWAP: usize = OPTIONS + 1;
const SHAPES: usize = OPTIONS + 2;
/// Numery w poleceniach, w tej samej kolejności co miejsca w kopii.
const OPTION_IDS: [u8; 4] = [1, 4, 0x10, 0x11];
/// Lewy początek i koniec, potem prawy.
const TRAVEL_IDS: [u8; 4] = [5, 7, 6, 8];

const VIBRATE: u8 = 0x25;
const OPTION: u8 = 0x23;
const TRIGGER: u8 = 7;
const HAIR_TRIGGER: u8 = 0x21;
const STICK: u8 = 0xf0;
const REMAP: u8 = 0xf1;

/// Miejsca w danych jednej gałki.
const DEAD_ZONE: usize = 0;
const POINTS: Range<usize> = 2..8;
const FULL: usize = 8;
const CURVE: usize = 10;
const CUSTOM: u8 = 3;
const PRESETS: [[u8; 6]; 3] = [
    [16, 16, 50, 50, 84, 84],
    [37, 9, 69, 31, 91, 63],
    [16, 30, 50, 50, 84, 70],
];
const HAIR_ON: u8 = 1;
const HAIR_OFF: u8 = 2;
const NOTHING: u8 = 0xd2;

fn summed(mut request: Vec<u8>) -> Vec<u8> {
    let sum = request
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    request.push(sum);
    request.insert(0, 0);
    request.resize(65, 0);
    request
}

/// Odczyt różni się od potwierdzenia zapisu jednym bajtem.
fn lite_read(
    port: &mut dyn Port,
    request: Vec<u8>,
    length: usize,
    accept: impl Fn(&[u8]) -> bool,
) -> Result<Vec<u8>, Error> {
    let command = request[0];
    let report = summed(request);
    for _ in 0..TRIES {
        port.send_output(&report)?;
        let is_reply = |data: &[u8]| data.len() >= length && data[0] == command && accept(data);
        let reply = port.matching(0, PATIENCE, &is_reply)?;
        port.pause(SPACING);
        if let Some(reply) = reply {
            return Ok(reply);
        }
    }
    Err(Error::Asleep)
}

/// Format potwierdzeń nie jest znany w całości, więc o udanym zapisie decyduje
/// ponowny odczyt. Czekamy tylko, żeby pad zdążył z każdym poleceniem.
fn lite_write(port: &mut dyn Port, request: Vec<u8>) -> Result<(), Error> {
    let command = request[0];
    port.send_output(&summed(request))?;
    port.matching(0, PATIENCE / 4, &|data| data.first() == Some(&command))?;
    port.pause(SPACING);
    Ok(())
}

fn option(command: u8, id: u8, is_write: bool, value: u8) -> Vec<u8> {
    vec![command, id, 6, is_write.into(), value]
}

impl Memory for Lite {
    fn load(&self, port: &mut dyn Port) -> Result<Image, Error> {
        let mut bytes = vec![0; LITE_SIZE];
        let vibration = [&[VIBRATE, 1, 0x0d][..], &[0; 9]].concat();
        let reply = lite_read(port, vibration, 13, |data| data[1] == 1 && data[3] == 0)?;
        (bytes[0], bytes[1]) = (reply[4], reply[8]);
        let switches = OPTION_IDS.map(|id| (OPTION, id));
        let limits = TRAVEL_IDS.map(|id| (TRIGGER, id));
        for (place, (command, id)) in (OPTIONS..).zip(switches.into_iter().chain(limits)) {
            let request = option(command, id, false, 0);
            let is_own = |data: &[u8]| data[1] == id && data[3] == 0;
            bytes[place] = lite_read(port, request, 6, is_own)?[4];
        }
        let hair = lite_read(port, vec![HAIR_TRIGGER, 0, 0, 0], 5, |data| data[1] == 0)?;
        bytes[HAIR].copy_from_slice(&hair[2..4]);
        for (stick, id) in [(0, 1), (1, 2)] {
            let request = [&[STICK, 0, 0x11, id][..], &[0; 12]].concat();
            let reply = lite_read(port, request, 17, |data| data[1] == 0 && data[3] == id)?;
            let place = STICKS + STICK_SIZE * stick;
            bytes[place..place + STICK_SIZE].copy_from_slice(&reply[4..16]);
        }
        for (number, key) in KEYS.iter().enumerate() {
            let request = vec![REMAP, 0, 9, key.lite, 0, 0, 0, 0];
            let is_own = |data: &[u8]| data[1] == 0 && data[3] == key.lite;
            let reply = lite_read(port, request, 9, is_own)?;
            let own = match (reply[4], reply[5]) {
                (0, _) | (_, 0) => [0, 0],
                (1, target) if target == key.lite => [0, 0],
                (count, target) => [count, target],
            };
            let place = REMAPS + 2 * number;
            bytes[place..place + 2].copy_from_slice(&own);
        }
        let is_range = |start: u8, end: u8| start < end && end <= 100;
        let has_sticks = bytes[STICKS..REMAPS]
            .as_chunks::<STICK_SIZE>()
            .0
            .iter()
            .all(|stick| is_range(stick[DEAD_ZONE], stick[FULL]) && stick[CURVE] <= CUSTOM);
        let is_known = has_sticks
            && bytes[VIBRATION].iter().all(|level| *level <= 100)
            && bytes[OPTIONS..TRAVEL].iter().all(|option| *option <= 1)
            && is_range(bytes[TRAVEL], bytes[TRAVEL + 1])
            && is_range(bytes[TRAVEL + 2], bytes[TRAVEL + 3])
            && bytes[HAIR]
                .iter()
                .all(|mode| [HAIR_ON, HAIR_OFF].contains(mode));
        match is_known {
            true => Ok(Image { slot: 0, bytes }),
            false => Err(Error::OtherModel),
        }
    }

    fn describe(&self, image: &Image) -> Settings {
        let bytes = &image.bytes;
        let on = |place: usize| Input::Toggle(bytes[place] != 0);
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::Motor(Motor::Strong), strength(bytes[0]))
            .with(Setting::Motor(Motor::Weak), strength(bytes[1]))
            .with(Setting::NoDiagonals, on(NO_DIAGONALS))
            .with(Setting::SwapStickAndDpad, on(DPAD_SWAP));
        for (side, hand) in Hand::ALL.into_iter().enumerate() {
            let stick = &bytes[STICKS + STICK_SIZE * side..][..STICK_SIZE];
            let mut curves = vec![
                (0, t!("pad.curve.linear")),
                (1, t!("pad.curve.slow")),
                (2, t!("pad.curve.s")),
            ];
            if stick[CURVE] == CUSTOM {
                curves.push((CUSTOM.into(), t!("pad.curve.own")));
            }
            let curve = Input::choice(stick[CURVE].into(), &Choice::list(&curves));
            let shapes = [(0, t!("pad.shape.round")), (1, t!("pad.shape.raw"))];
            let shape = Input::choice(bytes[SHAPES + side].into(), &Choice::list(&shapes));
            let travel = &bytes[TRAVEL + 2 * side..];
            let is_hair = bytes[HAIR.start + side] == HAIR_ON;
            settings = settings
                .with(Setting::Stick(hand, StickPart::Shape), shape)
                .with(
                    Setting::Stick(hand, StickPart::Start),
                    memory::start(stick[DEAD_ZONE].into()),
                )
                .with(
                    Setting::Stick(hand, StickPart::End),
                    memory::end(stick[FULL].into()),
                )
                .with(Setting::Stick(hand, StickPart::Curve), curve)
                .with(
                    Setting::Travel(hand, TravelPart::Start),
                    memory::start(travel[0].into()),
                )
                .with(
                    Setting::Travel(hand, TravelPart::End),
                    memory::end(travel[1].into()),
                )
                .with(
                    Setting::Travel(hand, TravelPart::Hair),
                    Input::Toggle(is_hair),
                );
        }
        for (number, key) in KEYS.iter().enumerate() {
            let [count, target] = [0, 1].map(|n| bytes[REMAPS + 2 * number + n]);
            // Kilku klawiszy naraz pad nie odda w całości.
            if count > 1 {
                continue;
            }
            let is_extra = matches!(key.setting, Setting::PadExtra(_));
            let target = match target {
                0 => key.lite,
                NOTHING if is_extra => key.lite,
                target => target,
            };
            let mut all = targets(|key| key.lite);
            all.push(disabled(if is_extra { key.lite } else { NOTHING }));
            settings = settings.with(key.setting, Input::choice(target.into(), &all.into()));
        }
        settings
    }

    fn change(&self, image: &mut Image, setting: Setting, value: Value) -> Result<(), Error> {
        let bytes = &mut image.bytes;
        if let Some(number) = position(setting) {
            let target = byte(value)?;
            let own = target == KEYS[number].lite;
            let record = if own { [0, 0] } else { [1, target] };
            bytes[REMAPS + 2 * number..][..2].copy_from_slice(&record);
            return Ok(());
        }
        let side = |hand| usize::from(hand == Hand::Right);
        let place = match setting {
            Setting::Motor(Motor::Strong) => 0,
            Setting::Motor(Motor::Weak) => 1,
            Setting::NoDiagonals => NO_DIAGONALS,
            Setting::SwapStickAndDpad => DPAD_SWAP,
            Setting::Travel(hand, TravelPart::Start) => TRAVEL + 2 * side(hand),
            Setting::Travel(hand, TravelPart::End) => TRAVEL + 2 * side(hand) + 1,
            Setting::Travel(hand, TravelPart::Hair) => {
                let mode = if toggle(value)? { HAIR_ON } else { HAIR_OFF };
                bytes[HAIR.start + side(hand)] = mode;
                return Ok(());
            }
            Setting::Stick(hand, StickPart::Shape) => SHAPES + side(hand),
            Setting::Stick(hand, part) => {
                let stick = STICKS + STICK_SIZE * side(hand);
                match part {
                    StickPart::Start => stick + DEAD_ZONE,
                    StickPart::End => stick + FULL,
                    StickPart::Curve => {
                        let curve = byte(value)?;
                        if let Some(points) = PRESETS.get(usize::from(curve)) {
                            let stick = &mut bytes[stick..stick + STICK_SIZE];
                            stick[POINTS].copy_from_slice(points);
                            stick[CURVE..].copy_from_slice(&[curve, 100]);
                        }
                        return Ok(());
                    }
                    _ => return Err(Error::UnexpectedReply),
                }
            }
            _ => return Err(Error::UnexpectedReply),
        };
        bytes[place] = match value {
            Value::Toggle(on) => on.into(),
            value => byte(value)?,
        };
        Ok(())
    }

    fn store(&self, port: &mut dyn Port, now: &Image, wanted: &Image) -> Result<(), Error> {
        let (old, new) = (&now.bytes, &wanted.bytes);
        let has_changed = |places: Range<usize>| old[places.clone()] != new[places];
        if has_changed(VIBRATION) {
            let request = [VIBRATE, 1, 0x0d, 1, new[0], 3, 0, 0, new[1], 3, 0, 0];
            lite_write(port, request.to_vec())?;
        }
        let switches = OPTION_IDS.map(|id| (OPTION, id));
        let limits = TRAVEL_IDS.map(|id| (TRIGGER, id));
        for (place, (command, id)) in (OPTIONS..).zip(switches.into_iter().chain(limits)) {
            if has_changed(place..place + 1) {
                lite_write(port, option(command, id, true, new[place]))?;
            }
        }
        if has_changed(HAIR) {
            let [left, right] = [new[HAIR.start], new[HAIR.start + 1]];
            lite_write(port, vec![HAIR_TRIGGER, 1, left, right])?;
        }
        for (stick, id) in [(0, 1), (1, 2)] {
            let place = STICKS + STICK_SIZE * stick;
            let places = place..place + STICK_SIZE;
            if has_changed(places.clone()) {
                lite_write(port, [&[STICK, 1, 0x11, id], &new[places]].concat())?;
            }
        }
        for (number, key) in KEYS.iter().enumerate() {
            let place = REMAPS + 2 * number;
            if has_changed(place..place + 2) {
                let request = match new[place + 1] {
                    0 => vec![REMAP, 2, 9, key.lite, 0, 0, 0, 0],
                    target => vec![REMAP, 1, 9, key.lite, 1, target, 0, 0],
                };
                lite_write(port, request)?;
            }
        }
        Ok(())
    }
}

/// Super Nova przez odbiornik. Zapis zawsze odsyła cały blok z odczytu, a na
/// końcu osobne polecenie utrwala stronę ustawień.
pub struct SuperNova;

const MODEL: u8 = 3;
const LEVELS: Range<usize> = 0..6;
const STICK_BLOCK: usize = 21;
const TRIGGER_BLOCK: usize = 16;
const KEY_BLOCK: usize = 16;
const STICK_BLOCKS: usize = LEVELS.end;
const TRIGGER_BLOCKS: usize = STICK_BLOCKS + 2 * STICK_BLOCK;
const KEY_BLOCKS: usize = TRIGGER_BLOCKS + 2 * TRIGGER_BLOCK;
const SUPER_SIZE: usize = KEY_BLOCKS + KEY_BLOCK * KEYS.len();

/// Tu w bloku zaczyna się dziesięć liczb: martwa strefa, jej wyjście, trzy
/// punkty krzywej i to samo na końcu zakresu.
const STICK_POINTS: usize = 9;
const TRIGGER_POINTS: usize = 4;
const FACTORY_STICK: [u8; 10] = [5, 0, 20, 16, 53, 50, 85, 84, 100, 100];
const FACTORY_TRIGGER: [u8; 10] = [5, 0, 19, 16, 50, 50, 81, 84, 95, 100];
const CURVE_X: [usize; 3] = [2, 4, 6];
const END: usize = 8;
/// W węższym zakresie zaokrąglone punkty zlewają się i krzywa przepada na dobre.
const ROOM: u8 = 20;

const TURBO: usize = 8;
const REPEATS: usize = 9;
const TYPE: usize = 10;
const TARGET: usize = 12;
const TO_GAMEPAD: u8 = 1;
/// Kod większy od każdego przycisku. Oznacza czynność spoza tej listy.
const UNKNOWN: u32 = 0x100;

/// Dane jednego bloku: polecenie zapisu, polecenie odczytu, dodatek do pytania
/// i miejsce w kopii.
struct Block {
    group: u8,
    set: u8,
    get: u8,
    of: Vec<u8>,
    places: Range<usize>,
}

fn blocks() -> Vec<Block> {
    let block = |group, set, get, of: Vec<u8>, start: usize, size: usize| Block {
        group,
        set,
        get,
        of,
        places: start..start + size,
    };
    let mut all = vec![block(6, 1, 2, Vec::new(), LEVELS.start, LEVELS.end)];
    for side in 0..2u8 {
        let number = usize::from(side);
        let stick = STICK_BLOCKS + STICK_BLOCK * number;
        let trigger = TRIGGER_BLOCKS + TRIGGER_BLOCK * number;
        all.push(block(2, 1, 2, vec![side, 0], stick, STICK_BLOCK));
        all.push(block(3, 1, 2, vec![side], trigger, TRIGGER_BLOCK));
    }
    for (number, key) in KEYS.iter().enumerate() {
        let place = KEY_BLOCKS + KEY_BLOCK * number;
        all.push(block(5, 1, 2, vec![0, key.super_nova], place, KEY_BLOCK));
    }
    all
}

fn request(group: u8, command: u8, payload: &[u8]) -> Vec<u8> {
    let mut report = vec![7, payload.len() as u8 + 3, group, command];
    report.extend(payload);
    report.resize(32, 0);
    report
}

/// Dane z odpowiedzi `06 długość grupa polecenie dane`.
fn body(data: &[u8], group: u8, command: u8) -> Option<&[u8]> {
    let is_own = data.len() >= 4 && data[0] == 6 && data[2..4] == [group, command];
    let end = 1 + usize::from(*data.get(1)?);
    data.get(4..end).filter(|_| is_own)
}

fn super_read(
    port: &mut dyn Port,
    (group, command): (u8, u8),
    of: &[u8],
    size: usize,
) -> Result<Vec<u8>, Error> {
    let report = request(group, command, of);
    let is_reply = |data: &[u8]| {
        body(data, group, command).is_some_and(|body| body.len() >= size && body.starts_with(of))
    };
    for _ in 0..TRIES {
        port.send_output(&report)?;
        let reply = port.matching(6, PATIENCE, &is_reply)?;
        port.pause(SPACING);
        if let Some(reply) = reply {
            let data = body(&reply, group, command).unwrap_or_default();
            return Ok(data[..size].to_vec());
        }
    }
    Err(Error::Asleep)
}

/// Zapisu nie powtarzamy: po ciszy cały pad zostanie odczytany od nowa.
fn super_write(port: &mut dyn Port, group: u8, command: u8, payload: &[u8]) -> Result<(), Error> {
    port.send_output(&request(group, command, payload))?;
    let is_reply = |data: &[u8]| body(data, group, command).is_some_and(|body| body.len() == 1);
    let reply = port.matching(6, PATIENCE * 2, &is_reply)?;
    port.pause(SPACING);
    match reply
        .as_deref()
        .and_then(|reply| body(reply, group, command))
    {
        Some([0]) => Ok(()),
        Some(_) => Err(Error::NotConfirmed),
        None => Err(Error::Asleep),
    }
}

/// Przesuwa początek zakresu tak jak aplikacja GameSir, razem z poziomym
/// położeniem punktów krzywej. Fabryczną krzywą liczy od fabrycznych liczb,
/// żeby kolejne zmiany nie zbierały zaokrągleń.
fn move_start(points: &mut [u8], factory: [u8; 10], start: u8) -> Result<(), Error> {
    let end = points[END];
    if start >= end || points[0] >= end {
        return Err(Error::UnexpectedReply);
    }
    let part = |x: u8, start: u8, end: u8| {
        (f64::from(x) - f64::from(start)) / (f64::from(end) - f64::from(start))
    };
    let is_close = |place: usize| {
        let own = part(points[place], points[0], end);
        (own - part(factory[place], factory[0], factory[END])).abs() <= 0.05
    };
    let is_factory = [1, 3, 5, 7, END, 9]
        .into_iter()
        .all(|place| points[place] == factory[place])
        && CURVE_X.into_iter().all(is_close);
    for place in CURVE_X {
        let share = match is_factory {
            true => part(factory[place], factory[0], end),
            false => part(points[place], points[0], end),
        };
        let moved = f64::from(start) + share * f64::from(end - start);
        points[place] = (moved + 0.5 + 1e-9) as u8;
    }
    points[0] = start;
    Ok(())
}

impl SuperNova {
    /// Miejsce dziesięciu liczb i ich fabryczne wartości.
    fn points(setting: Setting) -> Option<(usize, [u8; 10])> {
        let side = |hand| usize::from(hand == Hand::Right);
        match setting {
            Setting::Stick(hand, StickPart::Start) => {
                let block = STICK_BLOCKS + STICK_BLOCK * side(hand);
                Some((block + STICK_POINTS, FACTORY_STICK))
            }
            Setting::Travel(hand, TravelPart::Start) => {
                let block = TRIGGER_BLOCKS + TRIGGER_BLOCK * side(hand);
                Some((block + TRIGGER_POINTS, FACTORY_TRIGGER))
            }
            _ => None,
        }
    }
}

impl Memory for SuperNova {
    fn load(&self, port: &mut dyn Port) -> Result<Image, Error> {
        // Ten sam odbiornik ma Tarantula Pro z innym układem ustawień.
        if super_read(port, (0x0a, 1), &[], 1)?[0] != MODEL {
            return Err(Error::OtherModel);
        }
        let mut bytes = vec![0; SUPER_SIZE];
        for block in blocks() {
            let command = (block.group, block.get);
            let data = super_read(port, command, &block.of, block.places.len())?;
            bytes[block.places].copy_from_slice(&data);
        }
        let ranges = Hand::ALL.into_iter().flat_map(|hand| {
            [
                Setting::Stick(hand, StickPart::Start),
                Setting::Travel(hand, TravelPart::Start),
            ]
        });
        let has_ranges = ranges.filter_map(Self::points).all(|(place, _)| {
            let points = &bytes[place..place + 10];
            points[0] < points[END] && points[END] <= 100
        });
        let has_keys = KEYS.iter().enumerate().all(|(number, key)| {
            let block = &bytes[KEY_BLOCKS + KEY_BLOCK * number..];
            block[6] == key.super_nova
        });
        let has_levels = bytes[..2].iter().all(|level| *level <= 100);
        match has_ranges && has_keys && has_levels {
            true => Ok(Image { slot: 0, bytes }),
            false => Err(Error::OtherModel),
        }
    }

    fn describe(&self, image: &Image) -> Settings {
        let bytes = &image.bytes;
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::Motor(Motor::Strong), strength(bytes[0]))
            .with(Setting::Motor(Motor::Weak), strength(bytes[1]));
        for hand in Hand::ALL {
            for setting in [
                Setting::Stick(hand, StickPart::Start),
                Setting::Travel(hand, TravelPart::Start),
            ] {
                let (place, _) = Self::points(setting).expect("gałka albo spust");
                // Końca zakresu nikt jeszcze w tym padzie nie zmienił.
                let highest = u32::from(bytes[place + END].saturating_sub(ROOM).max(1));
                let start = Input::range(bytes[place].into(), 0..=highest, 1, Unit::Percent);
                settings = settings.with(setting, start);
            }
        }
        for (number, key) in KEYS.iter().enumerate() {
            let block = &bytes[KEY_BLOCKS + KEY_BLOCK * number..][..KEY_BLOCK];
            let target = match block[TYPE..TARGET + 2] {
                [TO_GAMEPAD, 1, target, _] => target.into(),
                _ => UNKNOWN,
            };
            let mut all = targets(|key| key.super_nova);
            if matches!(key.setting, Setting::PadExtra(_)) {
                all.push(disabled(key.super_nova));
            }
            settings = settings.with(key.setting, Input::choice(target, &all.into()));
        }
        settings
    }

    fn change(&self, image: &mut Image, setting: Setting, value: Value) -> Result<(), Error> {
        let bytes = &mut image.bytes;
        if let Some((place, factory)) = Self::points(setting) {
            let start = byte(value)?;
            return match bytes[place] == start {
                true => Ok(()),
                false => move_start(&mut bytes[place..place + 10], factory, start),
            };
        }
        if let Some(position) = position(setting) {
            let block = &mut bytes[KEY_BLOCKS + KEY_BLOCK * position..][..KEY_BLOCK];
            let target = byte(value)?;
            let is_own = target == KEYS[position].super_nova && block[TURBO] == 0;
            block[REPEATS] = if is_own { 0 } else { block[REPEATS].max(1) };
            block[TYPE..].copy_from_slice(&[TO_GAMEPAD, 1, target, 0, 0, 0]);
            return Ok(());
        }
        let place = match setting {
            Setting::Motor(Motor::Strong) => 0,
            Setting::Motor(Motor::Weak) => 1,
            _ => return Err(Error::UnexpectedReply),
        };
        bytes[place] = number(value)? as u8;
        Ok(())
    }

    fn store(&self, port: &mut dyn Port, now: &Image, wanted: &Image) -> Result<(), Error> {
        for block in blocks() {
            let new = &wanted.bytes[block.places.clone()];
            if now.bytes[block.places] != *new {
                super_write(port, block.group, block.set, new)?;
            }
        }
        super_write(port, 8, 3, &[])
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::protocols::memory::tests::{
        FakePort, Pad, change, every_control_is_saved_alone, read,
    };

    struct FakeLite {
        vibration: [u8; 2],
        options: Vec<(u8, u8, u8)>,
        hair: [u8; 2],
        sticks: [[u8; 12]; 2],
        remaps: Vec<(u8, u8, u8)>,
        writes: Vec<Vec<u8>>,
    }

    fn lite() -> RefCell<FakeLite> {
        let stick = [5, 0, 25, 25, 50, 50, 75, 75, 100, 100, 0, 100];
        let switches = OPTION_IDS.map(|id| (OPTION, id, 0));
        let limits = [(5, 5), (6, 5), (7, 95), (8, 95)].map(|(id, value)| (TRIGGER, id, value));
        RefCell::new(FakeLite {
            vibration: [75, 75],
            options: switches.into_iter().chain(limits).collect(),
            hair: [HAIR_OFF; 2],
            sticks: [stick; 2],
            remaps: KEYS.iter().map(|key| (key.lite, 0, 0)).collect(),
            writes: Vec::new(),
        })
    }

    impl Pad for FakeLite {
        fn answer(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            assert_eq!((report.len(), report[0]), (65, 0));
            let data = &report[1..];
            let length = match data[0] {
                VIBRATE => 13,
                HAIR_TRIGGER => 5,
                STICK => 17,
                REMAP => 9,
                _ => 6,
            };
            let sum = data[..length - 1]
                .iter()
                .fold(0u8, |sum, b| sum.wrapping_add(*b));
            assert_eq!(data[length - 1], sum);
            assert!(data[length..].iter().all(|byte| *byte == 0));
            let mut reply = data.to_vec();
            let flag = if [HAIR_TRIGGER, STICK, REMAP].contains(&data[0]) {
                1
            } else {
                3
            };
            let is_write = data[flag] != 0;
            if is_write {
                self.writes.push(data[..length].to_vec());
            }
            match (data[0], is_write) {
                (VIBRATE, true) => {
                    self.vibration = [data[4], data[8]].map(|level| level / 25 * 25);
                }
                (VIBRATE, false) => (reply[4], reply[8]) = self.vibration.into(),
                (HAIR_TRIGGER, true) => self.hair = [data[2], data[3]],
                (HAIR_TRIGGER, false) => reply[2..4].copy_from_slice(&self.hair),
                (STICK, _) => {
                    let stick = &mut self.sticks[usize::from(data[3]) - 1];
                    match is_write {
                        true => stick.copy_from_slice(&data[4..16]),
                        false => reply[4..16].copy_from_slice(stick),
                    }
                }
                (REMAP, _) => {
                    let mut all = self.remaps.iter_mut();
                    let own = all.find(|(key, ..)| *key == data[3]).unwrap();
                    match data[1] {
                        0 => (reply[4], reply[5]) = (own.1, own.2),
                        1 => (own.1, own.2) = (data[4], data[5]),
                        _ => (own.1, own.2) = (0, 0),
                    }
                }
                (command, _) => {
                    let mut all = self.options.iter_mut();
                    let own = all
                        .find(|own| (own.0, own.1) == (command, data[1]))
                        .unwrap();
                    match is_write {
                        true => own.2 = data[4],
                        false => reply[4] = own.2,
                    }
                }
            }
            // Raporty stanu przychodzą między odpowiedziami.
            vec![vec![0xf4; 64], reply]
        }
    }

    #[test]
    fn every_control_of_nova_2_lite_is_stored() {
        let pad = lite();
        every_control_is_saved_alone(&Lite, &pad);
    }

    #[test]
    fn nova_2_lite_packets_match_the_observed_ones() {
        let pad = lite();
        let changes = [
            (Setting::Motor(Motor::Strong), Value::Number(50)),
            (Setting::PadExtra(Extra::L4), Value::Number(0xb4)),
            (
                Setting::PadButton(Button::East),
                Value::Number(NOTHING.into()),
            ),
            (
                Setting::Travel(Hand::Right, TravelPart::Start),
                Value::Number(9),
            ),
        ];
        change(&Lite, &pad, &changes).unwrap();
        let expected: [&[u8]; 4] = [
            &[0x25, 1, 0x0d, 1, 50, 3, 0, 0, 75, 3, 0, 0, 0xb7],
            &[7, 6, 6, 1, 9, 29],
            &[0xf1, 1, 9, 0xb5, 1, 0xd2, 0, 0, 0x83],
            &[0xf1, 1, 9, 0xcb, 1, 0xb4, 0, 0, 0x7b],
        ];
        assert_eq!(pad.borrow().writes, expected);
        let own = Value::Number(0xb5);
        change(&Lite, &pad, &[(Setting::PadButton(Button::East), own)]).unwrap();
        let reset = [0xf1, 2, 9, 0xb5, 0, 0, 0, 0, 0xb1];
        assert_eq!(*pad.borrow().writes.last().unwrap(), reset);
    }

    #[test]
    fn unknown_values_leave_nova_2_lite_with_its_battery() {
        let pad = lite();
        pad.borrow_mut().hair = [7, 2];
        let found = Lite.load(&mut FakePort::new(&pad));
        assert_eq!(found.err(), Some(Error::OtherModel));
        // Skrót z kilku klawiszy nie jest do zmiany.
        let pad = lite();
        pad.borrow_mut().remaps[0].1 = 2;
        pad.borrow_mut().remaps[0].2 = 0x74;
        let settings = read(&Lite, &pad);
        assert_eq!(settings.value(Setting::PadButton(Button::South)), None);
    }

    struct FakeSuper {
        model: u8,
        bytes: Vec<u8>,
        saved: Vec<u8>,
        /// Pad odrzuca zapis w tej grupie.
        refuses: Option<u8>,
        writes: Vec<Vec<u8>>,
    }

    fn super_nova() -> RefCell<FakeSuper> {
        let mut bytes = vec![75; LEVELS.end];
        for side in 0..2 {
            bytes.extend([side, 0, 0, 0, 0, 0, 0, 1, 0x32]);
            bytes.extend(FACTORY_STICK);
            bytes.extend([0, 0x32]);
        }
        for side in 0..2 {
            bytes.extend([side, 0, 0x0a, 0x14]);
            bytes.extend(FACTORY_TRIGGER);
            bytes.extend([0, 0x32]);
        }
        for Key { super_nova, .. } in KEYS {
            let own = super_nova;
            bytes.extend([0, own, 0, 0, 0, 0, own, 0, 0, 0, 1, 1, own, 0, 0, 0]);
        }
        RefCell::new(FakeSuper {
            model: MODEL,
            saved: bytes.clone(),
            bytes,
            refuses: None,
            writes: Vec::new(),
        })
    }

    impl Pad for FakeSuper {
        fn answer(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            assert_eq!((report.len(), report[0]), (32, 7));
            let (group, command) = (report[2], report[3]);
            let payload = &report[4..1 + usize::from(report[1])];
            let mut find = blocks().into_iter();
            let block = find.find(|block| block.group == group && payload.starts_with(&block.of));
            let data = match (group, command) {
                (0x0a, 1) => vec![self.model, 1, 6, 1, 2, 3, 4, 5, 6, 80, 0],
                (8, 3) => {
                    self.saved = self.bytes.clone();
                    vec![0]
                }
                (_, 2) => self.bytes[block.unwrap().places].to_vec(),
                (_, 1) if self.refuses == Some(group) => vec![1],
                (_, 1) => {
                    self.bytes[block.unwrap().places].copy_from_slice(payload);
                    self.writes.push(report[2..4 + payload.len()].to_vec());
                    vec![0]
                }
                other => panic!("polecenie {other:?}"),
            };
            let head = [6, data.len() as u8 + 3, group, command];
            let mut reply = [&head[..], &data].concat();
            reply.resize(64, 0);
            let mut state = vec![6, 0x1a, 0x0a, 3];
            state.resize(64, 0);
            vec![state, reply]
        }
    }

    #[test]
    fn every_control_of_super_nova_is_stored() {
        let pad = super_nova();
        every_control_is_saved_alone(&SuperNova, &pad);
        // Po powrocie do fabrycznych wartości nie zostaje ani jedna różnica.
        assert_eq!(pad.borrow().saved, super_nova().borrow().bytes);
    }

    #[test]
    fn super_nova_blocks_match_the_captures() {
        let pad = super_nova();
        // A jako B i martwa strefa lewej gałki 5 → 3, tak jak w nagraniach.
        let east = (Setting::PadButton(Button::South), Value::Number(0));
        let start = Setting::Stick(Hand::Left, StickPart::Start);
        change(&SuperNova, &pad, &[east, (start, Value::Number(3))]).unwrap();
        let writes = pad.borrow().writes.clone();
        let points = [3, 0, 18, 16, 52, 50, 85, 84, 100, 100];
        assert_eq!(writes[0][..2], [2, 1]);
        assert_eq!(writes[0][2 + STICK_POINTS..][..10], points);
        let key = [5, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 1, 1, 1, 0, 0, 0, 0];
        assert_eq!(writes[1], key);
    }

    #[test]
    fn a_curve_from_the_app_keeps_its_shape() {
        let mut points = [5, 0, 40, 10, 60, 30, 90, 70, 100, 100];
        move_start(&mut points, FACTORY_STICK, 24).unwrap();
        assert_eq!(points, [24, 0, 52, 10, 68, 30, 92, 70, 100, 100]);
        let refused = move_start(&mut points, FACTORY_STICK, 100);
        assert_eq!(refused, Err(Error::UnexpectedReply));
    }

    #[test]
    fn a_refused_write_and_another_pad_change_nothing() {
        let pad = super_nova();
        pad.borrow_mut().refuses = Some(6);
        let changes = [
            (Setting::Motor(Motor::Weak), Value::Number(25)),
            (Setting::PadExtra(Extra::R4), Value::Number(1)),
        ];
        let result = change(&SuperNova, &pad, &changes);
        assert_eq!(result, Err(Error::NotConfirmed));
        assert_eq!(pad.borrow().bytes, super_nova().borrow().bytes);
        pad.borrow_mut().model = 0;
        let found = SuperNova.load(&mut FakePort::new(&pad));
        assert_eq!(found.err(), Some(Error::OtherModel));
    }
}
