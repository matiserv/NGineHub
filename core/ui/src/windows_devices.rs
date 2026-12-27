//! Windows Dynamic Lighting, via the OS broker. Discover only unclaimed
//! controllers and never enable them just to show a settings panel.
use crate::{DetectedDevice, DeviceKind, DirectLights, Integration, Report, device_panel::Device};
use ngine_core::{
    adapters,
    device::Error,
    lights::{Board, Output, Shape, Spot, argb},
    live::Frame,
    t,
};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::{
    Devices::{
        Enumeration::DeviceInformation,
        Lights::{LampArray, LampArrayKind},
    },
    System::VirtualKey,
    UI::Color,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};

pub(crate) mod battery;
struct Apartment;
impl Apartment {
    fn enter() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        Some(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

#[derive(Clone)]
struct Descriptor {
    instance: String,
    physical: Option<String>,
    path: String,
    kind: DeviceKind,
    name: String,
    shape: Shape,
    available: bool,
}
static FOUND: Mutex<Vec<Descriptor>> = Mutex::new(Vec::new());

fn spots(points: &[(f32, f32)]) -> Vec<Spot> {
    let scale = |v: f32, max: f32, fallback: f32| {
        if max > 0. && v.is_finite() {
            (v / max).clamp(0., 1.)
        } else {
            fallback
        }
    };
    let (x, y) = points
        .iter()
        .fold((0f32, 0f32), |(x, y), p| (x.max(p.0), y.max(p.1)));
    points
        .iter()
        .enumerate()
        .map(|(i, &(u, v))| {
            Spot::new(
                scale(u, x, (i as f32 + 0.5) / points.len() as f32),
                scale(v, y, 0.5),
            )
        })
        .collect()
}

fn describe(array: &LampArray) -> Option<(DeviceKind, Shape)> {
    let count = array.LampCount().ok()?;
    if !(1..=4096).contains(&count) {
        return None;
    }
    let kind = match array.LampArrayKind().ok()? {
        LampArrayKind::Keyboard => DeviceKind::Keyboard,
        LampArrayKind::Mouse => DeviceKind::Mouse,
        LampArrayKind::Headset => DeviceKind::Headset,
        _ => DeviceKind::Strip,
    };
    let points = (0..count)
        .map(|i| {
            let p = array.GetLampInfo(i).ok()?.Position().ok()?;
            Some((p.X, p.Y))
        })
        .collect::<Option<Vec<_>>>()?;
    let mut spots = spots(&points);
    if kind == DeviceKind::Keyboard {
        for key in ngine_core::keys::KEYS {
            if key.vk == 0 {
                continue;
            }
            if let Ok(indices) = array.GetIndicesForKey(VirtualKey(key.vk.into())) {
                for &i in indices.as_slice() {
                    if let Some(spot) = spots.get_mut(i as usize) {
                        spot.key = Some(key.hid);
                    }
                }
            }
        }
        Some((kind, Shape::board(Board::FULL, spots)))
    } else {
        Some((kind, Shape::zones(spots)))
    }
}

fn array(path: &str) -> Option<LampArray> {
    let array = LampArray::FromIdAsync(&HSTRING::from(path))
        .ok()?
        .join()
        .ok()?;
    (array.IsConnected().ok()?
        && array
            .DeviceId()
            .ok()?
            .to_string()
            .eq_ignore_ascii_case(path))
    .then_some(array)
}

fn candidate(
    physical: Option<&str>,
    path: &str,
    usb: &[adapters::UsbInstance],
    claimed: impl Fn(&str) -> bool,
) -> bool {
    if let Some(id) = physical {
        return !claimed(id);
    }
    // Bluetooth and virtual arrays may have no USB ancestor. If a USB HID
    // path cannot be resolved and a matching unit is claimed, do not guess
    // whether it is the one behind this interface.
    let Some(model) = path.split('#').nth(1).and_then(adapters::usb_model_id) else {
        return true;
    };
    !usb.iter()
        .any(|d| (d.vid, d.pid) == model && claimed(&d.id))
}

fn scan(hardware: &adapters::HardwareSnapshot) -> Option<Vec<Descriptor>> {
    let _apartment = Apartment::enter()?;
    let selector = LampArray::GetDeviceSelector().ok()?;
    let list = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .ok()?
        .join()
        .ok()?;
    let mut devices = vec![];
    for i in 0..list.Size().ok()?.min(128) {
        let Ok(device) = list.GetAt(i) else { continue };
        let Ok(id) = device.Id() else { continue };
        let path = id.to_string();
        let physical = adapters::usb_instance_for_hid(&path);
        if !candidate(
            physical.as_deref(),
            &path,
            hardware.usb(),
            crate::hardware::claimed,
        ) {
            continue;
        }
        let Some(array) = array(&path) else { continue };
        let Some((kind, shape)) = describe(&array) else {
            continue;
        };
        let name = device
            .Name()
            .ok()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let instance = format!(
            "lamp-array/{}",
            physical
                .clone()
                .unwrap_or_else(|| adapters::interface_key(&path))
        );
        let available = array.IsAvailable().unwrap_or(false);
        devices.push(Descriptor {
            instance,
            physical,
            path,
            kind,
            shape,
            name: format!("{name} · Windows Dynamic Lighting"),
            available,
        });
    }
    let ids = devices
        .iter()
        .map(|d| d.instance.clone())
        .collect::<Vec<_>>();
    devices.retain(|d| ids.iter().filter(|id| **id == d.instance).count() == 1);
    Some(devices)
}

pub(crate) fn discover(
    reports: &mut Vec<Report>,
    entry: &'static Integration,
    hardware: &adapters::HardwareSnapshot,
) {
    let devices = scan(hardware).unwrap_or_default();
    for d in &devices {
        if d.kind == DeviceKind::Strip {
            let count = d.shape.spots().len();
            argb::register(
                &d.instance,
                vec![argb::Port::new(
                    "output/array",
                    "LampArray",
                    count,
                    count,
                    count,
                )],
            );
        }
        reports.push(Report {
            entry,
            device: DetectedDevice {
                kind: d.kind,
                name: d.name.clone(),
                instance: Some(d.instance.clone()),
                shared_rgb: d.available,
            },
        });
    }
    *FOUND.lock().unwrap() = devices;
}

pub(crate) fn owns(instance: &str) -> bool {
    FOUND.lock().unwrap().iter().any(|d| {
        d.available
            && d.physical
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(instance))
    })
}

pub(crate) fn panels() -> Vec<Device> {
    FOUND
        .lock()
        .unwrap()
        .iter()
        .map(|d| Device {
            kind: d.kind,
            name: d.name.clone(),
            instance: d.instance.clone(),
            connection: None,
            lights: Some(d.shape.clone().into()),
            note: if d.available {
                "Windows Dynamic Lighting".into()
            } else {
                t!("device.busy").into()
            },
        })
        .collect()
}

pub(crate) fn open(instance: &str) -> Option<DirectLights> {
    let d = FOUND
        .lock()
        .unwrap()
        .iter()
        .find(|d| d.instance == instance)?
        .clone();
    if ngine_core::openrgb::external_active()
        || d.physical.as_deref().is_some_and(crate::hardware::claimed)
        || adapters::usb_instance_for_hid(&d.path) != d.physical
    {
        return None;
    }
    let apartment = Apartment::enter()?;
    let array = array(&d.path)?;
    if !array.IsAvailable().ok()? || describe(&array)? != (d.kind, d.shape.clone()) {
        return None;
    }
    let pause = Duration::from_nanos(
        (array.MinUpdateInterval().ok()?.Duration.max(0) as u64).saturating_mul(100),
    )
    .max(Duration::from_millis(16));
    let indices = (0..array.LampCount().ok()?).collect();
    let output = Lights {
        array,
        physical: d.physical,
        path: d.path,
        indices,
        pause,
        enabled: false,
        checked: std::cell::Cell::new(Instant::now()),
        _apartment: apartment,
    };
    Some(DirectLights {
        element: d.kind.art(),
        shape: d.shape,
        output: Box::new(output),
    })
}

struct Lights {
    physical: Option<String>,
    path: String,
    array: LampArray,
    indices: Vec<i32>,
    pause: Duration,
    enabled: bool,
    checked: std::cell::Cell<Instant>,
    _apartment: Apartment,
}
impl Output for Lights {
    fn status(&self) -> Result<(), Error> {
        self.checked.set(Instant::now());
        if ngine_core::openrgb::external_active()
            || self
                .physical
                .as_deref()
                .is_some_and(crate::hardware::claimed)
        {
            return Err(Error::Unavailable);
        }
        if !FOUND
            .lock()
            .unwrap()
            .iter()
            .any(|d| d.path == self.path && d.physical == self.physical)
        {
            return Err(Error::Unavailable);
        }
        if !self.array.IsConnected().unwrap_or(false)
            || !self.array.IsAvailable().unwrap_or(false)
            || self.enabled && !self.array.IsEnabled().unwrap_or(false)
        {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if self.indices.len() != frame.zones.len() {
            return Err(Error::UnexpectedReply);
        }
        self.status()?;
        if !self.enabled {
            self.array
                .SetIsEnabled(true)
                .map_err(|_| Error::Unavailable)?;
            self.enabled = true;
        }
        let colors = frame
            .zones
            .iter()
            .map(|c| Color {
                A: 255,
                R: c.0,
                G: c.1,
                B: c.2,
            })
            .collect::<Vec<_>>();
        self.array
            .SetColorsForIndices(&colors, &self.indices)
            .map_err(|_| Error::Unavailable)
    }
    fn pause(&self) -> Duration {
        self.pause
    }
    fn refresh_at(&self) -> Option<Instant> {
        self.enabled
            .then(|| self.checked.get() + Duration::from_secs(2))
    }
    fn refresh(&self) -> bool {
        false
    }
    fn release(&mut self) -> Result<(), Error> {
        if self.enabled {
            self.array
                .SetIsEnabled(false)
                .map_err(|_| Error::Unavailable)?;
            self.enabled = false;
        }
        Ok(())
    }
}
impl Drop for Lights {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_resolved_second_unit_can_fall_back_while_its_twin_is_claimed() {
        let usb = [adapters::UsbInstance {
            vid: 0x1b1c,
            pid: 0x0c1a,
            id: "a".into(),
        }];
        let path = "hid#VID_1B1C&PID_0C1A&MI_01#unit";
        let busy = |id: &str| id == "a";
        assert!(!candidate(Some("a"), path, &usb, busy));
        assert!(candidate(Some("b"), path, &usb, busy));
        assert!(!candidate(None, path, &usb, busy));
        assert!(candidate(None, path, &usb, |_| false));
        assert!(candidate(None, "hid#VID_1B1C&PID_0C23#unit", &usb, busy));
        assert!(candidate(None, "bluetooth#virtual", &usb, busy));
    }
    #[test]
    fn unmapped_paths_get_opaque_stable_keys() {
        let id = adapters::interface_key("HID#serial-Example#interface");
        assert_eq!(id, adapters::interface_key("hid#SERIAL-example#interface"));
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(id, adapters::interface_key("HID#serial-Other#interface"));
    }
    #[test]
    fn positions_preserve_wire_order_and_handle_zero_dimensions() {
        let line = spots(&[(4., 0.), (0., 0.), (2., 0.)]);
        assert_eq!(line[0], Spot::new(1., 0.5));
        assert_eq!(line[2], Spot::new(0.5, 0.5));
        assert_eq!(spots(&[(0., 0.)]), [Spot::new(0.5, 0.5)]);
    }
}
