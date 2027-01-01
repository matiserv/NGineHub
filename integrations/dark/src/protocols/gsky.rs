//! ALU87 z trzema profilami w pamięci (342D:E40F i E410). Zapis jest trwały
//! od razu, więc nie nadaje się do efektów na żywo.

use std::{ops::RangeInclusive, sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Error, Input, Origin, Profiles, Setting, Settings, Storage, Topic, Unit, key_name,
    },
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
    /// Powtarzanie makr, osobno dla każdego klawisza.
    Repeats = 0x04,
    Macro = 0x05,
    SnapTap = 0x09,
    KeyColours = 0x0a,
    Timing = 0x0b,
}

/// Położenie pól liczone od numeru polecenia.
mod field {
    pub const POLLING_RATE: usize = 7;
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
    pub const REPEATS: usize = 7;
    pub const STEPS: usize = 7;
    pub const SNAP_SWITCH: usize = 2;
    pub const SNAP_PAIRS: usize = 7;
    /// Odczyt Snap Tap ma inny układ niż zapis.
    pub const SNAP_SWITCH_READ: usize = 7;
    pub const SNAP_PAIRS_READ: usize = 8;
    pub const SLEEP: usize = 1;
    pub const DEBOUNCE: usize = 2;
    pub const BATTERY: usize = 3;
}

const MULTICOLOUR: u8 = 8;
const PER_KEY: u32 = 14;
const EFFECT_COUNT: u8 = 15;
/// Efekt „Kolory klawiszy” ma pięć zestawów barw.
const COLOUR_SETS: u8 = 5;
const SLEEP_MINUTES: RangeInclusive<u32> = 1..=30;
/// Producent ostrzega przed wartością poniżej 5 ms, ale na nią pozwala.
const DEBOUNCE_MS: RangeInclusive<u32> = 1..=20;

/// Rodzaj działania klawisza, który uruchamia makro o tym numerze.
const MACRO_KIND: u8 = 5;
/// W starszym bajcie pauzy najwyższy bit oznacza wciśnięcie.
const PRESS: u16 = 0x8000;
const MACRO_DELAY: Duration = Duration::from_millis(100);
/// Klawiatura mieści 80 kroków, ale tylu nikt nie ułoży na stronie.
const BANK: Bank = Bank {
    count: 10,
    most: 64,
    times: 1..=255,
    shortest: 0,
    has_toggle: true,
    has_hold: true,
};
/// Szczególne liczby powtórzeń. Pozostałe znaczą to, co mówią.
const TOGGLE: u16 = 0;
const ONCE: u16 = 1;
const HELD: u16 = 0xffff;
/// Tyle par pokazuje konfigurator.
const SNAP_PAIRS: usize = 20;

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

/// Klawisze zwykłej warstwy razem z powtarzaniem makr, które klawiatura trzyma
/// przy klawiszu, a nie przy makrze. Makr pod Fn nie proponujemy, bo program
/// producenta zapisuje ich powtarzanie w innym miejscu, niż je czyta.
struct Repeats {
    /// Obie warstwy, bo tak jak mapa klawiszy idą zawsze razem.
    tables: [Record; 2],
}

impl Repeats {
    fn read(port: &mut dyn Port, profile: u8) -> Result<Self, Error> {
        Ok(Self {
            tables: [
                ask(port, Command::Repeats, &[0, profile])?,
                ask(port, Command::Repeats, &[1, profile])?,
            ],
        })
    }

    fn at(slot: usize) -> usize {
        field::REPEATS + 2 * slot
    }

    /// Wspólne dla wszystkich klawiszy tego makra. `None`, gdy nikt go nie ma
    /// albo klawisze różnią się między sobą.
    fn of(&self, layers: &Layers, iso: bool, number: u8) -> Option<Repeat> {
        let users = macro_users(layers, iso, number);
        let mut repeats = users.map(|slot| {
            let at = Self::at(slot);
            let [high, low] = [at, at + 1].map(|at| self.tables[0][at]);
            match u16::from_be_bytes([high, low]) {
                TOGGLE => Repeat::Toggle,
                ONCE => Repeat::Once,
                HELD => Repeat::Held,
                times => Repeat::Times(times),
            }
        });
        let first = repeats.next()?;
        repeats.all(|other| other == first).then_some(first)
    }

    fn set(&mut self, slot: usize, repeat: Repeat) {
        let value: u16 = match repeat {
            Repeat::Toggle => TOGGLE,
            Repeat::Once => ONCE,
            Repeat::Held => HELD,
            Repeat::Times(times) => times,
        };
        let at = Self::at(slot);
        self.tables[0][at..at + 2].copy_from_slice(&value.to_be_bytes());
    }

    fn store(&self, port: &mut dyn Port) -> Result<(), Error> {
        for table in &self.tables {
            let mut record = table.clone();
            record[field::REPEATS + 2 * SLOTS..].fill(0);
            store(port, Command::Repeats, &record)?;
        }
        Ok(())
    }
}

/// Miejsca klawiszy zwykłej warstwy, które uruchamiają to makro.
fn macro_users(layers: &Layers, iso: bool, number: u8) -> impl Iterator<Item = usize> {
    let slots = keys(iso).map(|&(slot, _)| usize::from(slot));
    slots.filter(move |&slot| layers.action(0, slot) == action(MACRO_KIND, number))
}

/// `None`, gdy makro ma kroki, których nie znamy, np. przyciski myszy.
fn read_steps(port: &mut dyn Port, number: u8) -> Result<Option<Vec<Event>>, Error> {
    let record = ask(port, Command::Macro, &[number])?;
    let steps = record[field::STEPS..].as_chunks::<3>().0.iter();
    let used = steps.take_while(|step| step[2] != 0 && step != &&[0xff; 3]);
    let events: Option<Vec<_>> = used
        .map(|&[high, low, code]| {
            let pause = u16::from_be_bytes([high, low]);
            onboard::is_key(code).then_some(Event {
                code,
                is_press: pause & PRESS != 0,
                pause: pause & !PRESS,
            })
        })
        .collect();
    Ok(events.filter(|events| events.len() <= BANK.most))
}

fn store_steps(port: &mut dyn Port, number: u8, events: &[Event]) -> Result<(), Error> {
    let mut record = vec![0; REPORT_SIZE - 1];
    record[1] = number;
    let steps = record[field::STEPS..].as_chunks_mut::<3>().0;
    for (step, event) in steps.iter_mut().zip(events) {
        let direction = if event.is_press { PRESS } else { 0 };
        let [high, low] = (event.pause & !PRESS | direction).to_be_bytes();
        *step = [high, low, event.code];
    }
    port.pause(MACRO_DELAY);
    store(port, Command::Macro, &record)
}

/// Zapis i odczyt mają różny układ, więc bierzemy tylko dane, które na pewno
/// są listą par.
fn read_snap_tap(port: &mut dyn Port, profile: u8) -> Result<SnapTap, Error> {
    let record = ask(port, Command::SnapTap, &[profile])?;
    let on = record[field::SNAP_SWITCH_READ];
    let entries = record[field::SNAP_PAIRS_READ..].as_chunks::<3>().0.iter();
    let pairs: Vec<_> = entries
        .take(SNAP_PAIRS)
        .take_while(|entry| entry[1] != 0)
        .map(|&[kind, first, second]| Pair {
            kind,
            keys: [first, second],
        })
        .collect();
    let is_sound = |pair: &Pair| {
        pairs::is_known_kind(pair.kind) && pair.keys.iter().all(|&code| onboard::is_key(code))
    };
    if on > 1 || !pairs.iter().all(is_sound) {
        return Err(Error::UnexpectedReply);
    }
    Ok(SnapTap { on: on == 1, pairs })
}

fn store_snap_tap(port: &mut dyn Port, profile: u8, snap: &SnapTap) -> Result<(), Error> {
    if snap.pairs.len() > SNAP_PAIRS {
        return Err(Error::NoRoom);
    }
    let mut record = vec![0; REPORT_SIZE - 1];
    record[1] = profile;
    record[field::SNAP_SWITCH] = snap.on.into();
    let entries = record[field::SNAP_PAIRS..].as_chunks_mut::<3>().0;
    for (entry, pair) in entries.iter_mut().zip(&snap.pairs) {
        *entry = [pair.kind, pair.keys[0], pair.keys[1]];
    }
    store(port, Command::SnapTap, &record)
}

/// Barwy jednego zestawu. Pierwszy raport ma czerwień i zieleń, drugi błękit.
struct KeyColours([Record; 2]);

impl KeyColours {
    /// `None`, gdy klawiatura świeci innym efektem.
    fn set_of(lighting: &Record) -> Option<u8> {
        let shown = u32::from(lighting[field::EFFECT]) == PER_KEY;
        let set = lighting[field::KEY_COLOURS];
        (shown && (1..=COLOUR_SETS).contains(&set)).then_some(set)
    }

    fn read(port: &mut dyn Port, profile: u8, set: u8) -> Result<Self, Error> {
        Ok(Self([
            ask(port, Command::KeyColours, &[profile, set, 1])?,
            ask(port, Command::KeyColours, &[profile, set, 2])?,
        ]))
    }

    fn colour(&self, slot: usize) -> Rgb {
        let [first, second] = &self.0;
        Rgb(
            first[field::KEY_CODES + slot],
            first[field::KEY_KINDS + slot],
            second[field::KEY_CODES + slot],
        )
    }

    fn paint(&mut self, slot: usize, Rgb(red, green, blue): Rgb) {
        let [first, second] = &mut self.0;
        first[field::KEY_CODES + slot] = red;
        first[field::KEY_KINDS + slot] = green;
        second[field::KEY_CODES + slot] = blue;
    }

    fn store(&self, port: &mut dyn Port) -> Result<(), Error> {
        for packet in &self.0 {
            let mut record = packet.clone();
            record[field::KEY_KINDS + SLOTS..].fill(0);
            store(port, Command::KeyColours, &record)?;
        }
        Ok(())
    }
}

impl Gsky {
    /// Makra, które da się pokazać. `None`, gdy klawiatura ich nie oddaje.
    fn read_macros(
        &self,
        port: &mut dyn Port,
        profile: u8,
        layers: &Layers,
    ) -> Option<Vec<(u8, Macro)>> {
        let mut read = || -> Result<_, Error> {
            let repeats = Repeats::read(port, profile)?;
            let mut macros = Vec::new();
            for number in 1..=BANK.count {
                let repeat = repeats.of(layers, self.iso, number);
                let events = read_steps(port, number)?;
                macros.extend(events.map(|events| (number, Macro { repeat, events })));
            }
            Ok(macros)
        };
        read()
            .inspect_err(|error| trace::note("dark", format_args!("Gsky macros: {error:?}")))
            .ok()
    }

    /// Klawisze, a za nimi powtarzanie i kroki makr, w kolejności konfiguratora.
    fn write_keys(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
        (mut layers, repeats, edits): (Layers, Option<Repeats>, Vec<Edit>),
    ) -> Result<(), Error> {
        let changed = after.changed_from(before);
        let mut remapped = Vec::new();
        for &(slot, code) in keys(self.iso) {
            for (layer, setting) in [Setting::Key(code), Setting::FnKey(code)]
                .into_iter()
                .enumerate()
            {
                if let Some(action) = after.number(setting).filter(|_| changed.contains(&setting)) {
                    remapped.push((layer, usize::from(slot), action));
                }
            }
        }
        // Nowy klawisz gra makro tak jak pozostałe, które je mają.
        let old = repeats.as_ref().map(|repeats| {
            let all = (1..=BANK.count).map(|number| repeats.of(&layers, self.iso, number));
            all.collect::<Vec<_>>()
        });
        for &(layer, slot, action) in &remapped {
            layers.assign(layer, slot, action);
        }
        if !remapped.is_empty() {
            layers.store(port)?;
        }
        if let (Some(mut repeats), Some(old)) = (repeats, old) {
            let mut moved = false;
            for (number, old) in (1..).zip(old) {
                let edit = edits.iter().find(|edit| edit.number == number);
                let wanted = edit.and_then(|edit| edit.repeat);
                for slot in macro_users(&layers, self.iso, number) {
                    let is_new = remapped.iter().any(|one| (one.0, one.1) == (0, slot));
                    let usual = is_new.then(|| old.unwrap_or(Repeat::Once));
                    if let Some(repeat) = wanted.or(usual) {
                        repeats.set(slot, repeat);
                        moved = true;
                    }
                }
            }
            if moved {
                repeats.store(port)?;
            }
        }
        for edit in &edits {
            if let Some(events) = &edit.events {
                store_steps(port, edit.number, events)?;
            }
        }
        Ok(())
    }

    /// Dodatki, bez których strona nadal ma podświetlenie i klawisze.
    fn describe_extras(
        &self,
        port: &mut dyn Port,
        lighting: &Record,
        profile: u8,
        mut settings: Settings,
    ) -> Settings {
        if let Some(set) = KeyColours::set_of(lighting) {
            match KeyColours::read(port, profile, set) {
                Ok(colours) => {
                    for &(slot, code) in keys(self.iso) {
                        let colour = Input::Colour(colours.colour(slot.into()));
                        settings = settings.with(Setting::KeyColour(code), colour);
                    }
                }
                Err(error) => trace::note("dark", format_args!("Gsky key colours: {error:?}")),
            }
        }
        // Onionite trzyma w tym polu coś innego i producent go tam nie pokazuje.
        let rate = u32::from(lighting[field::POLLING_RATE]);
        if !self.wireless && (1..=4).contains(&rate) {
            settings = settings.with(Setting::PollingRate, Input::choice(rate, &polling_rates()));
        }
        let Ok(timing) = ask(port, Command::Timing, &[]) else {
            return settings;
        };
        let debounce = u32::from(timing[field::DEBOUNCE]);
        if DEBOUNCE_MS.contains(&debounce) {
            let input = Input::range(debounce, DEBOUNCE_MS, 1, Unit::Milliseconds);
            settings = settings.with(Setting::Debounce, input);
        }
        if self.wireless {
            let sleep = u32::from(timing[field::SLEEP]);
            if SLEEP_MINUTES.contains(&sleep) {
                let input = Input::range(sleep, SLEEP_MINUTES, 1, Unit::MinutesOrOff);
                settings = settings.with(Setting::PowerSaveMinutes, input);
            }
            let level = timing[field::BATTERY];
            settings.battery_percent = (level <= 100).then_some(level);
        }
        settings
    }

    fn write_key_colours(
        &self,
        port: &mut dyn Port,
        profile: u8,
        chosen: &[(u8, Rgb)],
    ) -> Result<(), Error> {
        if chosen.is_empty() {
            return Ok(());
        }
        let lighting = ask(port, Command::Lighting, &[profile])?;
        let set = KeyColours::set_of(&lighting).ok_or(Error::ChangedMeanwhile)?;
        let mut colours = KeyColours::read(port, profile, set)?;
        for &(slot, code) in keys(self.iso) {
            if let Some((_, colour)) = chosen.iter().find(|(key, _)| *key == code) {
                colours.paint(slot.into(), *colour);
            }
        }
        colours.store(port)?;
        // Nowe barwy widać dopiero po ponownym wybraniu zestawu.
        store(port, Command::Lighting, &lighting)
    }
}

fn write_timing(port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
    let old = ask(port, Command::Timing, &[])?;
    let mut record = vec![0; REPORT_SIZE - 1];
    for (setting, offset) in [
        (Setting::PowerSaveMinutes, field::SLEEP),
        (Setting::Debounce, field::DEBOUNCE),
    ] {
        let changed = after.number(setting) != before.number(setting);
        let wanted = after.number(setting).filter(|_| changed);
        record[offset] = wanted.map_or(old[offset], |number| number as u8);
    }
    store(port, Command::Timing, &record)
}

impl Family for Gsky {
    fn keyboard_shape(&self) -> Option<Shape> {
        let keys = keys(self.iso).map(|&(_, code)| code);
        Some(Form::Tenkeyless.shape(keys.chain([FN])))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let profile = active_profile(port)?;
        let lighting = ask(port, Command::Lighting, &[profile])?;
        let layers = Layers::read(port, profile)?;
        let mut settings = describe_lighting(&lighting)?;
        let macros = self.read_macros(port, profile, &layers);
        let actions = [actions(macros.is_some()), actions(false)];
        for &(slot, code) in keys(self.iso) {
            let input =
                |layer: usize| Input::choice(layers.action(layer, slot.into()), &actions[layer]);
            settings = settings
                .with(Setting::Key(code), input(0))
                .with(Setting::FnKey(code), input(1));
        }
        for (number, own) in macros.into_iter().flatten() {
            settings = BANK.describe(settings, number, &own);
        }
        match read_snap_tap(port, profile) {
            Ok(snap) => settings = snap.describe(settings),
            Err(error) => trace::note("dark", format_args!("Gsky Snap Tap: {error:?}")),
        }
        settings.profiles = Some(Profiles {
            active: profile,
            count: PROFILES,
        });
        Ok(self.describe_extras(port, &lighting, profile, settings))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let profile = active_profile(port)?;
        // Inny profil niż na stronie dostałby zmiany, których nikt dla niego nie wybrał.
        if before.profiles.is_some_and(|shown| shown.active != profile) {
            return Err(Error::ChangedMeanwhile);
        }
        let changed = after.changed_from(before);
        let is_key = |own: &Setting| {
            matches!(
                own,
                Setting::Key(_) | Setting::FnKey(_) | Setting::Macro(..)
            )
        };
        // Najpierw sprawdzenie, a dopiero potem pierwszy zapis.
        let keys = match changed.iter().any(is_key) {
            true => {
                let layers = Layers::read(port, profile)?;
                let has_macros = changed.iter().any(|own| touches_macro(own, after));
                let repeats = has_macros
                    .then(|| Repeats::read(port, profile))
                    .transpose()?;
                let edits = BANK.edits(before, after, |number| {
                    let repeat = repeats
                        .as_ref()
                        .and_then(|repeats| repeats.of(&layers, self.iso, number));
                    let events = read_steps(port, number)?;
                    Ok(events.map(|events| Macro { repeat, events }))
                })?;
                Some((layers, repeats, edits))
            }
            false => None,
        };
        if pairs::is_changed(&changed) {
            let mut snap = read_snap_tap(port, profile)?;
            snap.apply(before, after)?;
            store_snap_tap(port, profile, &snap)?;
        }
        self.write_key_colours(port, profile, &changed_colours(&changed, after))?;
        let is_lit = changed.iter().any(|own| own.topic() == Topic::Lighting);
        let rate = after
            .number(Setting::PollingRate)
            .filter(|_| changed.contains(&Setting::PollingRate));
        if is_lit || rate.is_some() {
            let old = ask(port, Command::Lighting, &[profile])?;
            let mut lighting = old.clone();
            if is_lit {
                apply_lighting(&mut lighting, before, after)?;
            }
            if let Some(rate) = rate {
                lighting[field::POLLING_RATE] = rate as u8;
            }
            if lighting != old {
                store(port, Command::Lighting, &lighting)?;
            }
        }

        if changed
            .iter()
            .any(|own| matches!(own, Setting::Debounce | Setting::PowerSaveMinutes))
        {
            write_timing(port, before, after)?;
        }

        match keys {
            Some(keys) => self.write_keys(port, before, after, keys),
            None => Ok(()),
        }
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        BANK.reshape(changed, pairs::reshape(stored, changed, draft))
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

fn polling_rates() -> Arc<[Choice]> {
    Choice::list(&[(1, "125 Hz"), (2, "250 Hz"), (3, "500 Hz"), (4, "1000 Hz")])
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

fn actions(has_macros: bool) -> Arc<[Choice]> {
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
    let macros = BANK.actions(|number| action(MACRO_KIND, number));
    special
        .into_iter()
        .chain(keys)
        .map(|(value, label)| Choice { value, label })
        .chain(macros.filter(|_| has_macros))
        .collect()
}

/// Czy zmiana dotyczy makra albo klawisza, który ma je uruchamiać.
fn touches_macro(setting: &Setting, after: &Settings) -> bool {
    match setting {
        Setting::Macro(..) => true,
        Setting::Key(_) => after
            .number(*setting)
            .is_some_and(|action| action >> 8 == u32::from(MACRO_KIND)),
        _ => false,
    }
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
                lighting[field::POLLING_RATE] = 4;
                lighting[field::EFFECT] = 5;
                lighting[field::SPEED + 5] = 2;
                lighting[85] = 0x68;
                records.insert(vec![2, profile], lighting);
                for packet in [1, 2] {
                    let mut colours = vec![0; REPORT_SIZE - 1];
                    colours[1..4].copy_from_slice(&[profile, 1, packet]);
                    colours[200] = 0xee;
                    records.insert(vec![10, profile, 1, packet], colours);
                }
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
            for number in 1..=10 {
                let mut own = vec![0; REPORT_SIZE - 1];
                own[1] = number;
                records.insert(vec![5, number], own);
            }
            for profile in 1..=3 {
                for layer in [0, 1] {
                    let mut repeats = vec![0; REPORT_SIZE - 1];
                    repeats[1..3].copy_from_slice(&[layer, profile]);
                    repeats[240] = 0xee;
                    records.insert(vec![4, layer, profile], repeats);
                }
                let mut snap = vec![0; REPORT_SIZE - 1];
                snap[1] = profile;
                records.insert(vec![9, profile], snap);
            }
            let mut timing = vec![0; REPORT_SIZE - 1];
            timing[1..5].copy_from_slice(&[10, 8, 77, 9]);
            records.insert(vec![11], timing);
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
                10 => vec![10, record[1], record[2], record[3]],
                11 => vec![11],
                5 | 9 => vec![command, record[1]],
                _ => vec![command, record[1], record[2]],
            };
            match record[0] {
                0x81 => {
                    self.reply = record.clone();
                    self.reply[1] = self.profile;
                }
                read @ (0x82..=0x85 | 0x89..=0x8b) => {
                    self.reply = self.records[&key(read & 0x7f)].clone();
                    self.reply[0] = read;
                }
                write => {
                    self.writes.push(write);
                    match (write, record[2]) {
                        (1, _) => self.profile = record[1],
                        (3, 1) => self.pending = Some((key(3), record)),
                        (9, on) => {
                            // Odczyt oddaje te same dane w innym układzie.
                            let mut snap = record.clone();
                            snap[2] = 0;
                            snap[7] = on;
                            snap[8..248].copy_from_slice(&record[7..247]);
                            self.records.insert(key(9), snap);
                        }
                        (2 | 3 | 4 | 5 | 10 | 11, _) => {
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
        for setting in after.changed_from(&before) {
            after = KEYBOARD.reshape_from(&before, setting, after);
        }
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
    fn key_colours_are_stored_as_channels_and_selected_again() {
        let mut port = FakeKeyboard::new();
        let settings = save(&mut port, |draft| {
            assert_eq!(draft.colour(Setting::KeyColour(0x39)), None);
            assert!(draft.set(Setting::Effect, Value::Number(PER_KEY)));
        });
        assert_eq!(
            settings.colour(Setting::KeyColour(0x39)),
            Some(Rgb(0, 0, 0))
        );
        port.writes.clear();
        save(&mut port, |draft| {
            let colour = Value::Colour(Rgb(1, 2, 3));
            assert!(draft.set(Setting::KeyColour(0x39), colour));
        });
        assert_eq!(port.writes, [10, 10, 2]);
        let first = &port.records[&vec![10, 1, 1, 1]];
        assert_eq!((first[7 + 3], first[7 + 96 + 3], first[200]), (1, 2, 0));
        assert_eq!(port.records[&vec![10, 1, 1, 2]][7 + 3], 3);
        // Drugi profil ma własne barwy.
        assert_eq!(port.records[&vec![10, 2, 1, 1]][7 + 3], 0);
    }

    #[test]
    fn polling_rate_and_debounce_keep_everything_else() {
        let mut port = FakeKeyboard::new();
        let lighting = port.records[&vec![2, 1]].clone();
        save(&mut port, |draft| {
            // Kabel nie potrzebuje usypiania.
            assert_eq!(draft.number(Setting::PowerSaveMinutes), None);
            assert!(draft.set(Setting::PollingRate, Value::Number(3)));
            assert!(draft.set(Setting::Debounce, Value::Number(5)));
        });
        assert_eq!(port.writes, [2, 11]);
        let mut expected = lighting;
        expected[field::POLLING_RATE] = 3;
        assert_eq!(port.records[&vec![2, 1]][1..], expected[1..]);
        assert_eq!(port.records[&vec![11]][..5], [11, 10, 5, 0, 0]);
    }

    #[test]
    fn the_wireless_board_sleeps_but_hides_the_unclear_rate() {
        let mut port = FakeKeyboard::new();
        let wireless = Gsky {
            iso: false,
            wireless: true,
        };
        let settings = wireless.read(&mut port).unwrap();
        assert_eq!(settings.battery_percent, Some(77));
        assert_eq!(settings.number(Setting::PowerSaveMinutes), Some(10));
        assert_eq!(settings.number(Setting::PollingRate), None);
    }

    #[test]
    fn a_macro_plays_once_until_its_keys_say_otherwise() {
        use ngine_core::device::{MacroPart, Step};
        let step = |number| Setting::Macro(2, MacroPart::Step(number, Step::Event));
        let repeat = Setting::Macro(2, MacroPart::Repeat);
        let caps_lock = 7 + 2 * 3;
        let mut port = FakeKeyboard::new();
        let assigned = save(&mut port, |draft| {
            // Powtarzanie należy do klawisza, a tego makra nikt jeszcze nie ma.
            assert_eq!(draft.number(repeat), None);
            assert!(draft.set(step(1), Value::Number(0x104)));
            let second = Value::Number(action(MACRO_KIND, 2));
            assert!(draft.set(Setting::Key(0x39), second));
            assert!(!draft.clone().set(Setting::FnKey(0x39), second));
        });
        assert_eq!(port.writes, [3, 3, 4, 4, 5]);
        let steps = &port.records[&vec![5, 2]][7..14];
        assert_eq!(steps, [0x80, 50, 4, 0, 50, 4, 0]);
        let repeats = &port.records[&vec![4, 0, 1]];
        assert_eq!(repeats[caps_lock..caps_lock + 2], [0, 1]);
        assert_eq!((repeats[7], repeats[240]), (0, 0));
        assert_eq!(assigned.number(repeat), Some(0));

        port.writes.clear();
        save(&mut port, |draft| {
            assert!(draft.set(repeat, Value::Number(3)));
        });
        assert_eq!(port.writes, [4, 4]);
        let repeats = &port.records[&vec![4, 0, 1]];
        assert_eq!(repeats[caps_lock..caps_lock + 2], [0xff, 0xff]);

        // Drugi klawisz z tym samym makrem gra je tak samo.
        save(&mut port, |draft| {
            let second = Value::Number(action(MACRO_KIND, 2));
            assert!(draft.set(Setting::Key(0x29), second));
        });
        assert_eq!(port.records[&vec![4, 0, 1]][7..9], [0xff, 0xff]);
    }

    #[test]
    fn a_macro_with_mouse_clicks_is_left_alone() {
        use ngine_core::device::{MacroPart, Step};
        let mut port = FakeKeyboard::new();
        let own = port.records.get_mut(&vec![5, 1]).unwrap();
        own[7..10].copy_from_slice(&[0x80, 10, 0xb7]);
        let settings = KEYBOARD.read(&mut port).unwrap();
        let first = |number| Setting::Macro(number, MacroPart::Step(1, Step::Event));
        assert_eq!(settings.number(first(1)), None);
        assert_eq!(settings.number(first(2)), Some(0));
    }

    #[test]
    fn snap_tap_is_read_from_another_place_than_it_is_written_to() {
        use ngine_core::device::SnapPair;
        let sides = Setting::SnapTap(SnapPair::LeftRight);
        let mode = Setting::SnapTapMode(SnapPair::LeftRight);
        let mut port = FakeKeyboard::new();
        let own = port.records.get_mut(&vec![9, 1]).unwrap();
        own[7..11].copy_from_slice(&[1, 2, 0x14, 0x08]);
        save(&mut port, |draft| {
            assert_eq!(draft.is_on(sides), Some(false));
            assert!(draft.set(sides, Value::Toggle(true)));
        });
        assert_eq!(port.writes, [9]);
        let stored = &port.records[&vec![9, 1]][7..15];
        assert_eq!(stored, [1, 2, 0x14, 0x08, 0, 0x04, 0x07, 0]);
        save(&mut port, |draft| {
            assert!(draft.set(mode, Value::Number(3)));
        });
        assert_eq!(port.records[&vec![9, 1]][11], 3);

        // Gdyby odczyt miał układ zapisu, klawisz stałby w miejscu rodzaju.
        let own = port.records.get_mut(&vec![9, 1]).unwrap();
        own[7..14].copy_from_slice(&[0, 0x04, 0x07, 0, 0x1a, 0x16, 0]);
        let settings = KEYBOARD.read(&mut port).unwrap();
        assert_eq!(settings.is_on(sides), None);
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
