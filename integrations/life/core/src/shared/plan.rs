//! Rozdziela zmiany ze wspólnego panelu między pamięć urządzenia i program.

use ngine_core::device::{Error, Setting, Settings, Topic};

use super::{
    FROM_DEVICE, imposed, keeps_program_light, period, profiles, program_levels, shown_gains,
    shown_light, with_program,
};
use crate::controls::{edit_levels, last_level, number};
use crate::gadget::{Dial, Effect, Gadget, GadgetSettings, Light};
use crate::onboard::{Onboard, Press, as_stored};
use crate::{OnboardOrder, Reading};

/// Zmiany z panelu rozdzielone na to, co trafia do pamięci urządzenia,
/// i to, czego pilnuje program.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub device: Option<OnboardOrder>,
    pub program: GadgetSettings,
}

pub fn plan(reading: &Reading, before: &Settings, after: &Settings) -> Result<Plan, Error> {
    let Reading { gadget, settings } = reading;
    if gadget.identity() != before.identity
        || gadget.memory().and_then(Onboard::current_sector) != before.physical_profile
        || (gadget.memory().is_some() && before.physical_profile.is_none())
    {
        return Err(Error::ChangedMeanwhile);
    }
    let now = super::describe(reading);
    if now.unsaved != before.unsaved
        || now.persisted != before.persisted
        || before
            .persisted
            .iter()
            .any(|(key, _)| now.value(*key) != before.value(*key))
    {
        return Err(Error::ChangedMeanwhile);
    }
    let changed = after.changed_from(before);
    let mut program = settings.clone();
    let imposed = imposed(settings);
    let device = if let Some(onboard) = gadget.memory() {
        if profiles(onboard) != before.profiles {
            return Err(Error::ChangedMeanwhile);
        }
        profile_order(onboard, &imposed, &changed, after)
    } else if gadget.stores_light {
        light_order(gadget, &imposed, &changed, after)
    } else {
        None
    };
    match &device {
        Some(OnboardOrder::Save(..)) => {
            (program.dpi, program.rate) = (None, None);
            program.light = None;
        }
        Some(OnboardOrder::Light(light)) => {
            program.light = None;
            program.stored_light = Some(*light);
        }
        _ => {}
    }
    edit_program(&mut program, gadget, &changed, after);
    Ok(Plan { device, program })
}

/// Bez zmian nie ma zapisu, więc pamięć myszy się nie zużywa.
fn profile_order(
    onboard: &Onboard,
    imposed: &GadgetSettings,
    changed: &[Setting],
    after: &Settings,
) -> Option<OnboardOrder> {
    let stored = onboard.current()?;
    let mut profile = with_program(onboard, stored, imposed);
    edit_levels(&mut profile.dpi, &mut profile.usual, changed, after);
    profile.shift = profile.shift.min(last_level(&profile.dpi));
    let (light, names) = (profile.light, onboard.names());
    for setting in changed {
        match *setting {
            Setting::PollingRate => {
                onboard.set_rate(&mut profile, number(after, *setting) as u16);
            }
            Setting::AngleSnapping => profile.snapping = after.is_on(*setting),
            Setting::Button(button) => {
                let place = names.iter().position(|name| *name == button);
                if let Some(press) = place.and_then(|place| profile.buttons.get_mut(place)) {
                    *press = Press::from_code(number(after, *setting));
                }
            }
            setting if setting.topic() == Topic::Lighting => {
                profile.light = Some(edited_light(light.unwrap_or_default(), changed, after));
            }
            _ => {}
        }
    }
    let target = onboard.target(onboard.active)?;
    (profile != *stored).then(|| OnboardOrder::Save(target, Box::new(profile)))
}

fn light_order(
    gadget: &Gadget,
    imposed: &GadgetSettings,
    changed: &[Setting],
    after: &Settings,
) -> Option<OnboardOrder> {
    let shown = shown_light(gadget, imposed);
    let edited = changed.iter().any(|setting| is_light(gadget, *setting));
    let light = if edited {
        edited_light(shown.light, changed, after)
    } else {
        shown.light
    };
    (edited || shown.unsaved).then_some(OnboardOrder::Light(light))
}

/// Czy ustawienie opisuje efekt, a nie ogólną jasność urządzenia.
fn is_light(gadget: &Gadget, setting: Setting) -> bool {
    let dims_device = gadget.memory().is_none() && gadget.brightness.is_some();
    setting.topic() == Topic::Lighting && !(dims_device && setting == Setting::Brightness)
}

fn edited_light(now: Light, changed: &[Setting], after: &Settings) -> Light {
    let mut light = now;
    // Zmiana samego koloru, gdy efektu nie znamy, oznacza stały kolor.
    light.effect = Effect::from_code(number(after, Setting::Effect)).unwrap_or(Effect::Solid);
    for setting in changed {
        match *setting {
            Setting::Colour(1) => light.color = after.colour(*setting).unwrap_or(light.color),
            Setting::Speed => light.period = period(number(after, *setting)),
            Setting::Brightness => light.level = number(after, *setting).min(100) as u8,
            _ => {}
        }
    }
    as_stored(light)
}

fn edit_program(
    program: &mut GadgetSettings,
    gadget: &Gadget,
    changed: &[Setting],
    after: &Settings,
) {
    let ours: Vec<_> = changed
        .iter()
        .copied()
        .filter(|setting| !stored_by_device(gadget, *setting))
        .collect();
    if ours.is_empty() {
        return;
    }
    if !program.managed {
        // Panel pokazywał wartości z urządzenia. Dawne ustawienia, wyłączone
        // przez użytkownika, nie mogą teraz po cichu wrócić.
        forget_values(program);
        program.managed = true;
    }
    let sensitivity = |setting: &Setting| setting.topic() == Topic::Sensitivity;
    if let Some(dial) = gadget.dpi.as_ref().filter(|_| ours.iter().any(sensitivity)) {
        let (mut levels, mut active) = program_levels(dial, program);
        edit_levels(&mut levels, &mut active, &ours, after);
        program.dpi = Some(levels[usize::from(active)]);
        program.levels = levels;
    }
    for setting in &ours {
        let value = number(after, *setting);
        match *setting {
            Setting::MediaFirst => program.media_first = after.is_on(*setting),
            Setting::PollingRate => program.rate = Some(value as u16),
            Setting::Brightness if !is_light(gadget, *setting) => {
                program.brightness = Some(value as u16);
            }
            Setting::Sidetone => program.sidetone = Some(value as u8),
            Setting::SleepTime => program.sleep = Some(value as u8),
            Setting::EqualiserBand(band) => edit_band(program, gadget, band, value),
            _ => {}
        }
    }
    let lit = ours.iter().any(|setting| is_light(gadget, *setting));
    if lit && keeps_program_light(gadget) {
        edit_program_light(program, &ours, after);
    }
}

/// Czy o ustawieniu decyduje pamięć urządzenia, a nie program.
fn stored_by_device(gadget: &Gadget, setting: Setting) -> bool {
    match setting.topic() {
        Topic::Sensitivity | Topic::Response | Topic::Buttons => gadget.memory().is_some(),
        Topic::Lighting => {
            gadget.memory().is_some() || (gadget.stores_light && is_light(gadget, setting))
        }
        _ => false,
    }
}

fn forget_values(program: &mut GadgetSettings) {
    *program = GadgetSettings {
        keys: std::mem::take(&mut program.keys),
        more_keys: std::mem::take(&mut program.more_keys),
        levels: program.levels,
        stored_light: program.stored_light,
        rotation: program.rotation,
        old_lights: std::mem::take(&mut program.old_lights),
        ..Default::default()
    };
}

fn edit_band(program: &mut GadgetSettings, gadget: &Gadget, band: u16, value: u32) {
    let Some(equalizer) = &gadget.equalizer else {
        return;
    };
    let mut gains = shown_gains(equalizer, program.equalizer.as_deref());
    if let Some(place) = equalizer.bands.iter().position(|other| *other == band) {
        gains[place] = (i32::from(equalizer.low) + (value / 2) as i32) as i8;
        program.equalizer = Some(gains);
    }
}

fn edit_program_light(program: &mut GadgetSettings, changed: &[Setting], after: &Settings) {
    let now = program.light.unwrap_or_default();
    let chosen = number(after, Setting::Effect) != FROM_DEVICE;
    program.light = chosen.then(|| edited_light(now, changed, after));
}

impl Plan {
    /// Czy odczyt po zapisie zgadza się z tym, o co prosił użytkownik.
    pub fn confirmed_by(&self, reading: &Reading) -> bool {
        reading.gadget.error.is_none() && self.device_confirmed(reading) && self.applied(reading)
    }

    pub fn device_confirmed(&self, reading: &Reading) -> bool {
        let gadget = &reading.gadget;
        match &self.device {
            Some(OnboardOrder::Save(target, wanted)) => gadget.memory().is_some_and(|memory| {
                memory.target(target.number) == Some(*target)
                    && memory.profiles.get(usize::from(target.number)) == Some(wanted.as_ref())
            }),
            Some(OnboardOrder::Light(wanted)) => {
                gadget.stored_light.is_none_or(|stored| stored == *wanted)
            }
            _ => true,
        }
    }

    /// Świateł z programu urządzenie nie oddaje, więc sprawdzamy resztę.
    fn applied(&self, reading: &Reading) -> bool {
        let (gadget, wanted) = (&reading.gadget, &self.program);
        fn same<T: PartialEq>(wanted: Option<T>, now: Option<T>) -> bool {
            wanted.is_none() || now.is_none() || wanted == now
        }
        let value = |dial: &Option<Dial>| dial.as_ref().map(|dial| dial.value);
        reading.settings == *wanted
            && (!wanted.managed
                || same(wanted.dpi, value(&gadget.dpi))
                    && same(wanted.rate, value(&gadget.rate))
                    && same(wanted.brightness, gadget.brightness.map(|span| span.value))
                    && same(wanted.sidetone, gadget.sidetone)
                    && same(wanted.sleep, gadget.sleep)
                    && same(
                        wanted.equalizer.as_ref(),
                        gadget.equalizer.as_ref().map(|equalizer| &equalizer.gains),
                    ))
    }
}
