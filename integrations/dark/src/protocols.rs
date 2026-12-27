//! Starsze klawiatury Dark Project. Każda rodzina ma innego producenta
//! elektroniki, więc i inny protokół. Opisy i źródła: docs/review-dark.md.

pub mod dp_one;
pub mod gsky;
pub mod kd3b;
pub mod kd98;
mod port;
pub mod witmod;

use std::sync::{Mutex, MutexGuard};

use ngine_core::{
    device::{Connection, Error, Settings},
    hid::Collection,
};
pub use port::HidPort;
use port::Port;

/// Pytanie i odpowiedź tworzą parę, także gdy obok panelu trwa animacja.
fn turn() -> MutexGuard<'static, ()> {
    static BUS: Mutex<()> = Mutex::new(());
    BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Rozmowa z jedną rodziną klawiatur. Testy podstawiają port w pamięci.
pub trait Family: Send + Sync + 'static {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error>;
    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error>;
    fn select_profile(&self, _port: &mut dyn Port, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// Egzemplarz klawiatury razem z protokołem jego rodziny.
pub struct Keyboard<F> {
    pub family: F,
    pub collection: Collection,
    pub instance: String,
}

impl<F: Family> Keyboard<F> {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        if (self.collection.vid, self.collection.pid) == (0x0416, 0xc345)
            && ngine_core::openrgb::external_active()
        {
            ngine_core::trace::note("dark", "Witmod: external OpenRGB session");
            return Err(Error::Unavailable);
        }
        let _turn = turn();
        let device = self.collection.open(&self.instance)?;
        action(&mut HidPort(device))
    }
}

impl<F: Family> Connection for Keyboard<F> {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port| self.family.read(port))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|port| {
            self.family.write(port, before, after)?;
            self.family.read(port)?.confirm(before, after)
        })
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|port| {
            self.family.select_profile(port, number)?;
            self.family.read(port)
        })
    }
}
