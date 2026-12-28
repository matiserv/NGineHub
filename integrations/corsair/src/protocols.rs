//! Corsair HID. See docs/review-corsair.md, corsair-nodes.md and corsair-link.md.

pub mod bragi;
#[cfg(test)]
mod captures;
pub mod link;
pub mod node;
pub mod nxp;
pub mod port;
pub mod special;
pub mod void;

use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex, MutexGuard},
    thread::sleep,
    time::Duration,
};

use ngine_core::{
    adapters::UsbInstance,
    device::{Connection, Error, Setting, Settings},
};
use port::{HidPort, Port, Usage};

use crate::icue;

/// Odpowiedź nie mówi, którego pytania dotyczy, więc pytanie i odpowiedź muszą
/// tworzyć parę, także gdy obok panelu trwa animacja.
pub(crate) fn turn(instance: &str) -> Turn {
    let id = instance.to_lowercase();
    let busy = BUS.lock().unwrap_or_else(|e| e.into_inner());
    let mut busy = FREE
        .wait_while(busy, |held| held.contains(&id))
        .unwrap_or_else(|e| e.into_inner());
    busy.insert(id.clone());
    Turn(id)
}
static BUS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
static FREE: std::sync::Condvar = std::sync::Condvar::new();
pub(crate) struct Turn(String);
impl Drop for Turn {
    fn drop(&mut self) {
        BUS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
        FREE.notify_all();
    }
}

/// Urządzenie, któremu trzeba jeszcze oddać światła. Dług przeżywa zamknięcie
/// uchwytu, więc po nieudanym oddaniu spłaci go następny.
struct Debt(String);

impl Debt {
    fn all() -> MutexGuard<'static, HashSet<String>> {
        static OWED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
        OWED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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

    #[cfg(test)]
    fn fresh() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(format!("test-{}", NEXT.fetch_add(1, Relaxed)))
    }
}

/// Co dzieje się z urządzeniem po zapisie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Ready,
    /// Zmiana odpytywania odłącza urządzenie i podłącza je na nowo.
    Reconnects,
}

/// Rozmowa z jedną rodziną urządzeń. Testy podstawiają port w pamięci.
pub trait Family: Send + Sync + 'static {
    const PLACE: Usage;
    /// Osobna kolekcja z raportami Feature.
    const FEATURES: Option<Usage> = None;

    fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        open(usb, Self::PLACE, Self::FEATURES)
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error>;
    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error>;

    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }
}

pub(crate) fn rival() -> bool {
    icue::is_running() || ngine_core::openrgb::external_active()
}

/// Otwiera urządzenie tylko wtedy, gdy nie zajmuje się nim inny program.
pub fn open(usb: &UsbInstance, place: Usage, features: Option<Usage>) -> Result<HidPort, Error> {
    if rival() {
        return Err(Error::Unavailable);
    }
    HidPort::open(usb, place, features)
}

/// Egzemplarz urządzenia razem z protokołem jego rodziny.
pub struct Device<F> {
    pub family: F,
    pub usb: UsbInstance,
}

impl<F: Family> Device<F> {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        let _turn = turn(&self.usb.id);
        action(&mut self.family.open(&self.usb)?)
    }

    fn read_after_reconnecting(&self) -> Result<Settings, Error> {
        const ATTEMPTS: usize = 10;
        const PAUSE: Duration = Duration::from_millis(500);
        for _ in 1..ATTEMPTS {
            sleep(PAUSE);
            if let Ok(settings) = self.read() {
                return Ok(settings);
            }
        }
        self.read()
    }
}

impl<F: Family> Connection for Device<F> {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port| self.family.read(port))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let state = self.talk(|port| self.family.write(port, before, after))?;
        let settings = match state {
            After::Ready => self.read(),
            After::Reconnects => self.read_after_reconnecting(),
        };
        settings?.confirm(before, after)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape(changed, draft)
    }
}

/// Zapis i odczyt tak, jak robi to `Device`, ale bez prawdziwego USB.
#[cfg(test)]
fn save<F: Family>(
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
    family.write(port, &before, &after)?;
    family.read(port)?.confirm(&before, &after)
}
