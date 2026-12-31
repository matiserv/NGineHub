//! Ustawienia 8BitDo Ultimate 2 Wireless: 1592 bajty z trzema profilami
//! i osobny wybór efektu diod. Układ pamięci i polecenia pochodzą
//! z 8bitdo-ultimate2-linux (MIT), opis: docs/review-pads.md.
//!
//! Kroki makr leżą poza tym rekordem, obok kluczy Bluetooth. Program ich nie
//! czyta i nigdy tam nie pisze.

use std::{ops::Range, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Error, Hand, Input, Origin, Setting, Settings, StickPart, Storage, TravelPart,
        Unit, Value,
    },
    gamepad::{Button, Extra, Marks, Motor},
    protocols::reports::Port,
    t,
};

use super::memory::{self, Image, Memory, byte, from_percent, number, to_percent, toggle};

const RECORD: usize = 1592;
/// Za rekordem trzymamy numer efektu, bo pad podaje go osobno.
const THEME: usize = RECORD;
const CHUNK: usize = 45;
const TRIES: usize = 4;
const PATIENCE: Duration = Duration::from_millis(500);
const SAVING: Duration = Duration::from_secs(3);
/// Pad potrzebuje chwili między ostatnią porcją a zapisem.
const BEFORE_COMMIT: Duration = Duration::from_millis(100);

const WRITE: u16 = 1;
const READ: u16 = 2;
const COMMIT: u16 = 6;
const REPORTS: u16 = 7;
const SET_THEME: u16 = 0x40;
const GET_THEME: u16 = 0x41;
const INFO: u16 = 0x0100;
/// Bez tego numeru pad przyjmuje zapis, ale zapomina go po wyłączeniu.
const TO_FLASH: u16 = 0x123;

/// Ten sam numer USB ma 8BitDo Pro 3 z innym układem pamięci, dlatego liczy się
/// numer, który podaje sam pad albo jego odbiornik.
const MODELS: [u16; 2] = [0x6012, 0x6013];

const ENABLED: u32 = 0x2020_0911;
const DISABLED: u32 = 0x2019_0000;
const PROFILES: u8 = 3;

const DYNAMIC: u32 = 2;
const WHEEL: u32 = 3;
const CUSTOM: u32 = 4;
const DARK: u32 = 5;

/// Kod czynności: jeden bit na przycisk, a zero nie robi nic.
const TARGETS: [(Button, u32); 19] = [
    (Button::South, 0x2000),
    (Button::East, 0x1000),
    (Button::West, 0x10),
    (Button::North, 0x20),
    (Button::Up, 0x200),
    (Button::Down, 0x100),
    (Button::Left, 0x80),
    (Button::Right, 0x40),
    (Button::LeftShoulder, 0x400),
    (Button::RightShoulder, 0x800),
    (Button::LeftTrigger, 0x4000),
    (Button::RightTrigger, 0x8000),
    (Button::LeftStick, 2),
    (Button::RightStick, 4),
    (Button::Select, 8),
    (Button::Start, 1),
    (Button::Home, 0x2_0000),
    (Button::Capture, 0x40_0000),
    // Gwiazdka nie ma odpowiednika na zwykłym padzie.
    (Button::Touchpad, STAR),
];
const STAR: u32 = 0x1_0000;

/// Przyciski w kolejności, w jakiej leżą w pamięci, z fabryczną czynnością.
const BUTTONS: [(Setting, u32); 22] = {
    use Button::*;
    const fn button(button: Button, code: u32) -> (Setting, u32) {
        (Setting::PadButton(button), code)
    }
    const fn extra(button: Extra, code: u32) -> (Setting, u32) {
        (Setting::PadExtra(button), code)
    }
    [
        button(South, 0x2000),
        button(East, 0x1000),
        button(West, 0x10),
        button(North, 0x20),
        button(LeftShoulder, 0x400),
        button(RightShoulder, 0x800),
        button(LeftTrigger, 0x4000),
        button(RightTrigger, 0x8000),
        button(LeftStick, 2),
        button(RightStick, 4),
        button(Select, 8),
        button(Start, 1),
        extra(Extra::Star, STAR),
        button(Home, 0x2_0000),
        button(Up, 0x200),
        button(Down, 0x100),
        button(Left, 0x80),
        button(Right, 0x40),
        extra(Extra::PR, 0),
        extra(Extra::PL, 0),
        extra(Extra::L4, 0),
        extra(Extra::R4, 0),
    ]
};

/// Przełączniki w jednym polu bitowym. Pozostałych bitów nikt nie opisał.
const FEATURES: [(Setting, u32); 7] = [
    (Setting::Stick(Hand::Left, StickPart::InvertX), 1),
    (Setting::Stick(Hand::Left, StickPart::InvertY), 2),
    (Setting::Stick(Hand::Right, StickPart::InvertX), 4),
    (Setting::Stick(Hand::Right, StickPart::InvertY), 8),
    (Setting::SwapSticks, 0x10),
    (Setting::SwapTriggers, 0x80),
    (Setting::SwapStickAndDpad, 0x100),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Rumble,
    Sticks,
    Triggers,
    Special,
    Mapping,
    Macros,
    TriggerRumble,
    Motion,
    Dynamic,
    Wheel,
    Custom,
}

impl Section {
    const ALL: [Self; 11] = [
        Self::Rumble,
        Self::Sticks,
        Self::Triggers,
        Self::Special,
        Self::Mapping,
        Self::Macros,
        Self::TriggerRumble,
        Self::Motion,
        Self::Dynamic,
        Self::Wheel,
        Self::Custom,
    ];

    /// Pierwszy bajt w rekordzie i długość razem ze znacznikiem.
    fn layout(self) -> (usize, usize) {
        match self {
            Self::Rumble => (116, 12),
            Self::Sticks => (152, 8),
            Self::Triggers => (176, 8),
            Self::Special => (200, 8),
            Self::Mapping => (224, 92),
            Self::Macros => (500, 216),
            Self::TriggerRumble => (1148, 8),
            Self::Motion => (1172, 12),
            Self::Dynamic => (1208, 12),
            Self::Wheel => (1244, 16),
            Self::Custom => (1292, 100),
        }
    }

    fn range(self, slot: u8) -> Range<usize> {
        let (start, size) = self.layout();
        let start = start + size * usize::from(slot);
        start..start + size
    }

    /// To, co aplikacja 8BitDo wpisuje do nowego profilu, bez znacznika.
    fn factory(self) -> Vec<u8> {
        let one = 1f32.to_le_bytes();
        match self {
            Self::Rumble => [one, one].concat(),
            Self::Sticks => vec![17, 128, 17, 128],
            Self::Triggers => vec![0, 255, 0, 255],
            Self::Special => vec![0; 4],
            Self::Mapping => BUTTONS
                .iter()
                .flat_map(|(_, code)| code.to_le_bytes())
                .collect(),
            Self::Macros => vec![0; 212],
            Self::TriggerRumble => vec![1, 100, 1, 100],
            Self::Motion => vec![0, 0, 0, 0, 0, 10, 40, 0],
            Self::Dynamic => [colour(Rgb(0x26, 0, 0x32)), colour(Rgb(8, 0x4e, 0x50))].concat(),
            Self::Wheel => {
                let colours = [colour(Rgb(0xcc, 0x62, 0)), colour(Rgb(0xcc, 0, 0))];
                [&colours.concat()[..], &[7, 0, 0, 0]].concat()
            }
            Self::Custom => colour(Rgb(0x7e, 0x32, 0)).repeat(24),
        }
    }
}

fn colour(Rgb(red, green, blue): Rgb) -> [u8; 4] {
    [blue, green, red, 0]
}

fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0xffff, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte), |crc, _| match crc & 1 {
            0 => crc >> 1,
            _ => (crc >> 1) ^ 0xa001,
        })
    })
}

fn u32_at(bytes: &[u8], place: usize) -> u32 {
    let four = bytes[place..place + 4].first_chunk();
    u32::from_le_bytes(*four.expect("cztery bajty"))
}

/// Pytanie bez sumy kontrolnej ma w jej miejscu zero, tak jak w aplikacji.
fn request(
    (command, sub): (u16, u16),
    data: &[u8],
    (total, offset): (usize, usize),
    is_checked: bool,
) -> Vec<u8> {
    let check = if is_checked { crc(data) } else { 0 };
    let mut report = vec![0x81, 4];
    for word in [command, sub, data.len() as u16, check] {
        report.extend(word.to_le_bytes());
    }
    for long in [total as u32, offset as u32] {
        report.extend(long.to_le_bytes());
    }
    report.extend(data);
    report.resize(64, 0);
    report
}

/// Dane odpowiedzi. Długość podaje nagłówek.
fn ask(
    port: &mut dyn Port,
    report: &[u8],
    patience: Duration,
) -> Result<Option<(usize, Vec<u8>)>, Error> {
    const DATA: usize = 18;
    let command = [report[2], report[3]];
    port.send_output(report)?;
    let is_reply =
        |data: &[u8]| data.len() >= 64 && data[..4] == [2, 4, 4, 0] && data[4..6] == command[..];
    let reply = port.matching(2, patience, &is_reply)?;
    Ok(reply.map(|reply| {
        let length = usize::from(u16::from_le_bytes([reply[6], reply[7]]));
        (length, reply[DATA..].to_vec())
    }))
}

fn command(port: &mut dyn Port, command: u16, sub: u16, patience: Duration) -> Result<(), Error> {
    let is_theme = command == SET_THEME;
    let report = request((command, sub), &[], (0, 0), is_theme);
    ask(port, &report, patience)?
        .map(|_| ())
        .ok_or(Error::Asleep)
}

fn read(port: &mut dyn Port, size: usize) -> Result<Vec<u8>, Error> {
    let mut record = Vec::with_capacity(size);
    let mut tries = 0;
    while record.len() < size {
        let wanted = CHUNK.min(size - record.len());
        let report = request((READ, 0), &vec![0; wanted], (size, record.len()), true);
        match ask(port, &report, PATIENCE)? {
            Some((length, data)) if length == wanted => record.extend(&data[..wanted]),
            _ => {
                tries += 1;
                if tries == TRIES {
                    return Err(Error::Asleep);
                }
                // Spóźniona odpowiedź nie może trafić w miejsce następnej.
                port.matching(2, PATIENCE / 5, &|_| false)?;
            }
        }
    }
    Ok(record)
}

fn write(port: &mut dyn Port, bytes: &[u8], range: Range<usize>) -> Result<(), Error> {
    let mut place = range.start;
    let mut tries = 0;
    while place < range.end {
        let part = &bytes[place..range.end.min(place + CHUNK)];
        let report = request((WRITE, 0), part, (RECORD, place), true);
        match ask(port, &report, PATIENCE)? {
            Some((length @ 1.., _)) => place += length.min(part.len()),
            _ => {
                tries += 1;
                if tries == TRIES {
                    return Err(Error::Asleep);
                }
            }
        }
    }
    Ok(())
}

pub struct Ultimate2;

impl Ultimate2 {
    fn section(image: &Image, section: Section) -> Vec<u8> {
        let bytes = &image.bytes[section.range(image.slot)];
        match u32_at(bytes, 0) {
            ENABLED => bytes[4..].to_vec(),
            // Wyłączonej części pad nie używa, więc obowiązują wartości fabryczne.
            _ => section.factory(),
        }
    }

    fn edit(image: &mut Image, section: Section, change: impl FnOnce(&mut [u8])) {
        let mut content = Self::section(image, section);
        change(&mut content);
        let range = section.range(image.slot);
        let bytes = [&ENABLED.to_le_bytes()[..], &content].concat();
        image.bytes[range].copy_from_slice(&bytes);
    }

    fn is_enabled(image: &Image, slot: u8) -> bool {
        slot < PROFILES && u32_at(&image.bytes, usize::from(slot) * 4) == ENABLED
    }

    /// Wyłączony profil zachowuje ustawienia, a skasowany dostaje fabryczne.
    fn enable(image: &mut Image, slot: u8, on: bool) {
        let place = usize::from(slot) * 4;
        let flag = u32_at(&image.bytes, place);
        if on && flag != DISABLED && flag != ENABLED {
            let start = 20 + 32 * usize::from(slot);
            let name = &mut image.bytes[start..start + 32];
            name.fill(0);
            let text = format!("Profile {}", slot + 1);
            for (pair, unit) in name
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(text.encode_utf16())
            {
                *pair = unit.to_be_bytes();
            }
            for section in Section::ALL {
                // Żyroskop w nowym profilu jest wyłączony, ale ma wartości.
                let flag = match section {
                    Section::Motion => DISABLED,
                    _ => ENABLED,
                };
                let bytes = [&flag.to_le_bytes()[..], &section.factory()].concat();
                image.bytes[section.range(slot)].copy_from_slice(&bytes);
            }
        }
        let flag = if on { ENABLED } else { DISABLED };
        image.bytes[place..place + 4].copy_from_slice(&flag.to_le_bytes());
    }

    fn lights(image: &Image, mut settings: Settings) -> Settings {
        let section = match u32::from(image.bytes[THEME]) {
            DYNAMIC => Section::Dynamic,
            WHEEL => Section::Wheel,
            CUSTOM => Section::Custom,
            _ => return settings,
        };
        let bytes = Self::section(image, section);
        let count = if section == Section::Custom { 1 } else { 2 };
        for number in 0..count {
            let place = usize::from(number) * 4;
            let colour = Rgb(bytes[place + 2], bytes[place + 1], bytes[place]);
            settings = settings.with(Setting::Colour(number + 1), Input::Colour(colour));
        }
        if section == Section::Wheel {
            let speed = Input::range(bytes[8].into(), 1..=15, 1, Unit::Level);
            settings = settings.with(Setting::Speed, speed);
        }
        settings
    }
}

/// Bajty zakresu gałki albo spustu, razem z pełną skalą.
fn travel(setting: Setting) -> Option<(Section, usize, u32)> {
    let side = |hand| if hand == Hand::Left { 0 } else { 2 };
    Some(match setting {
        Setting::Stick(hand, StickPart::Start) => (Section::Sticks, side(hand), 128),
        Setting::Stick(hand, StickPart::End) => (Section::Sticks, side(hand) + 1, 128),
        Setting::Travel(hand, TravelPart::Start) => (Section::Triggers, side(hand), 255),
        Setting::Travel(hand, TravelPart::End) => (Section::Triggers, side(hand) + 1, 255),
        _ => return None,
    })
}

fn targets() -> Vec<(u32, &'static str)> {
    let name = |button: Button| match button {
        Button::Touchpad => Extra::Star.label(),
        button => button.label(Marks::Letters),
    };
    let none = [(0, t!("device.key.disabled"))];
    let all = TARGETS.iter().map(|&(button, code)| (code, name(button)));
    all.chain(none).collect()
}

impl Memory for Ultimate2 {
    fn load(&self, port: &mut dyn Port) -> Result<Image, Error> {
        let info = ask(port, &request((INFO, 0), &[], (0, 0), false), PATIENCE)?;
        let (_, info) = info.ok_or(Error::Asleep)?;
        if !MODELS.contains(&u16::from_le_bytes([info[4], info[5]])) {
            return Err(Error::OtherModel);
        }
        let mut bytes = read(port, RECORD)?;
        let known = |place| [ENABLED, DISABLED, 0, u32::MAX].contains(&u32_at(&bytes, place));
        let is_whole = (0..PROFILES).all(|slot| {
            let mut sections = Section::ALL.iter();
            known(usize::from(slot) * 4) && sections.all(|section| known(section.range(slot).start))
        });
        // Konsola ma inne kody przycisków. Tego trybu nikt przez USB nie widział.
        let is_computer = [[1, 0], [3, 0]].contains(&[bytes[16], bytes[17]]);
        if !is_whole || !is_computer {
            return Err(Error::OtherModel);
        }
        let theme = ask(port, &request((GET_THEME, 0), &[], (0, 0), true), PATIENCE)?;
        let (length, theme) = theme.ok_or(Error::Asleep)?;
        if length == 0 {
            return Err(Error::UnexpectedReply);
        }
        bytes.push(theme[0]);
        let slot = bytes[18].min(PROFILES);
        Ok(Image { slot, bytes })
    }

    fn describe(&self, image: &Image) -> Settings {
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.physical_profile = Some(image.slot.into());
        for slot in 0..PROFILES {
            let is_on = Input::Toggle(Self::is_enabled(image, slot));
            settings = settings.with(Setting::PadProfile(slot + 1), is_on);
        }
        if !Self::is_enabled(image, image.slot) {
            settings.notice = Some(t!("pad.notice.built_in"));
            return settings;
        }
        settings.details = vec![(t!("device.profile").into(), (image.slot + 1).to_string())];
        let themes = Choice::list(&[
            (DARK, t!("device.light.off")),
            (CUSTOM, t!("device.light.static")),
            (DYNAMIC, t!("pad.light.dynamic")),
            (WHEEL, t!("pad.light.wheel")),
        ]);
        let theme = Input::choice(image.bytes[THEME].into(), &themes);
        settings = settings.with(Setting::Effect, theme);
        settings = Self::lights(image, settings);

        let rumble = Self::section(image, Section::Rumble);
        for (motor, place) in [(Motor::Strong, 0), (Motor::Weak, 4)] {
            let part = f32::from_bits(u32_at(&rumble, place));
            // Pusta pamięć daje wartość, która nie jest liczbą.
            let part = if part.is_finite() {
                part.clamp(0., 1.)
            } else {
                1.
            };
            let strength = memory::percent((part * 100.).round() as u32);
            settings = settings.with(Setting::Motor(motor), strength);
        }
        for hand in Hand::ALL {
            for (setting, is_start) in [
                (Setting::Stick(hand, StickPart::Start), true),
                (Setting::Stick(hand, StickPart::End), false),
                (Setting::Travel(hand, TravelPart::Start), true),
                (Setting::Travel(hand, TravelPart::End), false),
            ] {
                let (section, place, full) = travel(setting).expect("zakres");
                let raw = Self::section(image, section)[place];
                let part = to_percent(raw.into(), full);
                let input = match is_start {
                    true => memory::start(part),
                    false => memory::end(part),
                };
                settings = settings.with(setting, input);
            }
        }
        let features = u32_at(&Self::section(image, Section::Special), 0);
        for (setting, bit) in FEATURES {
            settings = settings.with(setting, Input::Toggle(features & bit != 0));
        }
        let mapping = Self::section(image, Section::Mapping);
        let targets = Choice::list(&targets());
        for (index, (setting, _)) in BUTTONS.into_iter().enumerate() {
            let target = Input::choice(u32_at(&mapping, index * 4), &targets);
            settings = settings.with(setting, target);
        }
        settings
    }

    fn change(&self, image: &mut Image, setting: Setting, value: Value) -> Result<(), Error> {
        if let Setting::PadProfile(profile @ 1..=PROFILES) = setting {
            Self::enable(image, profile - 1, toggle(value)?);
            return Ok(());
        }
        if image.slot >= PROFILES {
            return Err(Error::EmptyProfile);
        }
        let lights = match u32::from(image.bytes[THEME]) {
            DYNAMIC => Section::Dynamic,
            WHEEL => Section::Wheel,
            _ => Section::Custom,
        };
        if let Some((section, place, full)) = travel(setting) {
            let raw = from_percent(number(value)?, full) as u8;
            Self::edit(image, section, |bytes| bytes[place] = raw);
            return Ok(());
        }
        if let Some((_, bit)) = FEATURES.iter().find(|(own, _)| *own == setting) {
            let on = toggle(value)?;
            Self::edit(image, Section::Special, |bytes| {
                let features = u32_at(bytes, 0);
                let features = if on { features | bit } else { features & !bit };
                bytes[..4].copy_from_slice(&features.to_le_bytes());
            });
            return Ok(());
        }
        if let Some(index) = BUTTONS.iter().position(|(own, _)| *own == setting) {
            let code = number(value)?;
            Self::edit(image, Section::Mapping, |bytes| {
                bytes[index * 4..][..4].copy_from_slice(&code.to_le_bytes());
            });
            return Ok(());
        }
        match (setting, value) {
            (Setting::Effect, value) => image.bytes[THEME] = byte(value)?,
            (Setting::Speed, value) => {
                let speed = byte(value)?;
                Self::edit(image, Section::Wheel, |bytes| bytes[8] = speed);
            }
            (Setting::Colour(_), Value::Colour(new)) if lights == Section::Custom => {
                Self::edit(image, lights, |bytes| {
                    bytes.copy_from_slice(&colour(new).repeat(24));
                });
            }
            (Setting::Colour(number @ 1..=2), Value::Colour(new)) => {
                Self::edit(image, lights, |bytes| {
                    bytes[usize::from(number - 1) * 4..][..4].copy_from_slice(&colour(new));
                });
            }
            (Setting::Motor(motor @ (Motor::Strong | Motor::Weak)), value) => {
                let part = number(value)? as f32 / 100.;
                let place = if motor == Motor::Strong { 0 } else { 4 };
                Self::edit(image, Section::Rumble, |bytes| {
                    bytes[place..place + 4].copy_from_slice(&part.to_le_bytes());
                });
            }
            _ => return Err(Error::UnexpectedReply),
        }
        Ok(())
    }

    fn store(&self, port: &mut dyn Port, now: &Image, wanted: &Image) -> Result<(), Error> {
        let differs =
            |range: &Range<usize>| now.bytes[range.clone()] != wanted.bytes[range.clone()];
        // Aplikacja też wysyła całe części. Znaczniki profili idą na końcu.
        let slots = || (0..PROFILES).map(usize::from);
        let names = slots().map(|slot| 20 + 32 * slot..52 + 32 * slot);
        let sections =
            (0..PROFILES).flat_map(|slot| Section::ALL.into_iter().map(move |own| own.range(slot)));
        let flags = slots().map(|slot| 4 * slot..4 * slot + 4);
        let changed: Vec<_> = names.chain(sections).chain(flags).filter(differs).collect();
        if !changed.is_empty() {
            command(port, REPORTS, 0, PATIENCE)?;
            let written = changed
                .into_iter()
                .try_for_each(|range| write(port, &wanted.bytes, range));
            port.pause(BEFORE_COMMIT);
            let saved = written.and_then(|()| command(port, COMMIT, TO_FLASH, SAVING));
            // Bez tego pad przestałby wysyłać stan do gier.
            let resumed = command(port, REPORTS, 1, PATIENCE);
            saved.and(resumed)?;
        }
        if now.bytes[THEME] != wanted.bytes[THEME] {
            command(port, SET_THEME, wanted.bytes[THEME].into(), PATIENCE)?;
        }
        Ok(())
    }

    /// Suma rekordu nie ma znaczenia dla pada, a profil zmienia przycisk.
    fn is_same(&self, found: &Image, wanted: &Image) -> bool {
        const OWN: Range<usize> = 12..20;
        found.bytes.len() == wanted.bytes.len()
            && found.bytes[..OWN.start] == wanted.bytes[..OWN.start]
            && found.bytes[OWN.end..] == wanted.bytes[OWN.end..]
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::protocols::memory::tests::{
        FakePort, Pad, change, every_control_is_saved_alone, read,
    };

    struct Fake {
        model: u16,
        record: Vec<u8>,
        flash: Vec<u8>,
        theme: u8,
        reports: bool,
        /// Pad potwierdza porcję zapisu, ale jej nie przyjmuje.
        loses: bool,
        commands: Vec<u16>,
    }

    impl Fake {
        /// Profil 1 jest włączony i aktywny, pozostałych jeszcze nie ma.
        fn new() -> RefCell<Self> {
            let mut image = Image {
                slot: 0,
                bytes: vec![0xff; RECORD + 1],
            };
            image.bytes[..12].fill(0);
            image.bytes[16..20].copy_from_slice(&[3, 0, 0, 0]);
            Ultimate2::enable(&mut image, 0, true);
            let record = image.bytes[..RECORD].to_vec();
            RefCell::new(Self {
                model: 0x6012,
                flash: record.clone(),
                record,
                theme: DYNAMIC as u8,
                reports: true,
                loses: false,
                commands: Vec::new(),
            })
        }
    }

    impl Pad for Fake {
        fn answer(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            assert_eq!((report.len(), &report[..2]), (64, &[0x81, 4][..]));
            let word = |place| u16::from_le_bytes([report[place], report[place + 1]]);
            let (command, sub, length) = (word(2), word(4), usize::from(word(6)));
            let offset = u32_at(report, 14) as usize;
            let data = &report[18..18 + length];
            self.commands.push(command);
            let mut accepted = length;
            let reply = match command {
                INFO => {
                    let model = self.model.to_le_bytes();
                    vec![110, 0, 0, 0, model[0], model[1]]
                }
                READ => {
                    assert_eq!(word(8), crc(data));
                    self.record[offset..offset + length].to_vec()
                }
                WRITE => {
                    assert_eq!(word(8), crc(data));
                    assert!(!self.reports && (offset >= 20 || offset + length <= 12));
                    // Pad bywa zajęty i bierze tylko część porcji.
                    accepted = length.min(30);
                    if !self.loses {
                        self.record[offset..offset + accepted].copy_from_slice(&data[..accepted]);
                    }
                    Vec::new()
                }
                COMMIT => {
                    assert_eq!(sub, TO_FLASH);
                    self.flash = self.record.clone();
                    Vec::new()
                }
                REPORTS => {
                    self.reports = sub == 1;
                    Vec::new()
                }
                SET_THEME => {
                    self.theme = sub as u8;
                    Vec::new()
                }
                GET_THEME => {
                    accepted = 1;
                    vec![self.theme]
                }
                other => panic!("polecenie {other:#x}"),
            };
            let mut frame = vec![2, 4, 4, 0, report[2], report[3], accepted as u8, 0];
            frame.resize(18, 0);
            frame.extend(reply);
            frame.resize(64, 0);
            let mut state = vec![0; 64];
            state[0] = 1;
            vec![state, frame]
        }
    }

    #[test]
    fn the_checksum_is_the_one_from_the_app() {
        assert_eq!(crc(b"123456789"), 0x4b37);
        let report = request((READ, 0), &[0; 20], (20, 0), true);
        assert_eq!(report[..8], [0x81, 4, 2, 0, 0, 0, 20, 0]);
        assert_eq!(report.len(), 64);
    }

    #[test]
    fn sections_cover_the_whole_record_without_overlapping() {
        let mut taken = vec![0; RECORD];
        for slot in 0..PROFILES {
            for section in Section::ALL {
                let range = section.range(slot);
                assert_eq!(section.factory().len() + 4, range.len(), "{section:?}");
                taken[range].iter_mut().for_each(|count| *count += 1);
            }
        }
        assert!(taken[..116].iter().all(|count| *count == 0));
        assert!(taken[116..].iter().all(|count| *count == 1));
    }

    #[test]
    fn a_new_profile_has_the_factory_values() {
        let pad = Fake::new();
        let settings = read(&Ultimate2, &pad);
        assert_eq!(settings.is_on(Setting::PadProfile(1)), Some(true));
        assert_eq!(settings.is_on(Setting::PadProfile(2)), Some(false));
        let stick = |part| settings.number(Setting::Stick(Hand::Right, part));
        assert_eq!(stick(StickPart::Start), Some(13));
        assert_eq!(stick(StickPart::End), Some(100));
        assert_eq!(settings.number(Setting::Motor(Motor::Weak)), Some(100));
        let south = Setting::PadButton(Button::South);
        assert_eq!(settings.number(south), Some(0x2000));
        assert_eq!(settings.number(Setting::PadExtra(Extra::PL)), Some(0));
        assert_eq!(
            settings.colour(Setting::Colour(1)),
            Some(Rgb(0x26, 0, 0x32))
        );
        assert_eq!(
            settings.colour(Setting::Colour(2)),
            Some(Rgb(8, 0x4e, 0x50))
        );
    }

    #[test]
    fn every_control_reaches_the_flash_and_games_get_reports_again() {
        let pad = Fake::new();
        every_control_is_saved_alone(&Ultimate2, &pad);
        let pad = pad.borrow();
        assert!(pad.reports);
        assert_eq!(pad.flash, pad.record);
    }

    #[test]
    fn a_change_writes_only_its_own_section() {
        let pad = Fake::new();
        let before = pad.borrow().record.clone();
        let paddle = Setting::PadExtra(Extra::PL);
        change(&Ultimate2, &pad, &[(paddle, Value::Number(0x2000))]).unwrap();
        let after = pad.borrow().record.clone();
        let place = Section::Mapping.range(0).start + 4 + 19 * 4;
        let changed = place..place + 4;
        assert_eq!(memory::differences(&before, &after, 4), [changed]);
        assert_eq!(u32_at(&after, place), 0x2000);
    }

    #[test]
    fn another_theme_shows_its_own_colours() {
        let pad = Fake::new();
        let red = Value::Colour(Rgb(0x26, 0, 0x32));
        // Kolor taki sam jak w poprzednim efekcie też musi się zapisać.
        let changes = [
            (Setting::Effect, Value::Number(WHEEL)),
            (Setting::Colour(1), red),
            (Setting::Speed, Value::Number(15)),
        ];
        let settings = change(&Ultimate2, &pad, &changes).unwrap();
        assert_eq!(settings.value(Setting::Colour(1)), Some(red));
        assert_eq!(settings.colour(Setting::Colour(2)), Some(Rgb(0xcc, 0, 0)));
        assert_eq!(pad.borrow().theme, WHEEL as u8);
        let dark = change(&Ultimate2, &pad, &[(Setting::Effect, Value::Number(DARK))]).unwrap();
        assert_eq!(dark.value(Setting::Colour(1)), None);
    }

    #[test]
    fn a_pad_without_an_own_profile_can_get_one() {
        let pad = Fake::new();
        pad.borrow_mut().record[..12].fill(0);
        pad.borrow_mut().record[18] = 3;
        let settings = read(&Ultimate2, &pad);
        assert_eq!(settings.notice, Some(t!("pad.notice.built_in")));
        assert_eq!(settings.visible_controls().count(), 3);
        let second = Setting::PadProfile(2);
        change(&Ultimate2, &pad, &[(second, Value::Toggle(true))]).unwrap();
        let name: Vec<u8> = "Profile 2"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        assert_eq!(pad.borrow().record[52..52 + name.len()], name);
        // Wyłączony profil zachowuje ustawienia.
        let kept = pad.borrow().record[Section::Mapping.range(1)].to_vec();
        change(&Ultimate2, &pad, &[(second, Value::Toggle(false))]).unwrap();
        change(&Ultimate2, &pad, &[(second, Value::Toggle(true))]).unwrap();
        assert_eq!(pad.borrow().record[Section::Mapping.range(1)], kept);
    }

    #[test]
    fn the_pro_3_with_the_same_number_is_left_alone() {
        let pad = Fake::new();
        pad.borrow_mut().model = 0x6009;
        let found = Ultimate2.load(&mut FakePort::new(&pad));
        assert_eq!(found, Err(Error::OtherModel));
        assert_eq!(pad.borrow().commands, [INFO]);
        pad.borrow_mut().model = 0x6012;
        pad.borrow_mut().record[224] ^= 1;
        let found = Ultimate2.load(&mut FakePort::new(&pad));
        assert_eq!(found, Err(Error::OtherModel));
    }

    #[test]
    fn a_lost_write_is_reported_and_leaves_the_old_values() {
        let pad = Fake::new();
        pad.borrow_mut().loses = true;
        let before = read(&Ultimate2, &pad);
        let motor = (Setting::Motor(Motor::Strong), Value::Number(40));
        let result = change(&Ultimate2, &pad, &[motor]);
        assert_eq!(result, Err(Error::NotConfirmed));
        assert_eq!(read(&Ultimate2, &pad), before);
        assert!(pad.borrow().reports);
    }
}
