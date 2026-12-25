//! Xenon 770 (258A:0027). Ustawienia i przyciski leżą w dwóch blokach, które
//! mysz oddaje i przyjmuje w całości. Numer USB mają też myszy innych marek,
//! dlatego najpierw sprawdzamy wersję oprogramowania.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, MouseButton, Origin, Setting, Settings, Storage, Unit},
    protocols::{
        effects::{Effect, Effects, Paint, is_changed},
        mouse,
        reports::{Place, Port},
    },
    t,
};

use super::Family;

/// Jedyna wersja, której układ pamięci opisują źródła.
const FIRMWARE: &[u8] = b"3110";

const COMMAND: u8 = 0x05;
const COMMAND_SIZE: usize = 6;
const DATA: u8 = 0x04;
const DATA_SIZE: usize = 520;
/// Tyle mysz potrzebuje na przyjęcie wybranego profilu.
const PROFILE_DELAY: Duration = Duration::from_millis(20);

/// Pełna lista wysyłanych poleceń. Mysz zna też przejście w tryb aktualizacji.
/// Celowo go tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Firmware = 0x01,
    Profile = 0x02,
    Settings = 0x11,
    Buttons = 0x12,
}

/// Położenie pól razem z numerem raportu.
mod field {
    /// Liczba bajtów danych. Bez niej mysz nie zapisze bloku.
    pub const LENGTH: usize = 3;
    pub const POLLING_RATE: usize = 10;
    pub const STAGE_COUNT: usize = 11;
    /// Bit oznacza poziom pominięty przy przełączaniu.
    pub const SKIPPED_STAGES: usize = 12;
    pub const DPI: usize = 13;
    pub const DPI_COLOURS: usize = 29;
    pub const EFFECT: usize = 53;
    pub const BUTTONS: usize = 8;
}

const SETTINGS_LENGTH: u8 = 0x7b;
const BUTTONS_LENGTH: u8 = 0x50;
const STAGES: u8 = 6;
const RATES: [(u32, u8); 4] = [(125, 1), (250, 2), (500, 3), (1000, 4)];
const LOW_NIBBLE: u8 = 0x0f;

const STATIC: u8 = 2;
const BREATHING: u8 = 3;
const STATIC_COLOURS: u8 = 6;
const FLICKER: u8 = 7;

static EFFECTS: Effects = Effects {
    list: &[
        Effect::off(0, || t!("device.light.off")),
        Effect::still(STATIC, || t!("device.light.static")).painted(Paint::Chosen(1)),
        Effect::moving(1, || t!("device.light.prism")),
        Effect::moving(BREATHING, || t!("device.light.breathing")).painted(Paint::Chosen(7)),
        Effect::moving(4, || t!("device.light.tail")),
        Effect::moving(5, || t!("device.light.neon")),
        Effect::still(STATIC_COLOURS, || t!("device.light.static_colours"))
            .painted(Paint::Chosen(6)),
        Effect::moving(FLICKER, || t!("device.light.flicker")).painted(Paint::Chosen(2)),
        Effect::moving(8, || t!("device.light.stars")),
        Effect::moving(9, || t!("device.light.waves")),
    ],
    brightness: 1..=4,
    speed: 1..=3,
};

/// Każdy efekt ma własny bajt z jasnością i tempem.
fn level_field(effect: u8) -> Option<usize> {
    const FIELDS: [usize; 9] = [54, 56, 60, 83, 84, 85, 116, 123, 124];
    let index = usize::from(effect).checked_sub(1)?;
    FIELDS.get(index).copied()
}

/// Pierwszy kolor efektu. Następne leżą zaraz za nim.
fn colour_field(effect: u8) -> Option<usize> {
    match effect {
        STATIC => Some(57),
        BREATHING => Some(62),
        STATIC_COLOURS => Some(86),
        FLICKER => Some(117),
        _ => None,
    }
}

/// Przyciski i ich miejsca w bloku, liczone od 1.
const BUTTONS: [(MouseButton, usize); 14] = [
    (MouseButton::Left, 1),
    (MouseButton::Right, 2),
    (MouseButton::Middle, 3),
    (MouseButton::Extra(4), 4),
    (MouseButton::Extra(5), 5),
    (side(1), 12),
    (side(2), 9),
    (side(3), 6),
    (side(4), 13),
    (side(5), 10),
    (side(6), 7),
    (side(7), 14),
    (side(8), 11),
    (side(9), 8),
];

const fn side(number: u8) -> MouseButton {
    MouseButton::Side { panel: 9, number }
}

const LEFT_CLICK: u32 = action(0x11, 0x01, 0);

/// Działanie przycisku to jego cztery bajty z pamięci myszy.
const fn action(kind: u8, first: u8, second: u8) -> u32 {
    u32::from_be_bytes([kind, first, second, 0])
}

fn actions() -> Arc<[Choice]> {
    let special = [
        (action(0x50, 0x01, 0), t!("device.key.disabled")),
        (LEFT_CLICK, t!("device.key.left_click")),
        (action(0x11, 0x02, 0), t!("device.key.right_click")),
        (action(0x11, 0x04, 0), t!("device.key.middle_click")),
        (action(0x11, 0x08, 0), t!("device.mouse.back")),
        (action(0x11, 0x10, 0), t!("device.mouse.forward")),
        (action(0x42, 0x04, 0), t!("device.mouse.next_dpi")),
        (action(0x41, 0x01, 0), t!("device.mouse.dpi_up")),
        (action(0x41, 0x02, 0), t!("device.mouse.dpi_down")),
        (action(0x22, 0x40, 0), t!("device.key.volume_up")),
        (action(0x22, 0x80, 0), t!("device.key.volume_down")),
        (action(0x22, 0x10, 0), t!("device.key.mute")),
        (action(0x22, 0x08, 0), t!("device.key.play")),
        (action(0x22, 0x01, 0), t!("device.key.next")),
        (action(0x22, 0x02, 0), t!("device.key.previous")),
    ];
    let keys = mouse::keys().map(|(code, name)| (action(0x21, 0, code), name));
    let all: Vec<_> = special.into_iter().chain(keys).collect();
    Choice::list(&all)
}

fn send_command(port: &mut dyn Port, command: Command, argument: u8) -> Result<(), Error> {
    let mut report = [0; COMMAND_SIZE];
    report[..3].copy_from_slice(&[COMMAND, command as u8, argument]);
    port.send_feature(&report)
}

fn check_model(port: &mut dyn Port) -> Result<(), Error> {
    send_command(port, Command::Firmware, 0)?;
    let reply = port.feature(COMMAND, COMMAND_SIZE)?;
    if reply.get(2..) == Some(FIRMWARE) {
        Ok(())
    } else {
        Err(Error::OtherModel)
    }
}

fn active_profile(port: &mut dyn Port) -> Result<u8, Error> {
    send_command(port, Command::Profile, 0)?;
    let reply = port.feature(COMMAND, COMMAND_SIZE)?;
    match reply.get(2) {
        Some(&number @ 1..=3) => Ok(number),
        _ => Err(Error::UnexpectedReply),
    }
}

/// Nagłówek odpowiedzi powtarza polecenie, więc nie pomylimy bloków.
fn read_block(port: &mut dyn Port, command: Command) -> Result<Vec<u8>, Error> {
    send_command(port, command, 0)?;
    let mut block = port.feature(DATA, DATA_SIZE)?;
    if !block.starts_with(&[DATA, command as u8]) || block.len() < usize::from(SETTINGS_LENGTH) + 8
    {
        return Err(Error::UnexpectedReply);
    }
    block.resize(DATA_SIZE, 0);
    Ok(block)
}

fn colour_at(block: &[u8], at: usize) -> Rgb {
    Rgb(block[at], block[at + 1], block[at + 2])
}

fn set_colour(block: &mut [u8], at: usize, Rgb(red, green, blue): Rgb) {
    block[at..at + 3].copy_from_slice(&[red, green, blue]);
}

fn button_field(slot: usize) -> usize {
    field::BUTTONS + 4 * (slot - 1)
}

fn describe(block: &[u8], buttons: &[u8]) -> Settings {
    let skipped = block[field::SKIPPED_STAGES];
    let count = (0..STAGES)
        .filter(|stage| skipped & 1 << stage == 0)
        .count();
    let mut settings = Settings::new(Storage::Device, Origin::Device).with(
        Setting::DpiStageCount,
        Input::range(count as u32, 1..=STAGES.into(), 1, Unit::Level),
    );
    let rate = block[field::POLLING_RATE] & LOW_NIBBLE;
    if let Some(hertz) = mouse::rate_from_code(&RATES, rate) {
        settings = settings.with(Setting::PollingRate, mouse::polling_rate(hertz, 1000));
    }
    for (stage, number) in (0..).zip(1..=STAGES) {
        // Wzór potwierdzono do 6200 DPI. Wyższe wartości zostają bez zmian.
        let dpi = (u32::from(block[field::DPI + stage]) + 1) * 100;
        let colour = colour_at(block, field::DPI_COLOURS + 3 * stage);
        settings = settings
            .with(Setting::DpiStage(number), mouse::dpi(dpi, 200..=6200, 100))
            .with(Setting::DpiStageColour(number), Input::Colour(colour));
    }
    describe_lighting(describe_buttons(settings, buttons), block)
}

fn describe_buttons(mut settings: Settings, buttons: &[u8]) -> Settings {
    let actions = actions();
    for (button, slot) in BUTTONS {
        let at = button_field(slot);
        let current = u32::from_be_bytes(buttons[at..at + 4].try_into().unwrap());
        // Bez lewego przycisku trudno cokolwiek cofnąć.
        if button == MouseButton::Left && current == LEFT_CLICK {
            continue;
        }
        settings = settings.with(Setting::Button(button), Input::choice(current, &actions));
    }
    settings
}

fn describe_lighting(settings: Settings, block: &[u8]) -> Settings {
    let effect = block[field::EFFECT];
    let mut look = EFFECTS.usual(effect);
    if let Some(at) = level_field(effect) {
        look.brightness = (block[at] >> 4).into();
        look.speed = (block[at] & LOW_NIBBLE).into();
    }
    if let (Some(first), Some(count)) = (colour_field(effect), colour_count(effect)) {
        for (index, colour) in look.colours.iter_mut().take(count).enumerate() {
            *colour = colour_at(block, first + 3 * index);
        }
    }
    EFFECTS.describe(settings, &look)
}

fn colour_count(effect: u8) -> Option<usize> {
    match EFFECTS.find(effect)?.paint {
        Paint::Chosen(count) => Some(count.into()),
        _ => None,
    }
}

fn set_lighting(block: &mut [u8], after: &Settings) -> Result<(), Error> {
    let look = EFFECTS.look(after);
    let effect = EFFECTS.find(look.effect).ok_or(Error::UnexpectedReply)?;
    block[field::EFFECT] = look.effect;
    if let Some(at) = level_field(look.effect) {
        let speed = if effect.speed {
            look.speed as u8
        } else {
            block[at] & LOW_NIBBLE
        };
        block[at] = (look.brightness as u8) << 4 | speed;
    }
    if let (Some(first), Some(count)) = (colour_field(look.effect), colour_count(look.effect)) {
        for (index, colour) in look.colours.into_iter().take(count).enumerate() {
            set_colour(block, first + 3 * index, colour);
        }
    }
    Ok(())
}

fn apply(block: &mut [u8], before: &Settings, after: &Settings) -> Result<(), Error> {
    let changes = after.changed_from(before);
    for &setting in &changes {
        let number = after.number(setting).unwrap_or_default();
        match setting {
            Setting::PollingRate => {
                let code = mouse::rate_code(&RATES, number).ok_or(Error::UnexpectedReply)?;
                let byte = &mut block[field::POLLING_RATE];
                *byte = *byte & !LOW_NIBBLE | code;
            }
            Setting::DpiStageCount => {
                let all = (1 << STAGES) - 1;
                let skipped = all & !((1 << number) - 1);
                let byte = &mut block[field::SKIPPED_STAGES];
                *byte = *byte & !all | skipped;
                let byte = &mut block[field::STAGE_COUNT];
                *byte = *byte & !LOW_NIBBLE | number as u8;
            }
            Setting::DpiStage(stage) => {
                block[field::DPI + usize::from(stage) - 1] = (number / 100 - 1) as u8;
            }
            Setting::DpiStageColour(stage) => {
                let at = field::DPI_COLOURS + 3 * (usize::from(stage) - 1);
                set_colour(block, at, after.colour(setting).unwrap_or_default());
            }
            _ => {}
        }
    }
    if is_changed(&changes) {
        set_lighting(block, after)?;
    }
    Ok(())
}

fn apply_buttons(buttons: &mut [u8], before: &Settings, after: &Settings) {
    for (button, slot) in BUTTONS {
        let setting = Setting::Button(button);
        if let Some(action) = after.number(setting)
            && before.number(setting) != Some(action)
        {
            let at = button_field(slot);
            buttons[at..at + 4].copy_from_slice(&action.to_be_bytes());
        }
    }
}

pub struct Xenon770;

impl Family for Xenon770 {
    const PLACE: Place = Place {
        interface: Some(1),
        usages: &[(0xff00, Some(0x01))],
    };

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        check_model(port)?;
        let block = read_block(port, Command::Settings)?;
        let buttons = read_block(port, Command::Buttons)?;
        Ok(describe(&block, &buttons))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        check_model(port)?;
        let profile = active_profile(port)?;
        let old_buttons = read_block(port, Command::Buttons)?;
        let mut buttons = old_buttons.clone();
        apply_buttons(&mut buttons, before, after);
        let old = read_block(port, Command::Settings)?;
        let mut block = old.clone();
        apply(&mut block, before, after)?;

        let new_buttons = buttons != old_buttons;
        if !new_buttons && block == old {
            return Ok(());
        }
        if new_buttons {
            buttons[field::LENGTH] = BUTTONS_LENGTH;
            port.send_feature(&buttons)?;
        }
        // Program producenta po przyciskach zawsze wysyła też ustawienia.
        block[field::LENGTH] = SETTINGS_LENGTH;
        port.send_feature(&block)?;
        send_command(port, Command::Profile, profile)?;
        port.pause(PROFILE_DELAY);

        let saved = read_block(port, Command::Settings)?;
        let data = field::LENGTH + 1..usize::from(SETTINGS_LENGTH) + 8;
        if saved[data.clone()] == block[data] {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        EFFECTS.reshape(changed, draft)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::save, *};
    use ngine_core::device::Value;

    struct FakeMouse {
        firmware: [u8; 4],
        settings: Vec<u8>,
        buttons: Vec<u8>,
        pending: u8,
        /// Udaje mysz, która po cichu odrzuca zapis.
        forgets: bool,
        writes: Vec<u8>,
    }

    impl FakeMouse {
        fn new() -> Self {
            let mut settings: Vec<u8> = (0..DATA_SIZE).map(|index| index as u8).collect();
            settings[..4].copy_from_slice(&[DATA, 0x11, 0, 0]);
            settings[131..].fill(0);
            settings[10..19].copy_from_slice(&[0x04, 0x16, 0xc0, 3, 7, 0x0b, 0x11, 0x45, 0x1f]);
            settings[field::EFFECT] = STATIC;
            settings[56] = 0x42;
            let mut buttons = vec![0; DATA_SIZE];
            buttons[..2].copy_from_slice(&[DATA, 0x12]);
            for slot in 1..=20 {
                let at = button_field(slot);
                buttons[at..at + 2].copy_from_slice(&[0x50, 0x01]);
            }
            buttons[8..12].copy_from_slice(&LEFT_CLICK.to_be_bytes());
            // Fabryczna seria kliknięć, której panel nie nazywa.
            let at = button_field(9);
            buttons[at..at + 4].copy_from_slice(&[0x31, 0x01, 0x32, 0x03]);
            Self {
                firmware: *b"3110",
                settings,
                buttons,
                pending: 0,
                forgets: false,
                writes: Vec::new(),
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            match report[0] {
                COMMAND => {
                    assert_eq!(report.len(), COMMAND_SIZE);
                    assert!([0x01, 0x02, 0x11, 0x12].contains(&report[1]));
                    self.pending = report[1];
                }
                DATA => {
                    assert_eq!(report.len(), DATA_SIZE);
                    self.writes.push(report[1]);
                    let (block, length) = match report[1] {
                        0x11 => (&mut self.settings, SETTINGS_LENGTH),
                        0x12 => (&mut self.buttons, BUTTONS_LENGTH),
                        _ => panic!("nieznany blok"),
                    };
                    assert_eq!(report[3], length);
                    if !self.forgets {
                        block.copy_from_slice(report);
                        block[3] = 0;
                    }
                }
                _ => panic!("nieznany raport"),
            }
            Ok(())
        }

        fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
            Ok(match (id, self.pending) {
                (COMMAND, 0x01) => [&[COMMAND, 0x01], self.firmware.as_slice()].concat(),
                (COMMAND, 0x02) => vec![COMMAND, 0x02, 1, 0, 0, 0],
                (DATA, 0x11) => self.settings[..length].to_vec(),
                (DATA, 0x12) => self.buttons[..length].to_vec(),
                _ => panic!("odczyt bez polecenia"),
            })
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn a_mouse_is_described_from_its_memory() {
        let settings = Xenon770.read(&mut FakeMouse::new()).unwrap();
        let number = |setting| settings.number(setting);
        assert_eq!(number(Setting::PollingRate), Some(1000));
        assert_eq!(number(Setting::DpiStageCount), Some(6));
        assert_eq!(number(Setting::DpiStage(3)), Some(1200));
        assert_eq!(number(Setting::Brightness), Some(4));
        assert_eq!(number(Setting::Speed), None);
        assert_eq!(settings.colour(Setting::Colour(1)), Some(Rgb(57, 58, 59)));
        assert_eq!(number(Setting::Button(MouseButton::Left)), None);
        assert_eq!(number(Setting::Button(side(2))), Some(0x3101_3203));
    }

    #[test]
    fn unknown_bytes_and_unverified_sensitivity_survive_a_save() {
        let mut mouse = FakeMouse::new();
        let old = mouse.settings.clone();
        let changes = [
            (Setting::DpiStage(1), Value::Number(6200)),
            (Setting::DpiStageCount, Value::Number(4)),
            (Setting::PollingRate, Value::Number(500)),
        ];
        save(&Xenon770, &mut mouse, &changes).unwrap();
        assert_eq!(mouse.writes, [0x11]);
        // Piąty poziom ma wartość spoza sprawdzonego zakresu.
        assert_eq!(
            mouse.settings[10..19],
            [0x03, 0x14, 0xf0, 61, 7, 0x0b, 0x11, 0x45, 0x1f]
        );
        assert_eq!(mouse.settings[19..], old[19..]);
        assert_eq!(mouse.settings[4..10], old[4..10]);
    }

    #[test]
    fn buttons_are_saved_before_the_settings_block() {
        let mut mouse = FakeMouse::new();
        let old = mouse.buttons.clone();
        let action = action(0x21, 0, 0x1f);
        let change = (Setting::Button(side(1)), Value::Number(action));
        save(&Xenon770, &mut mouse, &[change]).unwrap();
        assert_eq!(mouse.writes, [0x12, 0x11]);
        let at = button_field(12);
        assert_eq!(mouse.buttons[at..at + 4], [0x21, 0, 0x1f, 0]);
        assert_eq!(mouse.buttons[..at], old[..at]);
        assert_eq!(mouse.buttons[at + 4..], old[at + 4..]);
    }

    #[test]
    fn each_effect_changes_only_its_own_fields() {
        let mut mouse = FakeMouse::new();
        let old = mouse.settings.clone();
        let changes = [
            (Setting::Effect, Value::Number(FLICKER.into())),
            (Setting::Brightness, Value::Number(2)),
            (Setting::Speed, Value::Number(3)),
            (Setting::Colour(2), Value::Colour(Rgb(1, 2, 3))),
        ];
        save(&Xenon770, &mut mouse, &changes).unwrap();
        assert_eq!(mouse.settings[field::EFFECT], FLICKER);
        assert_eq!(mouse.settings[116], 0x23);
        assert_eq!(mouse.settings[120..123], [1, 2, 3]);
        assert_eq!(mouse.settings[54..116], old[54..116]);
        assert_eq!(mouse.settings[123..], old[123..]);
    }

    #[test]
    fn a_rejected_save_is_reported() {
        let mut mouse = FakeMouse::new();
        mouse.forgets = true;
        let change = (Setting::DpiStage(1), Value::Number(900));
        let result = save(&Xenon770, &mut mouse, &[change]);
        assert_eq!(result.unwrap_err(), Error::NotConfirmed);
    }

    #[test]
    fn nothing_is_written_without_a_change_or_to_another_model() {
        let mut mouse = FakeMouse::new();
        save(&Xenon770, &mut mouse, &[]).unwrap();
        assert!(mouse.writes.is_empty());
        // Gamepower Icarus ma ten sam numer USB.
        mouse.firmware = *b"V901";
        assert_eq!(Xenon770.read(&mut mouse).unwrap_err(), Error::OtherModel);
        assert_eq!(mouse.pending, 0x01);
    }

    #[test]
    fn firmware_update_mode_does_not_exist() {
        use Command::*;
        for command in [Firmware, Profile, Settings, Buttons] {
            // Nowy wariant wymusi świadome uzupełnienie tej listy.
            match command {
                Firmware | Profile | Settings | Buttons => {}
            }
            assert_ne!(command as u8, 0x75);
        }
    }
}
