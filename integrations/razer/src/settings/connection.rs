//! Wybór dokładnego egzemplarza i jego kolekcji HID. Żadnego dopasowania po nazwie.

use std::sync::Mutex;
use std::time::Duration;

use ngine_core::device::{Battery, Connection, Error, Setting, Settings};
use ngine_core::hid::{self, HidDevice};

use super::protocol::{self, Model, Report, Transport};
use crate::catalog;

pub(super) struct RazerDevice {
    pid: u16,
    instance: String,
    model: Model,
}

impl RazerDevice {
    /// `None` oznacza model bez udokumentowanych ustawień.
    pub fn new(pid: u16, instance: String) -> Option<Self> {
        let model = Model::from_pid(pid)?;
        Some(Self {
            pid,
            instance,
            model,
        })
    }

    fn talk<T>(&self, action: impl FnOnce(&mut Link) -> Result<T, Error>) -> Result<T, Error> {
        // Jedno żądanie i odpowiedź stanowią parę, także gdy otwarto dwa panele.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        action(&mut Link {
            handle: self.open()?,
            wait: Duration::from_millis(self.model.wait_ms),
        })
    }

    fn open(&self) -> Result<HidDevice, Error> {
        let devices = hid::instance_collections(catalog::VID, self.pid, &self.instance)?;
        let mut paths = devices
            .iter()
            .filter(|info| {
                self.model
                    .accepts(info.interface_number(), info.usage_page(), info.usage())
            })
            .filter_map(|info| info.path().to_str().ok());
        let path = paths.next().ok_or(Error::Unavailable)?;
        if paths.next().is_some() {
            return Err(Error::Ambiguous);
        }
        hid::open_instance_path(path, &self.instance).map_err(|_| Error::Unavailable)
    }
}

impl Connection for RazerDevice {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|link| protocol::read(link, self.model))
    }

    /// Pełny odczyt to dziesiątki pytań, a tu wystarcza jedno.
    fn battery(&self) -> Result<Option<Battery>, Error> {
        let percent = self.talk(|link| protocol::battery(link, self.model))?;
        Ok(percent.map(|percent| Battery {
            percent,
            charging: None,
        }))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|link| protocol::write(link, self.model, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        protocol::reshape(self.model, changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|link| protocol::select_profile(link, self.model, number))
    }
}

struct Link {
    handle: HidDevice,
    wait: Duration,
}

impl Transport for Link {
    fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
        // Raport Feature ma w hidapi dodatkowy bajt 0 z numerem raportu.
        let mut feature = [0; 91];
        feature[1..].copy_from_slice(request);
        hid::send(&self.handle, &feature, true).map_err(|_| Error::Unavailable)?;
        std::thread::sleep(self.wait);
        feature.fill(0);
        let length = self
            .handle
            .get_feature_report(&mut feature)
            .map_err(|_| Error::Unavailable)?;
        if length != feature.len() || feature[0] != 0 {
            return Err(Error::UnexpectedReply);
        }
        feature[1..].try_into().map_err(|_| Error::UnexpectedReply)
    }
}
