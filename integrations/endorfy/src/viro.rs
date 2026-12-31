//! Odczyt baterii przez RACE. Brak zapisu ustawień i danych o ładowaniu.
//! Ograniczony do odbiornika o znanym układzie raportów, patrz docs/coverage-extra.md.
use ngine_core::{
    adapters::UsbInstance,
    device::{Connection, Error, Origin, Settings, Storage},
    protocols::race,
};
use std::sync::Mutex;

pub(super) struct Viro(pub UsbInstance);

impl Connection for Viro {
    fn read(&self) -> Result<Settings, Error> {
        static BUS: Mutex<()> = Mutex::new(());
        let _held = BUS.lock().unwrap_or_else(|e| e.into_inner());
        let level = race::battery(&mut race::PLACE.open(&self.0)?)?;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.battery_percent = Some(level);
        Ok(settings)
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}
