//! Tłumaczenie bloków pamięci na ustawienia panelu i z powrotem.

use std::sync::Arc;

use super::keymap::{Action, actions};
use super::link::{Block, Info, Keyboard, Port};
use super::macros::{self, BANK, Macros};
use super::{Link, Model, functions};
use crate::config::Rgb;
use crate::device::{
    Choice, Error, Input, Magnetic, Origin, Profiles, Setting, Settings, Storage, Unit,
};
use crate::protocols::onboard::{
    functions::{NONE, is_field},
    macros::{Edit, Macro, Repeat},
    pairs,
};
use crate::{t, trace};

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
    /// Tylko przy efekcie „Kolory klawiszy” i gdy klawiatura odda całą tabelę.
    colours: Option<Vec<u8>>,
    /// Tylko w klawiaturach magnetycznych.
    actuation: Option<Vec<u8>>,
    /// Tabela DKS i makra tylko w modelach, których konfigurator je pokazuje,
    /// i gdy klawiatura je odda.
    dks: Option<Vec<u8>>,
    macros: Option<Macros>,
}

impl Memory {
    pub fn read<P: Port>(model: &Model, keyboard: &mut Keyboard<P>) -> Result<Self, Error> {
        let lighting = keyboard.read(Block::Lighting)?;
        Ok(Self {
            settings: keyboard.read(Block::Settings)?,
            keys: keyboard.read(Block::Keys)?,
            fn_keys: keyboard.read(Block::FnKeys)?,
            colours: read_colours(model, keyboard, &lighting),
            lighting,
            actuation: match model.magnetic.is_some() {
                true => Some(keyboard.read(Block::Actuation)?),
                false => None,
            },
            dks: (model.key_functions && model.magnetic.is_some())
                .then(|| optional("DKS", keyboard.read(Block::Dks)))
                .flatten(),
            macros: (model.macros)
                .then(|| optional("macros", Macros::read(keyboard)))
                .flatten(),
        })
    }

    /// Niezmienionych bloków nie zapisujemy, żeby nie zużywać pamięci.
    pub fn write_changes<P: Port>(
        &self,
        old: &Self,
        keyboard: &mut Keyboard<P>,
    ) -> Result<(), Error> {
        // Klawisz odsyła do makra albo wpisu DKS, więc te muszą być pierwsze.
        if let Some(table) = self.dks.as_ref().filter(|_| self.dks != old.dks) {
            keyboard.write(Block::Dks, table)?;
        }
        if let Some(macros) = self.macros.as_ref().filter(|_| self.macros != old.macros) {
            macros.write(keyboard)?;
        }
        let repainted = self.colours != old.colours;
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
        if let Some(colours) = self.colours.as_ref().filter(|_| repainted) {
            keyboard.write(Block::Colours, colours)?;
            // Nowe barwy widać dopiero po ponownym wybraniu efektu.
            keyboard.write(Block::Lighting, &self.lighting)?;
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
        let settings = self.describe_colours(settings, model);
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

    fn describe_colours(&self, settings: Settings, model: &Model) -> Settings {
        let Some(table) = &self.colours else {
            return settings;
        };
        model.layout.keys().fold(settings, |settings, (slot, key)| {
            let entry = &table[slot * 4..slot * 4 + 4];
            let colour = Rgb(entry[1], entry[2], entry[3]);
            settings.with(Setting::KeyColour(key), Input::Colour(colour))
        })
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
        let has_macros = self.macros.is_some();
        let options = actions(has_macros);
        let slots: Vec<_> = model.layout.keys().collect();
        settings = pairs::read_entries(&self.keys, &slots).describe(settings);
        let page = functions::page(model);
        for &(slot, code) in &slots {
            let input = |keys| {
                let action = Action::read(keys, slot);
                let action = match has_macros {
                    true => macros::plain(action),
                    false => action,
                };
                Input::choice(action.number(), &options)
            };
            settings = settings.with(Setting::FnKey(code), input(&self.fn_keys));
            if pairs::is_taken(&settings, code) {
                continue;
            }
            let own = functions::read(Action::read(&self.keys, slot), self.dks.as_deref());
            let mut is_plain = true;
            if let (Some(page), Some((function, extra))) = (&page, own) {
                settings = page.describe(settings, code, function, &extra);
                is_plain = function == NONE;
            }
            if is_plain {
                settings = settings.with(Setting::Key(code), input(&self.keys));
                continue;
            }
            // Para zabrałaby klawiszowi jego funkcję.
            settings.retain(
                |setting| !matches!(setting, Setting::SnapTap(pair) if pair.keys().contains(&code)),
            );
        }
        for (number, own) in self.stored_macros() {
            settings = BANK.describe(settings, number, &own);
        }
        settings
    }

    /// Działania wszystkich klawiszy w obu warstwach.
    fn actions(&self) -> impl Iterator<Item = Action> {
        let layers = [&self.keys, &self.fn_keys].into_iter();
        layers.flat_map(|keys| (0..keys.len() / 4).map(|slot| Action::read(keys, slot)))
    }

    /// Makra, które da się pokazać i zmienić.
    fn stored_macros(&self) -> impl Iterator<Item = (u8, Macro)> {
        let macros = self.macros.iter();
        macros
            .flat_map(|macros| (1..=BANK.count).map(|number| (number, macros.events(number))))
            .filter_map(|(number, events)| {
                let repeat = macros::shared_repeat(self.actions(), number);
                let events = events?;
                Some((number, Macro { repeat, events }))
            })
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
    pub fn apply(
        &mut self,
        model: &Model,
        info: Info,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let changed = after.changed_from(before);
        // Działania klawiszy zależą od siebie, więc nie wolno ich zmieniać na
        // podstawie strony, która już nie zgadza się z klawiaturą.
        let now = self.describe(model, info);
        let is_function = |own: &Setting| {
            matches!(own, Setting::Magnetic(_, field)
                if *field == Magnetic::Function || is_field(*field))
        };
        let is_key = |own: &Setting| matches!(own, Setting::Key(_) | Setting::FnKey(_));
        let mut actions = changed.iter().filter(|own| is_function(own) || is_key(own));
        if actions.any(|own| now.value(*own) != before.value(*own)) {
            return Err(Error::ChangedMeanwhile);
        }
        let stored: Vec<_> = self.stored_macros().collect();
        let edits = BANK.edits(before, after, |number| {
            let own = stored.iter().find(|(own, _)| *own == number);
            Ok(own.map(|(_, own)| own.clone()))
        })?;
        let old = Action::all(&self.keys);
        let repeats = |number| macros::shared_repeat(self.actions(), number);
        let repeats: Vec<_> = (1..=BANK.count).map(repeats).collect();
        if pairs::is_changed(&changed) {
            let slots: Vec<_> = model.layout.keys().collect();
            pairs::write_entries(&mut self.keys, &slots, before, after)?;
        }
        for &setting in &changed {
            if pairs::is_changed(&[setting]) || is_function(&setting) {
                continue;
            }
            if let Setting::Magnetic(id, field) = setting {
                self.apply_switch(model, info, after, id, field);
            } else if let Some(on) = after.is_on(setting) {
                self.apply_toggle(model, info, setting, on, after);
            } else if let Some(colour) = after.colour(setting) {
                self.apply_colour(model, setting, colour);
            } else if let Some(number) = after.number(setting) {
                self.apply_number(model, info, setting, number, after);
            }
        }
        self.join_macros(model, &changed, &repeats);
        self.apply_functions(model, &changed, after)?;
        self.apply_macros(&edits)?;
        match functions::are_too_many(&old, &Action::all(&self.keys)) {
            true => Err(Error::NoRoom),
            false => Ok(()),
        }
    }

    /// Nowy klawisz gra makro tak jak pozostałe, które je mają.
    fn join_macros(&mut self, model: &Model, changed: &[Setting], repeats: &[Option<Repeat>]) {
        if self.macros.is_none() {
            return;
        }
        for (slot, code) in model.layout.keys() {
            for (keys, setting) in [
                (&mut self.keys, Setting::Key(code)),
                (&mut self.fn_keys, Setting::FnKey(code)),
            ] {
                let number = macros::number(Action::read(keys, slot));
                if let Some(number) = number.filter(|_| changed.contains(&setting)) {
                    let repeat = repeats[usize::from(number) - 1].unwrap_or(Repeat::Once);
                    macros::action(number, repeat).write(keys, slot);
                }
            }
        }
    }

    fn apply_macros(&mut self, edits: &[Edit]) -> Result<(), Error> {
        for edit in edits {
            if let (Some(events), Some(macros)) = (&edit.events, &mut self.macros) {
                macros.set(edit.number, events)?;
            }
            let Some(repeat) = edit.repeat else {
                continue;
            };
            for keys in [&mut self.keys, &mut self.fn_keys] {
                for slot in 0..keys.len() / 4 {
                    if macros::number(Action::read(keys, slot)) == Some(edit.number) {
                        macros::action(edit.number, repeat).write(keys, slot);
                    }
                }
            }
        }
        Ok(())
    }

    fn apply_functions(
        &mut self,
        model: &Model,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<(), Error> {
        let Some(page) = functions::page(model) else {
            return Ok(());
        };
        for (slot, code) in model.layout.keys() {
            let own = Setting::Magnetic(code.into(), Magnetic::Function);
            let is_touched = changed.iter().any(|setting| {
                matches!(setting, Setting::Magnetic(id, field)
                    if *id == u16::from(code) && (*field == Magnetic::Function || is_field(*field)))
            });
            let Some(function) = after.number(own).filter(|_| is_touched) else {
                continue;
            };
            let function = function as u16;
            let old = Action::read(&self.keys, slot);
            let stored = functions::read(old, self.dks.as_deref());
            let extra = match stored.filter(|(stored, _)| *stored == function) {
                Some((_, mut extra)) => {
                    extra.take(code, after, |setting| changed.contains(&setting));
                    extra
                }
                None => {
                    let mut extra = page.fresh(code, function);
                    extra.take(code, after, |_| true);
                    extra
                }
            };
            Action::FACTORY.write(&mut self.keys, slot);
            let others: Vec<_> = self.actions().collect();
            let new = functions::write(old, function, &extra, &others, self.dks.as_mut())?;
            new.write(&mut self.keys, slot);
        }
        Ok(())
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
            Setting::RapidTrigger => self.apply_rapid_trigger(model, info, after),
            _ => {
                if let Some((_, bit)) = LOCKS.iter().find(|(lock, _)| *lock == setting) {
                    let locks = &mut self.settings[general::LOCKS];
                    *locks = if on { *locks | bit } else { *locks & !bit };
                }
            }
        }
    }

    fn apply_colour(&mut self, model: &Model, setting: Setting, colour: Rgb) {
        let offset = match setting {
            Setting::KeyColour(key) => {
                if let Some(table) = &mut self.colours {
                    let slot = model.layout.slot(key);
                    let entry = [slot as u8, colour.0, colour.1, colour.2];
                    table[slot * 4..slot * 4 + 4].copy_from_slice(&entry);
                }
                return;
            }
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
}

/// Bez dodatkowych funkcji reszta strony działa dalej.
fn optional<T>(what: &str, read: Result<T, Error>) -> Option<T> {
    read.inspect_err(|error| trace::note("sonix", format_args!("{what}: {error:?}")))
        .ok()
}

/// Dopasowuje stronę po zmianie makra, pary Snap Tap albo funkcji klawisza.
pub(super) fn reshape(
    model: &Model,
    stored: &Settings,
    changed: Setting,
    draft: Settings,
) -> Settings {
    let draft = pairs::reshape_entries(stored, changed, BANK.reshape(changed, draft));
    match functions::page(model) {
        Some(page) => page.reshape(stored, changed, draft, Setting::Key),
        None => draft,
    }
}

/// Nie każda marka oddaje tę tabelę, a bez niej reszta strony działa dalej.
/// Puste miejsce ma same zera, a zajęte zaczyna się od własnego numeru.
fn read_colours<P: Port>(
    model: &Model,
    keyboard: &mut Keyboard<P>,
    lighting: &[u8],
) -> Option<Vec<u8>> {
    if model.white_only || u32::from(lighting[light::EFFECT]) != PER_KEY_COLOURS {
        return None;
    }
    let table = keyboard.read(Block::Colours).ok()?;
    let is_valid = |slot: usize| {
        let entry = &table[slot * 4..slot * 4 + 4];
        entry == [0; 4] || usize::from(entry[0]) == slot
    };
    let whole = model.layout.keys().all(|(slot, _)| is_valid(slot));
    whole.then_some(table)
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
    new.apply(model, info, before, after)?;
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
    use crate::device::{MacroPart, SnapPair, Step, Stroke, Value};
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
        for setting in after.changed_from(&before) {
            after = reshape(model, &before, setting, after);
        }
        save(model, &mut keyboard, info, &before, &after)
    }

    const FULL: Model = Model {
        macros: true,
        key_functions: true,
        ..MAGNETIC
    };

    fn action(fake: &mut FakeKeyboard, block: Block, code: u8) -> [u8; 4] {
        Action::read(fake.block(block), Layout::PERCENT_65.slot(code)).bytes()
    }

    fn writes(fake: &mut FakeKeyboard) -> Vec<u8> {
        let mut writes: Vec<_> = fake.sent.drain(..).map(|packet| packet[1]).collect();
        writes.retain(|code| *code >= 0x20);
        writes.dedup();
        writes
    }

    #[test]
    fn a_macro_keeps_its_neighbours_and_its_repeat_follows_every_key() {
        let step = |number| Setting::Macro(2, MacroPart::Step(number, Step::Event));
        let repeat = Setting::Macro(2, MacroPart::Repeat);
        let mut fake = FakeKeyboard::new(64);
        // Piąte makro klika myszą, a jego adres zostawia przed sobą przerwę.
        let bank = fake.blocks.get_mut(&0x15).unwrap();
        bank[16..20].copy_from_slice(&500u32.to_le_bytes());
        let mouse = [4, 0, 0, 0, 9, 0, 1, 0x90, 9, 0, 1, 0x10];
        bank[500..512].copy_from_slice(&mouse);
        let saved = change(&mut fake, &FULL, |draft| {
            assert_eq!(draft.number(repeat), None);
            let fifth = Setting::Macro(5, MacroPart::Step(1, Step::Event));
            assert_eq!(draft.number(fifth), None);
            assert!(draft.set(step(1), Value::Number(0x104)));
            let second = Value::Number(u32::from_be_bytes([6, 1, 0, 0]));
            assert!(draft.set(Setting::Key(0x39), second));
            assert!(draft.set(Setting::FnKey(0x04), second));
        })
        .unwrap();
        assert_eq!(writes(&mut fake), [0x25, 0x22, 0x26]);
        let bank = &fake.blocks[&0x15];
        assert_eq!(bank[4..8], 400u32.to_le_bytes());
        assert_eq!(bank[400..412], [4, 0, 0, 0, 50, 0, 4, 0xb0, 50, 0, 4, 0x30]);
        assert_eq!(bank[16..20], 412u32.to_le_bytes());
        assert_eq!(bank[412..424], mouse);
        assert_eq!(saved.number(repeat), Some(0));

        change(&mut fake, &FULL, |draft| {
            assert!(draft.set(repeat, Value::Number(2)));
        })
        .unwrap();
        assert_eq!(writes(&mut fake), [0x22, 0x26]);
        assert_eq!(action(&mut fake, Block::Keys, 0x39), [6, 1, 2, 0]);
        assert_eq!(action(&mut fake, Block::FnKeys, 0x04), [6, 1, 2, 0]);
        // Kolejny klawisz z tym makrem gra je tak samo.
        change(&mut fake, &FULL, |draft| {
            let second = Value::Number(u32::from_be_bytes([6, 1, 0, 0]));
            assert!(draft.set(Setting::Key(0x05), second));
        })
        .unwrap();
        assert_eq!(action(&mut fake, Block::Keys, 0x05), [6, 1, 2, 0]);
    }

    #[test]
    fn macros_that_do_not_fit_stop_the_save_and_strange_memory_hides_them() {
        let step = |own, number| Setting::Macro(own, MacroPart::Step(number, Step::Event));
        let mut fake = FakeKeyboard::new(64);
        for own in [1, 2] {
            let bank = fake.blocks.get_mut(&0x15).unwrap();
            let start = 400 + 252 * (own - 1);
            bank[(own - 1) * 4..own * 4].copy_from_slice(&(start as u32).to_le_bytes());
            bank[start] = 124;
            for place in bank[start + 4..start + 252].as_chunks_mut::<4>().0 {
                *place = [20, 0, 4, 0x30];
            }
        }
        let full = change(&mut fake, &FULL, |draft| {
            assert!(draft.set(step(3, 1), Value::Number(0x104)));
        });
        assert_eq!(full, Err(Error::NoRoom));
        assert!(writes(&mut fake).is_empty());
        fake.blocks.get_mut(&0x15).unwrap()[1] = 9;
        let hidden = change(&mut fake, &FULL, |_| {}).unwrap();
        assert_eq!(hidden.number(step(1, 1)), None);
        assert!(hidden.number(Setting::Key(0x04)).is_some());
    }

    #[test]
    fn a_dks_key_gets_a_record_of_its_own_and_gives_it_back() {
        let own = |code: u8, field| Setting::Magnetic(code.into(), field);
        let function = own(0x05, Magnetic::Function);
        let mut fake = FakeKeyboard::new(64);
        // Wpis zerowy należy do klawisza C, a pierwszy jest osierocony.
        let table = fake.block(Block::Dks);
        table[..4].copy_from_slice(&[16, 30, 30, 16]);
        table[16] = 5;
        let slot = Layout::PERCENT_65.slot(0x06);
        fake.block(Block::Keys)[slot * 4..slot * 4 + 4].copy_from_slice(&[8, 0, 0, 0]);
        let saved = change(&mut fake, &FULL, |draft| {
            assert_eq!(draft.number(own(0x06, Magnetic::Function)), Some(1));
            assert_eq!(draft.number(Setting::Key(0x06)), None);
            assert!(draft.set(function, Value::Number(1)));
        })
        .unwrap();
        assert_eq!(writes(&mut fake), [0x28, 0x22]);
        assert_eq!(action(&mut fake, Block::Keys, 0x05), [8, 2, 0, 0]);
        let expected = [16, 30, 30, 16, 0, 5, 0, 0, 0, 0, 0, 0, 0x10, 0x10, 0x10, 0];
        assert_eq!(fake.block(Block::Dks)[32..48], expected);
        assert_eq!(saved.number(Setting::Key(0x05)), None);
        assert_eq!(saved.number(own(0x05, Magnetic::DksFull)), Some(300));

        change(&mut fake, &FULL, |draft| {
            let second = |part| own(0x05, Magnetic::Dks(2, part));
            assert!(draft.set(second(Stroke::Key), Value::Number(0x2c)));
            assert!(draft.set(second(Stroke::Moment), Value::Number(0x80)));
            assert!(draft.set(own(0x05, Magnetic::DksStart), Value::Number(50)));
        })
        .unwrap();
        assert_eq!(writes(&mut fake), [0x28]);
        let expected = [
            5, 30, 30, 5, 0, 5, 0, 0x2c, 0, 0, 0, 0, 0x10, 0x10, 0x10, 0x02,
        ];
        assert_eq!(fake.block(Block::Dks)[32..48], expected);

        let plain = change(&mut fake, &FULL, |draft| {
            assert!(draft.set(function, Value::Number(0)));
        })
        .unwrap();
        assert_eq!(fake.block(Block::Dks)[32..48], [0; 16]);
        assert_eq!(fake.block(Block::Dks)[16], 5);
        assert_eq!(plain.number(Setting::Key(0x05)), Some(0));
    }

    #[test]
    fn mod_tap_and_toggle_live_in_the_key_and_push_the_pair_out() {
        let own = |field| Setting::Magnetic(0x04, field);
        let pair = Setting::SnapTap(SnapPair::LeftRight);
        let plain = Model {
            magnetic: None,
            ..FULL
        };
        let mut fake = FakeKeyboard::new(64);
        let saved = change(&mut fake, &plain, |draft| {
            // Bez czujnika głębokości nie ma DKS.
            assert!(!draft.clone().set(own(Magnetic::Function), Value::Number(1)));
            assert_eq!(draft.is_on(pair), Some(false));
            assert!(draft.set(own(Magnetic::Function), Value::Number(3)));
        })
        .unwrap();
        assert_eq!(action(&mut fake, Block::Keys, 0x04), [9, 4, 4, 40]);
        assert_eq!(saved.is_on(pair), None);
        change(&mut fake, &plain, |draft| {
            assert!(draft.set(own(Magnetic::HoldKey), Value::Number(0xe0)));
            assert!(draft.set(own(Magnetic::HoldTime), Value::Number(250)));
        })
        .unwrap();
        assert_eq!(action(&mut fake, Block::Keys, 0x04), [9, 0xe0, 4, 25]);
        change(&mut fake, &plain, |draft| {
            assert!(draft.set(own(Magnetic::Function), Value::Number(4)));
        })
        .unwrap();
        assert_eq!(action(&mut fake, Block::Keys, 0x04), [10, 4, 0, 0]);
        assert!(fake.sent.iter().all(|packet| packet[1] != 0x18));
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
        change(&mut fake, &MAGNETIC, |draft| {
            assert!(draft.set(Setting::SnapTapMode(pair), Value::Number(3)));
        })
        .unwrap();
        assert_eq!(action(&mut fake, Block::Keys, 0x07), [0x0b, 4, 0x04, 0x07]);
        let brand = change(&mut fake, &MAGNETIC, |_| {}).unwrap();
        assert!(
            brand
                .topics()
                .iter()
                .all(|topic| topic.0 != crate::device::Topic::Macros)
        );
        assert!(
            fake.sent
                .iter()
                .all(|packet| !matches!(packet[1], 0x15 | 0x18))
        );
    }

    #[test]
    fn key_colours_need_their_effect_and_are_followed_by_it() {
        let mut fake = FakeKeyboard::new(64);
        let escape = Setting::KeyColour(0x29);
        change(&mut fake, &MAGNETIC, |draft| {
            assert_eq!(draft.colour(escape), None);
            assert!(draft.set(Setting::Effect, Value::Number(PER_KEY_COLOURS)));
        })
        .unwrap();
        fake.sent.clear();
        let tab = Setting::KeyColour(0x2b);
        change(&mut fake, &MAGNETIC, |draft| {
            assert!(draft.set(tab, Value::Colour(Rgb(1, 2, 3))));
        })
        .unwrap();
        let slot = Layout::PERCENT_65.slot(0x2b);
        let entry = fake.block(Block::Colours)[slot * 4..slot * 4 + 4].to_vec();
        assert_eq!(entry, [slot as u8, 1, 2, 3]);
        let mut writes: Vec<_> = fake.sent.iter().map(|p| p[1]).collect();
        writes.retain(|code| *code >= 0x20);
        writes.dedup();
        assert_eq!(writes, [0x24, 0x23]);

        // Tabela o innym układzie nie może udawać kolorów.
        fake.block(Block::Colours)[slot * 4] = 200;
        let hidden = change(&mut fake, &MAGNETIC, |_| {}).unwrap();
        assert_eq!(hidden.colour(tab), None);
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
