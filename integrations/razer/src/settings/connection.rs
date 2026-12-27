//! Wybór dokładnego egzemplarza i jego kolekcji HID. Żadnego dopasowania po nazwie.

use std::sync::Mutex;
use std::time::Duration;

use ngine_core::device::{Battery, Connection, Error, Identity, Setting, Settings};
use ngine_core::hid::{self, HidDevice};

use super::protocol::{self, Model, Report, Transport};
use crate::catalog;

pub(super) fn available() -> Result<(), Error> {
    if ngine_ui::synapse_active() || ngine_core::openrgb::external_active() {
        Err(Error::Unavailable)
    } else {
        Ok(())
    }
}

pub(super) fn bus() -> Result<std::sync::MutexGuard<'static, ()>, Error> {
    static BUS: Mutex<()> = Mutex::new(());
    let guard = BUS.lock().unwrap_or_else(|e| e.into_inner());
    available()?;
    Ok(guard)
}

pub(super) fn endpoint(
    pid: u16,
    instance: &str,
    accept: impl Fn(&hid::DeviceInfo) -> bool,
) -> Result<HidDevice, Error> {
    let devices = hid::instance_collections(catalog::VID, pid, instance)?;
    let mut paths = devices
        .iter()
        .filter(|info| accept(info))
        .filter_map(|info| info.path().to_str().ok());
    let path = paths.next().ok_or(Error::Unavailable)?;
    if paths.any(|p| p != path) {
        return Err(Error::Ambiguous);
    }
    hid::open_instance_path(path, instance).map_err(|_| Error::Unavailable)
}

/// HyperPolling Wireless Dongle obsługuje różne myszy, a protokół nie mówi,
/// która jest teraz sparowana.
const SHARED_DONGLE: u16 = 0x00b3;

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

    fn mark(&self, mut settings: Settings) -> Settings {
        if self.pid == SHARED_DONGLE {
            settings.identity = Identity::Unknown;
        }
        settings
    }

    fn talk<T>(&self, action: impl FnOnce(&mut Link) -> Result<T, Error>) -> Result<T, Error> {
        // Jedno żądanie i odpowiedź stanowią parę, także gdy otwarto dwa panele.
        let _turn = bus()?;
        action(&mut Link {
            handle: self.open()?,
            wait: Duration::from_millis(self.model.wait_ms),
        })
    }

    fn open(&self) -> Result<HidDevice, Error> {
        endpoint(self.pid, &self.instance, |info| {
            self.model
                .accepts(info.interface_number(), info.usage_page(), info.usage())
        })
    }
}

impl Connection for RazerDevice {
    fn read(&self) -> Result<Settings, Error> {
        let settings = self.talk(|link| protocol::read(link, self.model))?;
        Ok(self.mark(settings))
    }

    /// Pełny odczyt to dziesiątki pytań, a tu wystarcza jedno.
    fn battery(&self) -> Result<Option<Battery>, Error> {
        if !self.model.has_battery() {
            return Ok(None);
        }
        self.talk(|link| protocol::battery(link, self.model))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let settings = self.talk(|link| protocol::write(link, self.model, before, after))?;
        Ok(self.mark(settings))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        protocol::reshape(self.model, changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        let settings = self.talk(|link| protocol::select_profile(link, self.model, number))?;
        Ok(self.mark(settings))
    }
}

pub(super) struct Link {
    pub handle: HidDevice,
    pub wait: Duration,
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

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::trace::replay::Replay;

    #[test]
    fn a_dongle_for_many_mice_does_not_promise_which_one_answers() {
        use ngine_core::device::{Origin, Storage};
        let identity = |pid| {
            let device = RazerDevice::new(pid, "test".into()).unwrap();
            let settings = Settings::new(Storage::Device, Origin::Device);
            device.mark(settings).identity
        };
        assert_eq!(identity(SHARED_DONGLE), Identity::Unknown);
        assert_eq!(identity(0x007c), Identity::Usb);
    }

    #[test]
    fn a_busy_mouse_from_a_recording_is_asked_about_its_battery_again() {
        let zeros = |count| "00 ".repeat(count);
        let ask = format!("00 00 3F 00 00 00 02 07 80 {}85 +1", zeros(80));
        let busy = format!("00 01 3F 00 00 00 02 07 80 {}85 +1", zeros(80));
        let done = format!("00 02 3F 00 00 00 02 07 80 00 C0 {}45 +1", zeros(78));
        let report = format!(
            "[traffic 1532:007C#1 if0 0001:0002 nginehub]\n\
             -1.000 >f 0.5 {ask}\n-0.939 <f 0.5 {busy}\n\
             -0.938 >f 0.5 {ask}\n-0.877 <f 0.5 {done}\n"
        );
        let recording = Replay::from_report(&report, "1532:007C").unwrap();
        let mut link = Link {
            handle: HidDevice::replay(recording),
            wait: Duration::ZERO,
        };
        let model = Model::from_pid(0x007c).unwrap();
        assert_eq!(
            protocol::battery(&mut link, model),
            Ok(Some(Battery {
                percent: 75,
                charging: None
            }))
        );
        assert_eq!(link.handle.left(), 0);
    }
}
