//! Wybór dokładnego egzemplarza i jego kolekcji HID. Żadnego dopasowania po nazwie.

use std::sync::Mutex;
use std::time::Duration;

use ngine_core::hid::{self, DeviceInfo, HidDevice, UsbInstance};
use ngine_ui::DeviceKind;

use super::protocol::{self, Error, Model, Report, State, Transport};
use crate::catalog;

#[derive(Clone)]
pub(super) struct Target {
    pub id: String,
    pub name: &'static str,
    pub model: Model,
    pid: u16,
}

impl Target {
    pub fn panels(self) -> impl Iterator<Item = Self> {
        let stages = Model::stages(self.pid).map(|model| Self {
            model,
            ..self.clone()
        });
        let buttons = Model::buttons(self.pid).map(|model| Self {
            model,
            ..self.clone()
        });
        std::iter::once(self).chain(stages).chain(buttons)
    }

    pub fn select(
        usb: &UsbInstance,
        kind: Option<DeviceKind>,
        instance: Option<&str>,
    ) -> Option<Self> {
        let model = Model::from_pid(usb.pid)?;
        let profile = catalog::find(usb.pid)?;
        if usb.vid != catalog::VID
            || usb.id.is_empty()
            || instance.is_some_and(|id| id != usb.id)
            || kind.is_some_and(|kind| kind != profile.kind)
        {
            return None;
        }
        Some(Self {
            model,
            id: usb.id.clone(),
            name: profile.name,
            pid: usb.pid,
        })
    }

    fn matches(&self, info: &DeviceInfo) -> bool {
        info.vendor_id() == catalog::VID
            && info.product_id() == self.pid
            && self
                .model
                .accepts(info.interface_number(), info.usage_page(), info.usage())
            && info
                .path()
                .to_str()
                .ok()
                .and_then(hid::usb_instance_for_hid)
                .as_ref()
                == Some(&self.id)
    }

    pub fn run(&self, change: Option<(State, State)>) -> Result<State, Error> {
        // Jedno żądanie i odpowiedź stanowią parę, także gdy otwarto dwa panele.
        static BUS: Mutex<()> = Mutex::new(());
        let _lock = BUS.lock().map_err(|_| Error::Unavailable)?;
        let devices = hid::collections(catalog::VID).map_err(|_| Error::Unavailable)?;
        let mut paths = devices.iter().filter(|info| self.matches(info));
        let path = paths.next().ok_or(Error::Unavailable)?;
        if paths.next().is_some() {
            return Err(Error::Ambiguous);
        }
        let path = path.path().to_str().map_err(|_| Error::Unavailable)?;
        let handle = hid::open_path(path).map_err(|_| Error::Unavailable)?;
        let info = handle.get_device_info().map_err(|_| Error::Unavailable)?;
        if !self.matches(&info) {
            return Err(Error::Unavailable);
        }
        let mut link = Link {
            handle,
            wait: Duration::from_millis(self.model.wait_ms),
        };
        protocol::run(&mut link, self.model, change)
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
            return Err(Error::Invalid);
        }
        feature[1..].try_into().map_err(|_| Error::Invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_requires_a_supported_pid_kind_and_instance() {
        let mut usb = UsbInstance {
            vid: catalog::VID,
            pid: 0x0084,
            id: "second".into(),
        };
        assert!(Target::select(&usb, Some(DeviceKind::Mouse), Some("first")).is_none());
        assert!(Target::select(&usb, Some(DeviceKind::Keyboard), Some("second")).is_none());
        assert!(Target::select(&usb, Some(DeviceKind::Mouse), Some("second")).is_some());
        usb.vid = 0x1234;
        assert!(Target::select(&usb, None, None).is_none());
        usb.vid = catalog::VID;
        usb.pid = 0x007d;
        assert!(Target::select(&usb, Some(DeviceKind::Mouse), None).is_some());
        usb.pid = 0x025c;
        assert!(Target::select(&usb, Some(DeviceKind::Keyboard), None).is_some());
        usb.pid = 0x0f1f;
        assert!(Target::select(&usb, None, None).is_none());
        usb.pid = 0x026b;
        assert!(Target::select(&usb, Some(DeviceKind::Keyboard), None).is_some());
    }
}
