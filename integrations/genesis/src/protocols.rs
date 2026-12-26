//! Protokoły używane tylko przez Genesis. Zircon XIII ma wspólny protokół
//! Compx w ngine-core. Opisy i źródła: docs/review-genesis.md.

pub mod battery;
mod saved;
pub mod thor300;
pub mod thor404;
pub mod xenon200;
pub mod xenon770;
pub mod zircon500;

use std::sync::Mutex;

use ngine_core::{
    adapters::UsbInstance,
    device::{Connection, Error, Origin, Setting, Settings, Value},
    protocols::reports::{Place, Port},
};

/// Rozmowa z jedną rodziną urządzeń. Testy podstawiają port w pamięci.
pub trait Family: Send + Sync + 'static {
    const PLACE: Place;

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error>;

    /// Urządzenia, które podają tylko baterię, niczego nie zapisują.
    fn write(
        &self,
        _port: &mut dyn Port,
        _before: &Settings,
        _after: &Settings,
    ) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }

    /// Wartości, które urządzenie podaje mimo `Origin::Assumed`.
    fn reports(&self, _setting: Setting) -> bool {
        false
    }
}

/// Egzemplarz urządzenia razem z protokołem jego rodziny.
pub struct Device<F> {
    pub family: F,
    pub usb: UsbInstance,
}

impl<F: Family> Device<F> {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        // Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        action(&mut F::PLACE.open(&self.usb)?)
    }
}

impl<F: Family> Connection for Device<F> {
    fn read(&self) -> Result<Settings, Error> {
        let settings = self.talk(|port| self.family.read(port))?;
        Ok(match settings.origin {
            Origin::Device => settings,
            _ => recall(&self.family, settings, &saved::load(&self.usb.id)),
        })
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let mut settings = self.talk(|port| {
            self.family.write(port, before, after)?;
            self.family.read(port)
        })?;
        if settings.origin == Origin::Assumed {
            let values = saved::values(after);
            settings = recall(&self.family, settings, &values);
            // Urządzenie ma już nowe ustawienia. Bez pliku panel pokaże
            // następnym razem wartości początkowe, o czym sam uprzedza.
            let _ = saved::store(&self.usb.id, &values);
        }
        settings.confirm(before, after)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape(changed, draft)
    }
}

/// Uzupełnia opis wartościami, które ostatnio zapisał program.
fn recall<F: Family>(family: &F, mut settings: Settings, values: &[(Setting, Value)]) -> Settings {
    if !values.is_empty() {
        settings.origin = Origin::Remembered;
    }
    for &(setting, value) in values {
        if !family.reports(setting) && settings.set(setting, value) {
            settings = family.reshape(setting, settings);
        }
    }
    settings
}

/// Zapis i odczyt tak, jak robi to `Device`, ale bez plików i prawdziwego USB.
#[cfg(test)]
fn save<F: Family>(
    family: &F,
    port: &mut dyn Port,
    changes: &[(Setting, Value)],
) -> Result<Settings, Error> {
    let before = family.read(port)?;
    let mut after = before.clone();
    for &(setting, value) in changes {
        assert!(after.set(setting, value), "{setting:?}");
        after = family.reshape(setting, after);
    }
    family.write(port, &before, &after)?;
    let settings = family.read(port)?;
    let settings = match settings.origin {
        Origin::Device => settings,
        _ => recall(family, settings, &saved::values(&after)),
    };
    settings.confirm(&before, &after)
}
