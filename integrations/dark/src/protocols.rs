//! Starsze klawiatury Dark Project. Każda rodzina ma innego producenta
//! elektroniki, więc i inny protokół. Opisy i źródła: docs/review-dark.md.

pub mod bfg;
pub mod dp_one;
mod entries;
pub mod gamma;
pub mod gsky;
pub mod kd3b;
pub mod kd98;
pub mod me4;
mod port;
pub mod retention;
pub mod terra;
pub mod terra_vial;
pub mod witmod;

use std::sync::{Mutex, MutexGuard};

use ngine_core::{
    adapters::UsbDescription,
    device::{Calibration, Connection, Error, KeyTravel, Setting, Settings},
    hid::Collection,
    lights::Shape,
    protocols::onboard::{self, macros, pairs},
};
pub use port::HidPort;
use port::Port;
use retention::Board as _;

/// Pytanie i odpowiedź tworzą parę, także gdy obok panelu trwa animacja.
static BUS: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Odłączona klawiatura traci zgodę na animacje i kończy etap próby.
pub(crate) fn disconnected(devices: &[UsbDescription]) {
    witmod::Board::sessions().disconnected(devices);
    gamma::live::Board::sessions().disconnected(devices);
}

/// Rozmowa z jedną rodziną klawiatur. Testy podstawiają port w pamięci.
pub trait Family: Send + Sync + 'static {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error>;
    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error>;
    fn select_profile(&self, _port: &mut dyn Port, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    /// Dopasowuje stronę, gdy jedno ustawienie zmienia zestaw pozostałych.
    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }
    /// To samo, ale z ostatnim odczytem pod ręką.
    fn reshape_from(&self, _stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        self.reshape(changed, draft)
    }
    /// Położenie klawiszy, jeśli układ modelu jest potwierdzony.
    fn keyboard_shape(&self) -> Option<Shape> {
        None
    }
    /// Kolory na żywo działają bez próby, gdy klawiatura pokazuje kolory klawiszy.
    fn paints_live(&self) -> bool {
        false
    }
    /// Tylko klawiatury z przełącznikami magnetycznymi.
    fn sensors(&self) -> Option<&'static Sensors> {
        None
    }
    /// Potrzebne, gdy odczyt ustawia `Settings::can_restore_factory`.
    fn restore_factory(&self, _port: &mut dyn Port) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// Pomiary przełączników. Zwykłe funkcje, bo podgląd i kalibracja trwają
/// dłużej niż jedna rozmowa z klawiaturą. Klawisze podaje `Magnetic::key`.
pub struct Sensors {
    /// Skok jednego klawisza w procentach.
    pub travel: fn(&mut dyn Port, u16) -> Result<Option<u8>, Error>,
    /// Zaczyna albo kończy kalibrację.
    pub calibrate: fn(&mut dyn Port, bool) -> Result<(), Error>,
    /// Klawisze, które właśnie zgłaszają, że są gotowe.
    pub calibrated: fn(&mut dyn Port) -> Result<Vec<u16>, Error>,
    pub keys: fn() -> Vec<u16>,
}

struct Preview {
    port: HidPort,
    sensors: &'static Sensors,
    key: u16,
}

impl KeyTravel for Preview {
    fn percent(&mut self) -> Result<Option<u8>, Error> {
        let _turn = turn();
        (self.sensors.travel)(&mut self.port, self.key)
    }
}

// Do not mix travel requests with calibration on the same connection.
static CALIBRATING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn calibrating(instance: &str) -> bool {
    CALIBRATING.lock().unwrap().iter().any(|id| id == instance)
}

struct Calibrating<P: Port + Send> {
    instance: String,
    port: P,
    sensors: &'static Sensors,
    left: Vec<u16>,
}

impl<P: Port + Send> Calibrating<P> {
    fn start(mut port: P, sensors: &'static Sensors, instance: String) -> Result<Self, Error> {
        let _turn = turn();
        if calibrating(&instance) {
            return Err(Error::Unavailable);
        }
        (sensors.calibrate)(&mut port, true)?;
        CALIBRATING.lock().unwrap().push(instance.clone());
        let left = (sensors.keys)();
        Ok(Self {
            instance,
            port,
            sensors,
            left,
        })
    }
}

impl<P: Port + Send> Calibration for Calibrating<P> {
    fn remaining(&mut self) -> Result<Vec<u16>, Error> {
        if !self.left.is_empty() {
            let _turn = turn();
            // Gotowość bywa chwilowa, więc raz zgłoszony klawisz już się liczy.
            let done = (self.sensors.calibrated)(&mut self.port)?;
            self.left.retain(|key| !done.contains(key));
        }
        Ok(self.left.clone())
    }
}

impl<P: Port + Send> Drop for Calibrating<P> {
    fn drop(&mut self) {
        let _turn = turn();
        CALIBRATING
            .lock()
            .unwrap()
            .retain(|id| id != &self.instance);
        if (self.sensors.calibrate)(&mut self.port, false).is_err() {
            ngine_core::trace::error("dark", "calibration: no answer to the stop command");
        }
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
    fn keyboard_shape(&self) -> Option<Shape> {
        self.family.keyboard_shape()
    }

    fn paints_live(&self) -> bool {
        self.family.paints_live()
    }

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

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape(changed, draft)
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        self.family.reshape_from(stored, changed, draft)
    }

    fn can_preview_travel(&self) -> bool {
        self.family.sensors().is_some()
    }

    fn preview_travel(&self, key: u16) -> Result<Box<dyn KeyTravel>, Error> {
        let sensors = self.family.sensors().ok_or(Error::Unavailable)?;
        let port = HidPort(self.collection.open(&self.instance)?);
        Ok(Box::new(Preview { port, sensors, key }))
    }

    fn can_calibrate(&self) -> bool {
        self.family.sensors().is_some()
    }

    fn calibrate(&self) -> Result<Box<dyn Calibration>, Error> {
        let sensors = self.family.sensors().ok_or(Error::Unavailable)?;
        let port = HidPort(self.collection.open(&self.instance)?);
        Ok(Box::new(Calibrating::start(
            port,
            sensors,
            self.instance.clone(),
        )?))
    }

    fn restore_factory(&self) -> Result<Settings, Error> {
        self.talk(|port| {
            self.family.restore_factory(port)?;
            self.family.read(port)
        })
    }
}
