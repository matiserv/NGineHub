//! Tłumaczenie bloków pamięci na ustawienia panelu i z powrotem.

use std::sync::Arc;

use super::keymap::{Action, actions, snap_keys};
use super::link::{Block, Info, Keyboard, Port};
use super::{Link, Model};
use crate::config::Rgb;
use crate::device::{
    Choice, Error, Input, Magnetic, Origin, Profiles, Setting, Settings, SnapPair, Storage, Unit,
};
use crate::t;

/// Położenie pól w bloku ustawień.
mod general {
    pub const LOCKS: usize = 1;
    pub const LIGHTING_TIMEOUT: usize = 3;
    pub const KEY_DELAY: usize = 4;
    pub const POLLING_RATE: usize = 5;
    pub const TOP_DEAD_ZONE: usize = 8;
    pub const BOTTOM_DEAD_ZONE: usize = 9;
    pub const STABILITY_MODE: usize = 11;
    pub const AUTO_CALIBRATION: usize = 14;
}

/// Położenie pól w bloku podświetlenia.
mod light {
    pub const EFFECT: usize = 0;
    pub const FIRST_COLOUR: usize = 1;
    pub const SECOND_COLOUR: usize = 5;
    pub const DEVICE_COLOURS: usize = 8;
    pub const BRIGHTNESS: usize = 9;
    pub const SPEED: usize = 10;
    pub const DIRECTION: usize = 11;
    /// Stałe znaczniki, które konfigurator dopisuje do każdego zapisu.
    pub const MARKERS: [(usize, u8); 3] = [(4, 0xff), (14, 0xaa), (15, 0x55)];
}

/// Rekord klawisza magnetycznego. Liczby zapisane są od młodszego bajtu.
mod magnetic {
    pub const RECORD: usize = 8;
    pub const ACTUATION: usize = 2;
    pub const RAPID_PRESS: usize = 4;
    pub const RAPID_RELEASE: usize = 6;
}

const PER_KEY_COLOURS: u32 = 0x80;
/// Efekty zależne od barwy, których nie ma w klawiaturach z białym światłem.
const COLOUR_ONLY_EFFECTS: [u32; 3] = [6, 8, PER_KEY_COLOURS];
const SNAP_PAIRS: [SnapPair; 2] = [SnapPair::LeftRight, SnapPair::ForwardBack];
/// Producent ostrzega przed Rapid Trigger poniżej 0,04 mm.
const RAPID_LIMITS: std::ops::RangeInclusive<u32> = 5..=320;
const RAPID_DEFAULT: u32 = 10;

const LOCKS: [(Setting, u8); 3] = [
    (Setting::LockWindowsKey, 1 << 0),
    (Setting::LockAltTab, 1 << 1),
    (Setting::LockAltF4, 1 << 2),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Memory {
    settings: Vec<u8>,
    keys: Vec<u8>,
    fn_keys: Vec<u8>,
    lighting: Vec<u8>,
    /// Tylko w klawiaturach magnetycznych.
    actuation: Option<Vec<u8>>,
}

impl Memory {
    pub fn read<P: Port>(model: &Model, keyboard: &mut Keyboard<P>) -> Result<Self, Error> {
        Ok(Self {
            settings: keyboard.read(Block::Settings)?,
            keys: keyboard.read(Block::Keys)?,
            fn_keys: keyboard.read(Block::FnKeys)?,
            lighting: keyboard.read(Block::Lighting)?,
            actuation: match model.magnetic.is_some() {
                true => Some(keyboard.read(Block::Actuation)?),
                false => None,
            },
        })
    }

    /// Niezmienionych bloków nie zapisujemy, żeby nie zużywać pamięci.
    pub fn write_changes<P: Port>(
        &self,
        old: &Self,
        keyboard: &mut Keyboard<P>,
    ) -> Result<(), Error> {
        let blocks = [
            (Block::Settings, &self.settings, &old.settings),
            (Block::Keys, &self.keys, &old.keys),
            (Block::FnKeys, &self.fn_keys, &old.fn_keys),
            (Block::Lighting, &self.lighting, &old.lighting),
        ];
        for (block, new, old) in blocks {
            if new != old {
                keyboard.write(block, new)?;
            }
        }
        match (&self.actuation, &old.actuation) {
            (Some(new), Some(old)) if new != old => keyboard.write(Block::Actuation, new),
            _ => Ok(()),
        }
    }

    pub fn describe(&self, model: &Model, info: Info) -> Settings {
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.battery_percent = battery(model, info);
        settings.profiles = (info.profiles > 1).then_some(Profiles {
            active: info.active_profile,
            count: info.profiles,
        });
        settings.can_restore_factory = true;
        let settings = self.describe_lighting(settings, model);
        let settings = self.describe_general(settings, model);
        let settings = self.describe_keys(settings, model);
        self.describe_magnetic(settings, model, info)
    }

    fn describe_lighting(&self, mut settings: Settings, model: &Model) -> Settings {
        let field = |offset: usize| u32::from(self.lighting[offset]);
        let level = |offset| Input::range(field(offset), 1..=model.light_levels, 1, Unit::Level);
        settings = settings
            .with(
                Setting::Effect,
                Input::choice(field(light::EFFECT), &effects(model)),
            )
            .with(Setting::Brightness, level(light::BRIGHTNESS))
            .with(Setting::Speed, level(light::SPEED))
            .with(
                Setting::Direction,
                Input::choice(field(light::DIRECTION), &directions()),
            );
        if model.link == Link::Receiver {
            let minutes = u32::from(self.settings[general::LIGHTING_TIMEOUT]);
            settings = settings.with(
                Setting::LightingTimeout,
                Input::range(minutes, 0..=30, 1, Unit::MinutesOrOff),
            );
        }
        if model.white_only {
            return settings;
        }
        settings
            .with(
                Setting::RandomColour,
                Input::Toggle(self.lighting[light::DEVICE_COLOURS] != 0),
            )
            .with(
                Setting::Colour(1),
                Input::Colour(self.colour(light::FIRST_COLOUR)),
            )
            .with(
                Setting::Colour(2),
                Input::Colour(self.colour(light::SECOND_COLOUR)),
            )
    }

    fn describe_general(&self, mut settings: Settings, model: &Model) -> Settings {
        if model.key_delay {
            let delay = u32::from(self.settings[general::KEY_DELAY]);
            settings = settings.with(
                Setting::Debounce,
                Input::range(delay, 1..=5, 1, Unit::Level),
            );
        }
        for (setting, bit) in LOCKS {
            let locked = self.settings[general::LOCKS] & bit != 0;
            settings = settings.with(setting, Input::Toggle(locked));
        }
        settings
    }

    fn describe_keys(&self, mut settings: Settings, model: &Model) -> Settings {
        let options = actions();
        for (slot, code) in model.layout.keys() {
            let input = |keys| Input::choice(Action::read(keys, slot).number(), &options);
            settings = settings
                .with(Setting::Key(code), input(&self.keys))
                .with(Setting::FnKey(code), input(&self.fn_keys));
        }
        for pair in SNAP_PAIRS {
            settings = settings.with(
                Setting::SnapTap(pair),
                Input::Toggle(self.snap_tap(model, pair)),
            );
        }
        settings
    }

    fn describe_magnetic(&self, settings: Settings, model: &Model, info: Info) -> Settings {
        let (Some(actuation), Some(deepest)) = (&self.actuation, model.magnetic) else {
            return settings;
        };
        let travel = |slot: usize, field: usize, scale: u32| {
            let at = slot * magnetic::RECORD + field;
            u32::from(u16::from_le_bytes([actuation[at], actuation[at + 1]])) / scale
        };
        let rapid = |slot, field| match travel(slot, field, rapid_scale(info)) {
            0 => RAPID_DEFAULT,
            distance => distance,
        };
        let is_rapid = |slot| {
            travel(slot, magnetic::RAPID_PRESS, 1) + travel(slot, magnetic::RAPID_RELEASE, 1) > 0
        };
        let first = model.layout.slot(0x04);
        let point = |slot| {
            Input::range(
                travel(slot, magnetic::ACTUATION, actuation_scale(info)),
                10..=deepest,
                5,
                Unit::Travel,
            )
        };
        let span = |slot, field| Input::range(rapid(slot, field), RAPID_LIMITS, 5, Unit::Travel);
        let mut settings = settings;
        for (slot, key) in model.layout.keys() {
            let field = |parameter| Setting::Magnetic(u16::from(key), parameter);
            settings = settings
                .with(field(Magnetic::Actuation), point(slot))
                .with(field(Magnetic::Rapid), Input::Toggle(is_rapid(slot)))
                .with(field(Magnetic::Press), span(slot, magnetic::RAPID_PRESS))
                .with(
                    field(Magnetic::Release),
                    span(slot, magnetic::RAPID_RELEASE),
                );
        }
        let general = |offset: usize| self.settings[offset];
        let dead_zone = |offset| Input::range(u32::from(general(offset)), 0..=50, 1, Unit::Travel);
        settings
            .with(
                Setting::PollingRate,
                Input::choice(u32::from(general(general::POLLING_RATE)), &polling_rates()),
            )
            .with(Setting::ActuationPoint, point(first))
            .with(Setting::RapidTrigger, Input::Toggle(is_rapid(first)))
            .with(
                Setting::RapidTriggerPress,
                span(first, magnetic::RAPID_PRESS),
            )
            .with(
                Setting::RapidTriggerRelease,
                span(first, magnetic::RAPID_RELEASE),
            )
            .with(Setting::TopDeadZone, dead_zone(general::TOP_DEAD_ZONE))
            .with(
                Setting::BottomDeadZone,
                dead_zone(general::BOTTOM_DEAD_ZONE),
            )
            .with(
                Setting::StabilityMode,
                Input::Toggle(general(general::STABILITY_MODE) != 0),
            )
            .with(
                Setting::AutoCalibration,
                Input::Toggle(general(general::AUTO_CALIBRATION) != 0),
            )
    }

    /// Przenosi do pamięci tylko ustawienia zmienione w panelu.
    pub fn apply(&mut self, model: &Model, info: Info, before: &Settings, after: &Settings) {
        for setting in after.changed_from(before) {
            if let Setting::Magnetic(id, field) = setting {
                self.apply_switch(model, info, after, id, field);
            } else if let Some(on) = after.is_on(setting) {
                self.apply_toggle(model, info, setting, on, after);
            } else if let Some(colour) = after.colour(setting) {
                self.apply_colour(setting, colour);
            } else if let Some(number) = after.number(setting) {
                self.apply_number(model, info, setting, number, after);
            }
        }
    }

    fn apply_switch(
        &mut self,
        model: &Model,
        info: Info,
        after: &Settings,
        id: u16,
        field: Magnetic,
    ) {
        let Some((slot, _)) = model.layout.keys().find(|(_, hid)| u16::from(*hid) == id) else {
            return;
        };
        let Some(block) = &mut self.actuation else {
            return;
        };
        let get = |parameter| Setting::Magnetic(id, parameter);
        let mut set = |at: usize, value: u32| {
            let index = slot * magnetic::RECORD + at;
            block[index..index + 2].copy_from_slice(&(value as u16).to_le_bytes());
        };
        if field == Magnetic::Actuation {
            if let Some(value) = after.number(get(field)) {
                set(magnetic::ACTUATION, value * actuation_scale(info));
            }
        } else if matches!(field, Magnetic::Rapid | Magnetic::Press | Magnetic::Release) {
            let on = after.is_on(get(Magnetic::Rapid)) == Some(true);
            for (parameter, at) in [
                (Magnetic::Press, magnetic::RAPID_PRESS),
                (Magnetic::Release, magnetic::RAPID_RELEASE),
            ] {
                if (field == Magnetic::Rapid || field == parameter)
                    && let Some(value) = after.number(get(parameter))
                {
                    set(at, if on { value * rapid_scale(info) } else { 0 });
                }
            }
        }
    }

    fn apply_toggle(
        &mut self,
        model: &Model,
        info: Info,
        setting: Setting,
        on: bool,
        after: &Settings,
    ) {
        match setting {
            Setting::RandomColour => self.set_light(light::DEVICE_COLOURS, on.into()),
            Setting::StabilityMode => self.settings[general::STABILITY_MODE] = on.into(),
            Setting::AutoCalibration => self.settings[general::AUTO_CALIBRATION] = on.into(),
            Setting::SnapTap(pair) => {
                let action = match on {
                    true => Action::snap_tap(pair),
                    false => Action::FACTORY,
                };
                for code in snap_keys(pair) {
                    action.write(&mut self.keys, model.layout.slot(code));
                }
            }
            Setting::RapidTrigger => self.apply_rapid_trigger(model, info, after),
            _ => {
                if let Some((_, bit)) = LOCKS.iter().find(|(lock, _)| *lock == setting) {
                    let locks = &mut self.settings[general::LOCKS];
                    *locks = if on { *locks | bit } else { *locks & !bit };
                }
            }
        }
    }

    fn apply_colour(&mut self, setting: Setting, colour: Rgb) {
        let offset = match setting {
            Setting::Colour(1) => light::FIRST_COLOUR,
            Setting::Colour(2) => light::SECOND_COLOUR,
            _ => return,
        };
        for (index, channel) in [colour.0, colour.1, colour.2].into_iter().enumerate() {
            self.set_light(offset + index, channel);
        }
    }

    /// Panel dopuszcza tylko wartości mieszczące się w polach protokołu.
    fn apply_number(
        &mut self,
        model: &Model,
        info: Info,
        setting: Setting,
        number: u32,
        after: &Settings,
    ) {
        let byte = number as u8;
        match setting {
            Setting::Effect => self.set_light(light::EFFECT, byte),
            Setting::Brightness => self.set_light(light::BRIGHTNESS, byte),
            Setting::Speed => self.set_light(light::SPEED, byte),
            Setting::Direction => self.set_light(light::DIRECTION, byte),
            Setting::LightingTimeout => self.settings[general::LIGHTING_TIMEOUT] = byte,
            Setting::Debounce => self.settings[general::KEY_DELAY] = byte,
            Setting::PollingRate => self.settings[general::POLLING_RATE] = byte,
            Setting::TopDeadZone => self.settings[general::TOP_DEAD_ZONE] = byte,
            Setting::BottomDeadZone => self.settings[general::BOTTOM_DEAD_ZONE] = byte,
            Setting::Key(code) => {
                Action::from_number(number).write(&mut self.keys, model.layout.slot(code));
            }
            Setting::FnKey(code) => {
                Action::from_number(number).write(&mut self.fn_keys, model.layout.slot(code));
            }
            Setting::ActuationPoint => {
                let distance = number * actuation_scale(info);
                self.set_travel(model, magnetic::ACTUATION, distance);
            }
            Setting::RapidTriggerPress | Setting::RapidTriggerRelease => {
                self.apply_rapid_trigger(model, info, after);
            }
            _ => {}
        }
    }

    /// Obie odległości równe zeru wyłączają Rapid Trigger.
    fn apply_rapid_trigger(&mut self, model: &Model, info: Info, after: &Settings) {
        let on = after.is_on(Setting::RapidTrigger) == Some(true);
        for (setting, field) in [
            (Setting::RapidTriggerPress, magnetic::RAPID_PRESS),
            (Setting::RapidTriggerRelease, magnetic::RAPID_RELEASE),
        ] {
            let distance = after.number(setting).filter(|_| on).unwrap_or(0);
            self.set_travel(model, field, distance * rapid_scale(info));
        }
    }

    /// Ta sama wartość dla każdego klawisza. Rodzaj przełącznika i znaczniki
    /// na początku rekordu pozostają takie, jakie podała klawiatura.
    fn set_travel(&mut self, model: &Model, field: usize, distance: u32) {
        let Some(actuation) = &mut self.actuation else {
            return;
        };
        for (slot, _) in model.layout.keys() {
            let at = slot * magnetic::RECORD + field;
            actuation[at..at + 2].copy_from_slice(&(distance as u16).to_le_bytes());
        }
    }

    fn set_light(&mut self, offset: usize, value: u8) {
        self.lighting[offset] = value;
        for (marker, value) in light::MARKERS {
            self.lighting[marker] = value;
        }
    }

    fn colour(&self, offset: usize) -> Rgb {
        let channels = &self.lighting[offset..offset + 3];
        Rgb(channels[0], channels[1], channels[2])
    }

    fn snap_tap(&self, model: &Model, pair: SnapPair) -> bool {
        snap_keys(pair)
            .into_iter()
            .all(|code| Action::read(&self.keys, model.layout.slot(code)) == Action::snap_tap(pair))
    }
}

/// Zapisuje różnice i zwraca stan odczytany po zapisie.
pub(super) fn save<P: Port>(
    model: &Model,
    keyboard: &mut Keyboard<P>,
    info: Info,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    // Bloki należą do czynnego profilu, a ten mógł się zmienić poza panelem.
    let shown = before.profiles.map(|profiles| profiles.active);
    if shown.is_some_and(|shown| shown != info.active_profile) {
        return Err(Error::ChangedMeanwhile);
    }
    // Zmieniamy świeżo odczytaną pamięć, więc nieznane bajty zostają.
    let old = Memory::read(model, keyboard)?;
    let mut new = old.clone();
    new.apply(model, info, before, after);
    new.write_changes(&old, keyboard)?;
    let stored = Memory::read(model, keyboard)?;
    stored.describe(model, info).confirm(before, after)
}

/// Zero oznacza uśpioną klawiaturę albo model bez baterii.
fn battery(model: &Model, info: Info) -> Option<u8> {
    let known = (1..=100).contains(&info.battery_percent);
    (known && model.link == Link::Receiver).then_some(info.battery_percent)
}

/// Mnożnik z setnych części milimetra na jednostkę klawiatury.
fn actuation_scale(info: Info) -> u32 {
    if info.precision == 2 { 10 } else { 1 }
}

fn rapid_scale(info: Info) -> u32 {
    if info.precision > 0 { 10 } else { 1 }
}

fn polling_rates() -> Arc<[Choice]> {
    Choice::list(&[(3, "1000 Hz"), (5, "4000 Hz"), (6, "8000 Hz")])
}

fn directions() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.direction.right")),
        (1, t!("device.direction.left")),
        (2, t!("device.direction.up")),
        (3, t!("device.direction.down")),
    ])
}

fn effects(model: &Model) -> Arc<[Choice]> {
    let all = [
        (0, t!("device.light.off")),
        (1, t!("device.light.static")),
        (2, t!("device.light.press_on")),
        (3, t!("device.light.press_off")),
        (4, t!("device.light.stars")),
        (5, t!("device.light.snow")),
        (6, t!("device.light.flowers")),
        (7, t!("device.light.breathing")),
        (8, t!("device.light.spectrum")),
        (9, t!("device.light.fountain")),
        (10, t!("device.light.interchange")),
        (11, t!("device.light.waves")),
        (12, t!("device.light.peaks")),
        (13, t!("device.light.fire")),
        (14, t!("device.light.pairs")),
        (15, t!("device.light.ripples")),
        (16, t!("device.light.flow")),
        (17, t!("device.light.mountains")),
        (18, t!("device.light.rain")),
        (19, t!("device.light.sweep")),
        (PER_KEY_COLOURS, t!("device.light.per_key")),
    ];
    all.into_iter()
        .filter(|(value, _)| !model.white_only || !COLOUR_ONLY_EFFECTS.contains(value))
        .map(|(value, label)| Choice { value, label })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Value;
    use crate::protocols::sonix::{Layout, link::tests::FakeKeyboard};

    const MAGNETIC: Model = Model {
        name: "Test HE",
        vid: 0x0c45,
        pid: 1,
        usb_names: &["Test"],
        magnetic: Some(320),
        ..Model::KEYBOARD
    };

    fn change(
        fake: &mut FakeKeyboard,
        model: &Model,
        change: impl FnOnce(&mut Settings),
    ) -> Result<Settings, Error> {
        let mut keyboard = Keyboard::new(fake);
        let info = keyboard.identify()?;
        let before = Memory::read(model, &mut keyboard)?.describe(model, info);
        let mut after = before.clone();
        change(&mut after);
        save(model, &mut keyboard, info, &before, &after)
    }

    #[test]
    fn a_profile_switched_on_the_keyboard_stops_the_write() {
        let mut fake = FakeKeyboard::new(64);
        let mut keyboard = Keyboard::new(&mut fake);
        let info = keyboard.identify().unwrap();
        let memory = Memory::read(&MAGNETIC, &mut keyboard).unwrap();
        let before = memory.describe(&MAGNETIC, info);
        let mut after = before.clone();
        assert!(after.set(Setting::Effect, Value::Number(15)));
        let info = Info {
            active_profile: 2,
            ..info
        };
        let refused = save(&MAGNETIC, &mut keyboard, info, &before, &after);
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(fake.sent.iter().all(|packet| packet[1] < 0x20));
    }

    #[test]
    fn saving_one_setting_writes_only_its_block_and_keeps_unknown_bytes() {
        let mut fake = FakeKeyboard::new(64);
        fake.block(Block::Lighting)[12] = 7;
        let saved = change(&mut fake, &MAGNETIC, |draft| {
            assert!(draft.set(Setting::Effect, Value::Number(15)));
            assert!(draft.set(Setting::Colour(2), Value::Colour(Rgb(1, 2, 3))));
        })
        .unwrap();
        assert_eq!(saved.number(Setting::Effect), Some(15));
        let light = fake.block(Block::Lighting).clone();
        assert_eq!((light[0], &light[5..8]), (15, &[1, 2, 3][..]));
        assert_eq!(
            (light[4], light[12], light[14], light[15]),
            (0xff, 7, 0xaa, 0x55)
        );
        let writes: Vec<_> = fake
            .sent
            .iter()
            .map(|p| p[1])
            .filter(|c| *c >= 0x20)
            .collect();
        assert_eq!(writes, [0x23]);
    }

    #[test]
    fn one_switch_preserves_neighbouring_travel_and_switch_type() {
        let mut fake = FakeKeyboard::new(64);
        fake.blocks.get_mut(&0x10).unwrap()[29] = 2;
        let block = fake.block(Block::Actuation);
        let offset = Layout::PERCENT_65.slot(0x1a) * 8;
        block[offset] = 7;
        let mut expected = block.clone();
        expected[offset + 2..offset + 4].copy_from_slice(&850u16.to_le_bytes());
        change(&mut fake, &MAGNETIC, |draft| {
            assert!(draft.set(
                Setting::Magnetic(0x1a, Magnetic::Actuation),
                Value::Number(85)
            ));
        })
        .unwrap();
        assert_eq!(fake.block(Block::Actuation), &expected);
    }

    #[test]
    fn rapid_trigger_covers_every_key_in_the_precision_of_the_keyboard() {
        let mut fake = FakeKeyboard::new(64);
        fake.blocks.get_mut(&0x10).unwrap()[29] = 2;
        for record in fake.block(Block::Actuation).chunks_mut(8) {
            record[0] = 9;
            record[2..4].copy_from_slice(&1200u16.to_le_bytes());
        }
        let saved = change(&mut fake, &MAGNETIC, |draft| {
            assert_eq!(draft.number(Setting::ActuationPoint), Some(120));
            assert!(draft.set(Setting::RapidTrigger, Value::Toggle(true)));
            assert!(draft.set(Setting::RapidTriggerPress, Value::Number(30)));
        })
        .unwrap();
        assert_eq!(saved.is_on(Setting::RapidTrigger), Some(true));
        let slot = Layout::PERCENT_65.slot(0x04) * 8;
        let record = &fake.block(Block::Actuation)[slot..slot + 8];
        assert_eq!(record, [9, 0, 0xb0, 4, 0x2c, 1, 100, 0]);

        let off = change(&mut fake, &MAGNETIC, |draft| {
            assert!(draft.set(Setting::RapidTrigger, Value::Toggle(false)));
        })
        .unwrap();
        assert_eq!(off.is_on(Setting::RapidTrigger), Some(false));
    }

    #[test]
    fn snap_tap_marks_both_keys_and_locks_share_one_byte() {
        let mut fake = FakeKeyboard::new(32);
        let pair = SnapPair::LeftRight;
        change(&mut fake, &MAGNETIC, |draft| {
            assert!(draft.set(Setting::SnapTap(pair), Value::Toggle(true)));
            assert!(draft.set(Setting::LockWindowsKey, Value::Toggle(true)));
            assert!(draft.set(Setting::LockAltF4, Value::Toggle(true)));
        })
        .unwrap();
        for code in [0x04, 0x07] {
            let start = Layout::PERCENT_65.slot(code) * 4;
            assert_eq!(
                fake.block(Block::Keys)[start..start + 4],
                [0x0b, 3, 0x04, 0x07]
            );
        }
        assert_eq!(fake.block(Block::Settings)[1], 0b101);
    }

    #[test]
    fn plain_and_white_keyboards_hide_what_they_cannot_do() {
        let white = Model {
            magnetic: None,
            white_only: true,
            layout: Layout::TKL,
            ..MAGNETIC
        };
        let mut fake = FakeKeyboard::new(64);
        let mut keyboard = Keyboard::new(&mut fake);
        let info = keyboard.identify().unwrap();
        let mut settings = Memory::read(&white, &mut keyboard)
            .unwrap()
            .describe(&white, info);
        assert_eq!(settings.battery_percent, None);
        assert_eq!(settings.colour(Setting::Colour(1)), None);
        assert_eq!(settings.number(Setting::ActuationPoint), None);
        assert!(!settings.set(Setting::Effect, Value::Number(PER_KEY_COLOURS)));
        assert!(fake.sent.iter().all(|packet| packet[1] != 0x17));
    }
}
