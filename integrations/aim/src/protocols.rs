//! Protokoły używane tylko przez marki AimNgine. Myszy Compx mają wspólny
//! moduł w ngine-core. Opisy i źródła: docs/review-aim.md.

pub mod battery;
pub mod endgame;
pub mod lamzu;

use std::sync::{Mutex, PoisonError};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Origin, Settings, Storage},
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
}

impl<F: Family> Device<F> {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        // Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(PoisonError::into_inner);
        action(&mut self.family.place().open(&self.usb)?)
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
}

fn save<F: Family>(
    family: &F,
    port: &mut dyn Port,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    family.write(port, before, after)?;
    family.read(port)?.confirm(before, after)
}

fn sheet(battery: Option<Battery>) -> Settings {
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.battery_percent = battery.map(|battery| battery.percent);
    settings.charging = battery.and_then(|battery| battery.charging);
    settings
}

/// Zmienia ustawienia tak, jak robi to panel.
#[cfg(test)]
fn change<F: Family>(
    family: &F,
    port: &mut dyn Port,
    changes: &[(ngine_core::device::Setting, ngine_core::device::Value)],
) -> Result<Settings, Error> {
    let before = family.read(port)?;
    let mut after = before.clone();
    for &(setting, value) in changes {
        assert!(after.set(setting, value), "{setting:?}");
    }
    save(family, port, &before, &after)
}
