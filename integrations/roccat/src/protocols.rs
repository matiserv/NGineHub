//! Protokoły ROCCAT i Turtle Beach. Opisy i źródła: docs/review-roccat.md.

pub mod air;
pub mod extra;
pub mod kain_200;
pub mod keyboards;
pub mod legacy;
pub mod lights;
pub mod ryos;
pub mod savu;
pub mod settings;
pub mod stealth_600;
pub mod xp_air;

#[cfg(test)]
pub mod fake;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Setting, Settings},
    protocols::reports::Port,
};

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Wybór danych i ich odczyt to dwa osobne raporty, więc klatka animacji nie
/// może wejść między nie. Inne urządzenia w tym czasie działają dalej.
fn in_turn<T>(instance: &str, action: impl FnOnce() -> T) -> T {
    static TURNS: LazyLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);
    let turn = locked(&TURNS)
        .entry(instance.to_owned())
        .or_default()
        .clone();
    let _turn = locked(&turn);
    action()
}

/// Urządzenie, któremu trzeba jeszcze oddać światła. Dług przeżywa zamknięcie
/// uchwytu, więc po nieudanym oddaniu spłaci go następny.
struct Debt(String);

impl Debt {
    fn all() -> MutexGuard<'static, HashSet<String>> {
        static OWED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
        locked(&OWED)
    }

    fn owe(&self) {
        Self::all().insert(self.0.clone());
    }

    fn settle(&self) {
        Self::all().remove(&self.0);
    }

    fn is_owed(&self) -> bool {
        Self::all().contains(&self.0)
    }
}

/// Rozmowa z jedną rodziną urządzeń. Testy podstawiają port w pamięci.
pub trait Family: Send + Sync + 'static {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error>;
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error>;
    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error>;

    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }

    fn battery(&self, _port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }

    fn select_profile(&self, _port: &mut dyn Port, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// Egzemplarz urządzenia razem z protokołem jego rodziny.
pub struct Device<F> {
    pub family: F,
    pub usb: UsbInstance,
}

impl<F: Family> Device<F> {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        in_turn(&self.usb.id, || action(&mut *self.family.open(&self.usb)?))
    }
}

impl<F: Family> Connection for Device<F> {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port| self.family.read(port))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.talk(|port| self.family.battery(port))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|port| save(&self.family, port, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape(changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|port| {
            self.family.select_profile(port, number)?;
            self.family.read(port)
        })
    }
}

fn save<F: Family>(
    family: &F,
    port: &mut dyn Port,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    family.write(port, before, after)?;
    let actual = family.read(port)?;
    if before.is_on(Setting::RestoreProfile) == Some(false)
        && after.is_on(Setting::RestoreProfile) == Some(true)
        && actual.value(Setting::RestoreProfile).is_none()
        && actual.physical_profile == before.physical_profile
    {
        // The driver has compared every byte. Recovery is an action, so
        // the toggle disappears once the profile is readable again.
        return Ok(actual);
    }
    actual.confirm(before, after)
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
