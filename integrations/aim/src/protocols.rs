//! Protokoły używane tylko przez marki AimNGine. Myszy Compx mają wspólny
//! moduł w ngine-core. Opisy i źródła: docs/review-aim.md.

pub mod answers;
pub mod battery;
pub mod bloody;
pub mod endgame;
pub mod gearhub;
pub mod glorious;
pub mod headsets;
pub mod hecate;
pub mod holtek;
pub mod keyboards;
pub mod lamzu;
pub mod mice;
pub mod model_i;
pub mod ot;
pub mod polling;
pub mod pro;
pub mod radio;
pub mod retro;
pub mod sonix;
pub mod telemetry;
pub mod vaxee;
pub mod wireless;

use std::sync::{Mutex, PoisonError};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Identity, Origin, Setting, Settings, Storage},
    protocols::reports::{Place, Port},
};

/// Rozmowa z jedną rodziną urządzeń. Testy podstawiają port w pamięci.
pub trait Family: Send + Sync + 'static {
    fn place(&self) -> Place;

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error>;

    /// Zapisuje zmiany. Odczyt po zapisie sprawdza je w `Device`.
    /// Rodziny, które podają tylko baterię, niczego nie zapisują.
    fn write(
        &self,
        _port: &mut dyn Port,
        _before: &Settings,
        _after: &Settings,
    ) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    /// Potrzebne tylko rodzinom, które podają `Settings::profiles`.
    fn select_profile(
        &self,
        _port: &mut dyn Port,
        _shown: &Settings,
        _number: u8,
    ) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    /// Dopasowuje resztę karty do właśnie zmienionego ustawienia.
    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        let settings = self.read(port)?;
        let charging = settings.charging;
        let percent = settings.battery_percent;
        Ok(percent.map(|percent| Battery { percent, charging }))
    }
}

/// Egzemplarz urządzenia razem z protokołem jego rodziny.
pub struct Device<F> {
    pub family: F,
    pub usb: UsbInstance,
    /// Odbiornik kilku modeli. Nie każda rodzina mówi, który za nim stoi.
    pub is_shared: bool,
}

impl<F: Family> Device<F> {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        // Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(PoisonError::into_inner);
        action(&mut self.family.place().open(&self.usb)?)
    }

    pub(crate) fn mark(&self, mut settings: Settings) -> Settings {
        if self.is_shared && settings.identity == Identity::Usb {
            settings.identity = Identity::Unknown;
        }
        settings
    }
}

impl<F: Family> Connection for Device<F> {
    fn read(&self) -> Result<Settings, Error> {
        let settings = self.talk(|port| self.family.read(port))?;
        Ok(self.mark(settings))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.talk(|port| self.family.battery(port))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let settings = self.talk(|port| save(&self.family, port, before, after))?;
        Ok(self.mark(settings))
    }

    fn select_profile_from(&self, shown: &Settings, number: u8) -> Result<Settings, Error> {
        let settings = self.talk(|port| {
            self.family.select_profile(port, shown, number)?;
            let found = self.family.read(port).map_err(|_| Error::NotConfirmed)?;
            if found.identity != shown.identity
                || found
                    .profiles
                    .is_none_or(|profile| profile.active != number)
            {
                return Err(Error::NotConfirmed);
            }
            Ok(found)
        })?;
        Ok(self.mark(settings))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape(changed, draft)
    }
}

fn save<F: Family>(
    family: &F,
    port: &mut dyn Port,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    family.write(port, before, after)?;
    let found = family.read(port).map_err(|_| Error::NotConfirmed)?;
    if !found.same_profile(before)
        || matches!(before.identity, Identity::Own(_)) && found.identity != before.identity
    {
        return Err(Error::NotConfirmed);
    }
    found.confirm(before, after)
}

fn sheet(battery: Option<Battery>) -> Settings {
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.battery_percent = battery.map(|battery| battery.percent);
    settings.charging = battery.and_then(|battery| battery.charging);
    settings
}

/// Re-check an edit against the device before encoding any bytes. Allow a new
/// battery reading but do not transfer a stale change to a new bank or mouse.
fn verified_edits(
    now: &Settings,
    before: &Settings,
    draft: &Settings,
) -> Result<Vec<Setting>, Error> {
    if now.identity != before.identity || !now.same_profile(before) {
        return Err(Error::ChangedMeanwhile);
    }
    let edits = draft.changed_from(before);
    let mut checked = now.clone();
    for &setting in &edits {
        if now.value(setting) != before.value(setting) {
            return Err(Error::ChangedMeanwhile);
        }
        let value = draft.value(setting).ok_or(Error::UnexpectedReply)?;
        if !checked.set(setting, value) {
            return Err(Error::UnexpectedReply);
        }
    }
    Ok(edits)
}

/// Zmienia ustawienia tak, jak robi to panel.
#[cfg(test)]
fn change<F: Family>(
    family: &F,
    port: &mut dyn Port,
    changes: &[(Setting, ngine_core::device::Value)],
) -> Result<Settings, Error> {
    let before = family.read(port)?;
    let mut after = before.clone();
    for &(setting, value) in changes {
        assert!(after.set(setting, value), "{setting:?}");
        after = family.reshape(setting, after);
    }
    save(family, port, &before, &after)
}
