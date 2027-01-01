//! Wybór dokładnego egzemplarza i jego kolekcji HID. Żadnego dopasowania po nazwie.

use std::sync::{Condvar, Mutex};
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

static BUSY: Mutex<Vec<String>> = Mutex::new(Vec::new());
static READY: Condvar = Condvar::new();
pub(in crate::settings) struct Turn(String);
impl Turn {
    fn acquire(instance: &str) -> Self {
        let id = instance.to_ascii_lowercase();
        let busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let mut busy = READY
            .wait_while(busy, |held| held.contains(&id))
            .unwrap_or_else(|e| e.into_inner());
        busy.push(id.clone());
        Turn(id)
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|s| s != &self.0);
        READY.notify_all();
    }
}
pub(super) fn bus(instance: &str) -> Result<Turn, Error> {
    if instance.trim().is_empty() || hid::lent::is_lent(instance) {
        return Err(Error::Unavailable);
    }
    let guard = Turn::acquire(instance);
    if hid::lent::is_lent(instance) {
        return Err(Error::Unavailable);
    }
    available()?;
    Ok(guard)
}

#[test]
fn unrelated_device_does_not_wait_on_a_slow_panel() {
    let first = Turn::acquire("fixture-one");
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _other = Turn::acquire("fixture-two");
        tx.send(1).unwrap();
        let _same = Turn::acquire("FIXTURE-ONE");
        tx.send(2).unwrap();
    });
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(1));
    assert!(rx.try_recv().is_err());
    drop(first);
    worker.join().unwrap();
    assert_eq!(rx.recv(), Ok(2));
}

pub(super) fn collection_path(
    pid: u16,
    instance: &str,
    accept: impl Fn(&hid::DeviceInfo) -> bool,
) -> Result<String, Error> {
    let devices = hid::instance_collections(catalog::VID, pid, instance)?;
    let mut paths = devices
        .iter()
        .filter(|info| accept(info))
        .filter_map(|info| info.path().to_str().ok());
    let path = paths.next().ok_or(Error::Unavailable)?;
    if paths.any(|p| p != path) {
        return Err(Error::Ambiguous);
    }
    Ok(path.to_owned())
}
pub(super) fn endpoint(
    pid: u16,
    instance: &str,
    accept: impl Fn(&hid::DeviceInfo) -> bool,
) -> Result<HidDevice, Error> {
    let path = collection_path(pid, instance, accept)?;
    hid::open_instance_path(&path, instance).map_err(|_| Error::Unavailable)
}
fn feature(info: &hid::DeviceInfo, report: u8, bytes: usize) -> bool {
    info.path()
        .to_str()
        .ok()
        .and_then(hid::report_shape)
        .is_some_and(|shape| {
            (cfg!(target_os = "linux") || usize::from(shape.feature) == bytes)
                && shape.reports.contains(&('f', report))
        })
}

/// Linux reports IDs without lengths during enumeration. Verify the opened
/// descriptor before the first send, including HIDAPI's report ID byte.
pub(super) fn feature_endpoint(
    pid: u16,
    instance: &str,
    interface: Option<i32>,
    report: u8,
    bytes: usize,
) -> Result<HidDevice, Error> {
    let handle = endpoint(pid, instance, |info| {
        interface.is_none_or(|n| info.interface_number() == n) && feature(info, report, bytes)
    })?;
    #[cfg(target_os = "linux")]
    {
        let mut descriptor = [0; hid::MAX_REPORT_DESCRIPTOR_SIZE];
        let length = handle
            .get_report_descriptor(&mut descriptor)
            .map_err(|_| Error::Unavailable)?;
        let raw = descriptor.get(..length).ok_or(Error::UnexpectedReply)?;
        if ngine_core::protocols::reports::feature_size(raw, report) != Some(bytes) {
            return Err(Error::OtherModel);
        }
    }
    Ok(handle)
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
    pub(super) fn dpi_shift(self) -> Option<ngine_core::dpi_shift::Source> {
        let range = protocol::Shift::range(self.model)?;
        Some(ngine_core::dpi_shift::Source::new(
            range,
            move |dpi, held| {
                let (mut link, shift) = {
                    let _turn = bus(&self.instance)?;
                    let mut link = Link {
                        handle: self.open()?,
                        wait: Duration::from_millis(self.model.wait_ms),
                    };
                    let Some(shift) =
                        protocol::Shift::press(&mut link, self.model, dpi, || held.down())?
                    else {
                        return Ok(());
                    };
                    (link, shift)
                };
                // Release the bus during the hold. A panel edit on the same
                // device must be allowed to supersede the temporary setting.
                if held.wait() {
                    let _turn = bus(&self.instance)?;
                    shift.release(&mut link)?;
                }
                Ok(())
            },
        ))
    }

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
        if matches!(self.pid, SHARED_DONGLE | 0x00a4) {
            settings.identity = Identity::Unknown;
        }
        settings
    }

    fn talk<T>(&self, action: impl FnOnce(&mut Link) -> Result<T, Error>) -> Result<T, Error> {
        // Jedno żądanie i odpowiedź stanowią parę, także gdy otwarto dwa panele.
        let _turn = bus(&self.instance)?;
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
