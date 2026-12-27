//! Komplet ustawień jednego urządzenia. Zapis zaczyna się od świeżego odczytu
//! i wysyła tylko różnice, a każdą z nich potwierdza kolejny odczyt.

use ngine_core::device::{Battery, Error, Settings};

use super::buttons::Assignment;
use super::lighting::Effect;
use super::models::Model;
use super::profiles::{Bank, Profiles};
use super::sensitivity::{Dpi, Stages};
use super::switches::{Wheel, battery_reading};
use super::{Reply, Session, Transport, optional};

/// `None` oznacza ustawienie, którego model nie ma albo którego nie podał.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Memory {
    pub model: Model,
    pub bank: u8,
    pub extra: Vec<super::registers::Value>,
    pub analog: Vec<super::analog::Threshold>,
    pub tracking: Option<super::tracking::Tracking>,
    pub matrix: Option<super::matrix::Grid>,
    pub profiles: Option<Profiles>,
    pub battery: Option<Battery>,
    pub current_dpi: Option<Dpi>,
    pub stages: Option<Stages>,
    pub polling_hertz: Option<u16>,
    pub buttons: Vec<Assignment>,
    pub wheel: Vec<(Wheel, bool)>,
    pub effect: Option<Effect>,
    pub brightness: Option<u8>,
    pub game_mode: Option<bool>,
    pub sleep_seconds: Option<u16>,
    pub low_battery: Option<u8>,
}

pub fn read(device: &mut dyn Transport, model: Model) -> Result<Settings, Error> {
    let memory = Memory::read(model, &mut Session { device })?;
    Ok(memory.describe())
}

/// Sama bateria: jedno pytanie zamiast całej pamięci.
pub fn battery(device: &mut dyn Transport, model: Model) -> Result<Option<Battery>, Error> {
    let Some(transaction) = model.battery else {
        return Ok(None);
    };
    optional(battery_reading(transaction, &mut Session { device }))
}

pub fn write(
    device: &mut dyn Transport,
    model: Model,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    let session = &mut Session { device };
    let mut old = Memory::read(model, session)?;
    old.recall_unreported(before);
    let current = old.describe();
    // Brak tabeli zmienia znaczenie DpiStage(1), nawet przy tych samych liczbach.
    let same_controls =
        current.changed_from(before).is_empty() && before.changed_from(&current).is_empty();
    if !same_controls || !current.same_profile(before) {
        return Err(Error::ChangedMeanwhile);
    }
    let mut new = old.clone();
    new.apply(before, after);
    if new == old {
        // Zmiana, której pamięć nie przyjęła, nie może uchodzić za zapisaną.
        return current.confirm(before, after);
    }
    // Część zmian mogła już wejść w życie, więc panel prosi o nowy odczyt.
    new.write_changes(&old, session)
        .map_err(|_| Error::NotConfirmed)?;
    let mut stored = Memory::read(model, session).map_err(|_| Error::NotConfirmed)?;
    if stored.bank != old.bank
        || stored.profiles != old.profiles
        || stored.stages.is_some() != old.stages.is_some()
    {
        return Err(Error::NotConfirmed);
    }
    stored.recall_unreported(after);
    stored.describe().confirm(before, after)
}

pub fn select_profile(
    device: &mut dyn Transport,
    model: Model,
    number: u8,
) -> Result<Settings, Error> {
    let session = &mut Session { device };
    if model.bank != Bank::ActiveProfile {
        return Err(Error::Unavailable);
    }
    required(Profiles::read(session).and_then(|profiles| profiles.select(number, session)))?;
    let stored = Memory::read(model, session).map_err(|_| Error::NotConfirmed)?;
    if stored.bank != number {
        return Err(Error::NotConfirmed);
    }
    Ok(stored.describe())
}

/// Bez tej odpowiedzi nie wiadomo, gdzie zapisywać.
fn required<T>(reply: Reply<T>) -> Result<T, Error> {
    optional(reply)?.ok_or(Error::UnexpectedReply)
}

/// Pyta tylko o to, co ma dany model.
fn ask<F, T>(feature: Option<F>, question: impl FnOnce(F) -> Reply<T>) -> Result<Option<T>, Error> {
    match feature {
        Some(feature) => optional(question(feature)),
        None => Ok(None),
    }
}

impl Memory {
    fn read(model: Model, session: &mut Session) -> Result<Self, Error> {
        let profiles = match model.bank {
            Bank::ActiveProfile => Some(required(Profiles::read(session))?),
            Bank::First | Bank::ActiveKeyboardProfile | Bank::Selected(_) => None,
        };
        // Profil pokazany użytkownikowi i numer banku do zapisu pochodzą z jednego odczytu.
        let bank = match profiles {
            Some(profiles) => profiles.active,
            None => required(model.bank.number(session))?,
        };
        let stages = ask(model.stages, |table| {
            Stages::read(table, bank, model.max_dpi, session)
        });
        let stages = match stages {
            // Te tabele zna jedno źródło. Gdy mysz milczy, zostaje reszta panelu.
            Err(Error::Unavailable | Error::UnexpectedReply) if model.stages_may_be_missing => None,
            stages => stages?,
        };
        let light = model.lighting;
        let memory = Self {
            model,
            bank,
            profiles,
            extra: super::registers::read(model.pid, bank, session)?,
            analog: super::analog::read(model.pid, session)?,
            tracking: super::tracking::Tracking::read(model.pid, session)?,
            matrix: super::matrix::Grid::new(model.pid),
            battery: ask(model.battery, |tx| battery_reading(tx, session))?,
            current_dpi: ask(model.current_dpi, |dpi| dpi.read(session))?,
            stages: stages.filter(|stages| !model.needs_all_stages || stages.uses_all_rows()),
            polling_hertz: ask(model.polling, |polling| {
                polling.for_slot(bank).read(session)
            })?,
            buttons: read_buttons(model, bank, session)?,
            wheel: read_wheel(model, bank, session)?,
            effect: ask(light.filter(|light| light.reports_effect()), |light| {
                light.read_effect(bank, session)
            })?
            .flatten(),
            brightness: ask(light.filter(|light| light.reports_brightness()), |light| {
                light.read_brightness(bank, session)
            })?,
            game_mode: ask(model.game_mode, |mode| mode.read(session))?,
            sleep_seconds: ask(model.sleep, |sleep| sleep.read(session))?,
            low_battery: ask(model.low_battery, |warning| warning.read(session))?,
        };
        // Przycisk profilu wciśnięty w trakcie odczytu miesza dwa komplety.
        if required(model.bank.number(session))? != bank {
            return Err(Error::ChangedMeanwhile);
        }
        Ok(memory)
    }

    fn write_changes(&self, old: &Self, session: &mut Session) -> Reply<()> {
        let model = self.model;
        if self.matrix != old.matrix && self.effect != old.effect {
            return Err(super::Fault::Refused);
        }
        if self.low_battery != old.low_battery
            && model.low_battery.is_some_and(|w| w.padded)
            && self.polling_hertz.is_none_or(|hz| hz > 1000)
        {
            return Err(super::Fault::Refused);
        }
        if let (Some(next), Some(old)) = (self.tracking, old.tracking)
            && next != old
        {
            next.write(old, model.pid, session)?;
        }
        for (next, previous) in self.analog.iter().zip(&old.analog) {
            if next != previous {
                next.write(session)?;
            }
        }
        if let Some((mode, on)) = changed(model.game_mode, self.game_mode, old.game_mode) {
            mode.write(on, session)?;
        }
        if let Some((polling, hertz)) =
            changed(model.polling, self.polling_hertz, old.polling_hertz)
        {
            polling.for_slot(self.bank).write(hertz, session)?;
        }
        for (next, previous) in self.extra.iter().zip(&old.extra) {
            if next != previous {
                next.write(session)?;
            }
        }
        if self.stages != old.stages
            && let (Some(table), Some(stages)) = (model.stages, &self.stages)
        {
            stages.write(table, self.bank, model.max_dpi, session)?;
        }
        // Tabela nie zmienia bieżącej czułości, więc wysyłamy ją osobno.
        if let Some((current, dpi)) = changed(model.current_dpi, self.current_dpi, old.current_dpi)
        {
            current.write(dpi, session)?;
        }
        for (new, old) in self.buttons.iter().zip(&old.buttons) {
            if new != old {
                new.write(self.bank, session)?;
            }
        }
        for (new, old) in self.wheel.iter().zip(&old.wheel) {
            if new != old {
                new.0.write(self.bank, new.1, session)?;
            }
        }
        if let Some((light, effect)) = changed(model.lighting, self.effect, old.effect) {
            light.write_effect(effect, self.bank, session)?;
        }
        if let Some(matrix) = &self.matrix
            && self.matrix != old.matrix
        {
            matrix.send(session)?;
        }
        if let Some((light, level)) = changed(model.lighting, self.brightness, old.brightness) {
            light.write_brightness(level, self.bank, session)?;
        }
        if let Some((sleep, seconds)) = changed(model.sleep, self.sleep_seconds, old.sleep_seconds)
        {
            sleep.write(seconds, session)?;
        }
        if let Some((warning, level)) =
            changed(model.low_battery, self.low_battery, old.low_battery)
        {
            if warning.padded
                && model
                    .polling
                    .ok_or(super::Fault::Refused)?
                    .for_slot(self.bank)
                    .read(session)?
                    > 1000
            {
                return Err(super::Fault::Refused);
            }
            warning.write(level, session)?;
        }
        Ok(())
    }
}

/// Cecha modelu i jej nowa wartość, o ile różni się od zapisanej.
fn changed<F, T: PartialEq>(feature: Option<F>, new: Option<T>, old: Option<T>) -> Option<(F, T)> {
    if new == old { None } else { feature.zip(new) }
}

fn read_buttons(model: Model, bank: u8, session: &mut Session) -> Result<Vec<Assignment>, Error> {
    let Some(layout) = model.buttons else {
        return Ok(Vec::new());
    };
    if layout.needs_first_profile() {
        let profiles = optional(Profiles::read(session))?;
        if profiles.is_none_or(|profiles| profiles.active != 1) {
            return Ok(Vec::new());
        }
    }
    Assignment::read_all(layout, bank, session)
}

fn read_wheel(model: Model, bank: u8, session: &mut Session) -> Result<Vec<(Wheel, bool)>, Error> {
    let mut states = Vec::new();
    if model.has_wheel_controls {
        for wheel in [Wheel::FreeSpin, Wheel::Acceleration, Wheel::SmartReel] {
            if matches!(model.pid, 0x00e2 | 0x00e3) && wheel == Wheel::FreeSpin {
                // V4 Pro używa wielostanowego 02/30, a nie przełącznika 02/14.
                continue;
            }
            states.extend(optional(wheel.read(bank, session))?.map(|on| (wheel, on)));
        }
    }
    Ok(states)
}
