//! Windows Dynamic Lighting, via the OS broker. Discover only unclaimed
//! controllers and never enable them just to show a settings panel.
use crate::{
    DetectedDevice, DeviceKind, DirectLights, Integration, Report, RgbSupport,
    device_panel::{self, Device},
    widgets::{ACCENT, Icon},
};
use ngine_core::{
    adapters,
    device::Error,
    hid::lent,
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

pub const ID: &str = "windows-lighting";
const NAME: &str = "Windows Dynamic Lighting";

pub const INTEGRATION: Integration = Integration {
    id: ID,
    catalogue: Vec::new,
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Headset,
        DeviceKind::Strip,
    ],
    // Discovery runs after scan_routes, when owners of physical units are known.
    detect: |_| Vec::new(),
    name: NAME,
    vendor: "Microsoft",
    description: || NAME,
    icon: Icon::Lamp,
    accent: ACCENT,
    controls: None,
    mount,
    background: None,
    isolated: || false,
    startup: None,
    rgb: Some(RgbSupport::Direct(open)),
    input_profiles: false,
    game_events: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: &[],
};

fn mount(tab: Option<&str>, _: crate::Navigation, cx: &mut gpui::App) -> crate::panel::PanelView {
    device_panel::mount(&INTEGRATION, panels, tab, cx)
}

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
    physical: String,
    path: String,
    kind: DeviceKind,
    name: String,
    shape: Shape,
    available: bool,
    output_only: bool,
}

impl Descriptor {
    fn detected(&self) -> DetectedDevice {
        DetectedDevice {
            kind: self.kind,
            name: self.name.clone(),
            instance: Some(self.instance.clone()),
            shared_rgb: self.available,
        }
    }
}

// Keep the event subscription alive when a light becomes unavailable and
// the painter closes its handle. The broker may return ownership without a
// USB hotplug. Coalesce notifications through the inventory's bounded inbox.
static INVENTORY: Mutex<Option<async_channel::WeakSender<bool>>> = Mutex::new(None);

pub(crate) fn monitor(sender: async_channel::WeakSender<bool>) {
    *INVENTORY.lock().unwrap() = Some(sender);
}

fn availability_changed(inbox: &async_channel::WeakSender<bool>) {
    if let Some(inbox) = inbox.upgrade() {
        let _ = inbox.try_send(true);
    }
}

struct Subscription {
    array: LampArray,
    token: i64,
}
impl Subscription {
    fn listen(array: &LampArray) -> Option<Self> {
        let inbox = INVENTORY.lock().unwrap().clone()?;
        let handler = windows::Foundation::TypedEventHandler::<
            LampArray,
            windows::core::IInspectable,
        >::new(move |_, _| {
            availability_changed(&inbox);
            Ok(())
        });
        let token = array.AvailabilityChanged(&handler).ok()?;
        Some(Self {
            array: array.clone(),
            token,
        })
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.array.RemoveAvailabilityChanged(self.token);
    }
}

#[derive(Default)]
struct Scan {
    subscriptions: Vec<Subscription>,
    devices: Vec<Descriptor>,
    // No interface path or key means a diagnostic row can never be opened.
    virtual_counts: Vec<usize>,
}

static FOUND: Mutex<Scan> = Mutex::new(Scan {
    subscriptions: Vec::new(),
    devices: Vec::new(),
    virtual_counts: Vec::new(),
});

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

fn equipment(kind: LampArrayKind) -> Option<DeviceKind> {
    match kind {
        LampArrayKind::Keyboard => Some(DeviceKind::Keyboard),
        LampArrayKind::Mouse => Some(DeviceKind::Mouse),
        LampArrayKind::Headset => Some(DeviceKind::Headset),
        _ => None,
    }
}

fn lamp_count(array: &LampArray) -> Option<i32> {
    let count = array.LampCount().ok()?;
    (1..=4096).contains(&count).then_some(count)
}

fn describe(array: &LampArray, count: i32) -> Option<(DeviceKind, Shape)> {
    // Strip describes the rendering geometry of an unclassified output only.
    // It does not imply a physical LED strip in the inventory.
    let kind = equipment(array.LampArrayKind().ok()?).unwrap_or(DeviceKind::Strip);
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

fn is_host(name: &str, host: &str) -> bool {
    !host.is_empty() && name.trim().eq_ignore_ascii_case(host)
}

/// A PnP parent alone can be a Bluetooth radio. Require a matching USB
/// interface and the exact physical node in this scan, never just VID/PID.
fn verified_usb<'a>(
    physical: Option<&str>,
    path: &str,
    name: &str,
    host: &str,
    usb: &'a [adapters::UsbInstance],
) -> Option<&'a adapters::UsbInstance> {
    let id = physical.filter(|s| !s.trim().is_empty())?;
    let mut fields = path.trim_start_matches(r"\\?\").split('#');
    let bus = fields.next()?;
    if is_host(name, host)
        || !(bus.eq_ignore_ascii_case("hid") || bus.eq_ignore_ascii_case("usb"))
        || path.to_ascii_lowercase().contains("hid_device_system_vhf")
    {
        return None;
    }
    let model = adapters::usb_model_id(fields.next()?)?;
    usb.iter()
        .find(|d| d.id.eq_ignore_ascii_case(id) && (d.vid, d.pid) == model)
}

fn presentation(
    usb: &adapters::UsbInstance,
    kind: DeviceKind,
    name: &str,
    host: &str,
    descriptions: &[adapters::UsbDescription],
    reports: &[Report],
) -> (String, bool) {
    let existing = reports.iter().find(|r| {
        r.device
            .instance
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(&usb.id))
    });
    let model = descriptions
        .iter()
        .find(|d| &d.usb == usb)
        .map(|d| d.product.as_str());
    let label = [existing.map(|r| r.device.name.as_str()), model, Some(name)]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty() && !is_host(s, host) && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("USB {:04X}:{:04X}", usb.vid, usb.pid));
    (label, existing.is_some() || kind == DeviceKind::Strip)
}

fn scan(hardware: &adapters::HardwareSnapshot, reports: &[Report]) -> Option<Scan> {
    let _busy = lent::enter_any().ok()?;
    let selector = LampArray::GetDeviceSelector().ok()?;
    let list = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .ok()?
        .join()
        .ok()?;
    let mut scan = Scan::default();
    let host = std::env::var("COMPUTERNAME").unwrap_or_default();
    for i in 0..list.Size().ok()?.min(128) {
        let Ok(device) = list.GetAt(i) else { continue };
        let Ok(id) = device.Id() else { continue };
        let path = id.to_string();
        let physical = adapters::usb_instance_for_hid(&path);
        let name = device
            .Name()
            .ok()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let usb = verified_usb(physical.as_deref(), &path, &name, &host, hardware.usb());
        if usb.is_some_and(|u| crate::hardware::claimed(&u.id)) {
            continue;
        }
        let Some(array) = array(&path) else { continue };
        let Some(count) = lamp_count(&array) else {
            continue;
        };
        let Some(usb) = usb else {
            scan.virtual_counts.push(count as usize);
            continue;
        };
        let Some((kind, shape)) = describe(&array, count) else {
            continue;
        };
        let (name, output_only) = presentation(
            usb,
            kind,
            &name,
            &host,
            hardware.usb_descriptions(),
            reports,
        );
        if let Some(listener) = Subscription::listen(&array) {
            scan.subscriptions.push(listener);
        }
        let available = array.IsAvailable().unwrap_or(false);
        scan.devices.push(Descriptor {
            instance: format!("lamp-array/{}", usb.id),
            physical: usb.id.clone(),
            path,
            kind,
            shape,
            name,
            available,
            output_only,
        });
    }
    let ids = scan
        .devices
        .iter()
        .map(|d| d.instance.clone())
        .collect::<Vec<_>>();
    scan.devices
        .retain(|d| ids.iter().filter(|id| **id == d.instance).count() == 1);
    Some(scan)
}

pub(crate) fn discover(
    reports: &mut Vec<Report>,
    entry: &'static Integration,
    hardware: &adapters::HardwareSnapshot,
) {
    let apartment = Apartment::enter();
    let found = apartment
        .as_ref()
        .and_then(|_| scan(hardware, reports))
        .unwrap_or_default();
    for d in &found.devices {
        if d.output_only {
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
            continue;
        }
        reports.push(Report {
            entry,
            device: d.detected(),
        });
    }
    let previous = std::mem::replace(&mut *FOUND.lock().unwrap(), found);
    // Unsubscribe off the lock, while this thread still has a WinRT apartment.
    drop(previous);
}

pub(crate) fn outputs() -> Vec<DetectedDevice> {
    FOUND
        .lock()
        .unwrap()
        .devices
        .iter()
        .filter(|d| d.output_only)
        .map(Descriptor::detected)
        .collect()
}

pub(crate) fn virtual_outputs() -> Vec<(String, usize)> {
    FOUND
        .lock()
        .unwrap()
        .virtual_counts
        .iter()
        .map(|&count| (NAME.to_owned(), count))
        .collect()
}

pub(crate) fn owns(instance: &str) -> bool {
    FOUND
        .lock()
        .unwrap()
        .devices
        .iter()
        .any(|d| d.available && d.physical.eq_ignore_ascii_case(instance))
}

fn panels() -> Vec<Device> {
    FOUND
        .lock()
        .unwrap()
        .devices
        .iter()
        .filter(|d| !d.output_only)
        .map(|d| Device {
            kind: d.kind,
            name: d.name.clone(),
            instance: d.instance.clone(),
            connection: None,
            lights: Some(d.shape.clone().into()),
            note: if d.available {
                t!("hub.rgb.foreground").into()
            } else {
                t!("hub.rgb.unavailable").into()
            },
        })
        .collect()
}

pub(crate) fn open(instance: &str) -> Option<DirectLights> {
    let d = FOUND
        .lock()
        .unwrap()
        .devices
        .iter()
        .find(|d| d.instance == instance)?
        .clone();
    if ngine_core::openrgb::external_active()
        || crate::hardware::claimed(&d.physical)
        || adapters::usb_instance_for_hid(&d.path).as_deref() != Some(d.physical.as_str())
    {
        return None;
    }
    let _busy = lent::enter(&d.physical).ok()??;
    let apartment = Apartment::enter()?;
    let array = array(&d.path)?;
    let count = lamp_count(&array)?;
    if !array.IsAvailable().ok()? || describe(&array, count)? != (d.kind, d.shape.clone()) {
        return None;
    }
    let pause = Duration::from_nanos(
        (array.MinUpdateInterval().ok()?.Duration.max(0) as u64).saturating_mul(100),
    )
    .max(Duration::from_millis(16));
    let indices = (0..count).collect();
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
    physical: String,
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
        let _busy = lent::enter(&self.physical).map_err(|_| Error::Unavailable)?;
        if ngine_core::openrgb::external_active() || crate::hardware::claimed(&self.physical) {
            return Err(Error::Unavailable);
        }
        if !FOUND
            .lock()
            .unwrap()
            .devices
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
        let _busy = lent::enter(&self.physical).map_err(|_| Error::Unavailable)?;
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
    fn usual_pause(&self) -> Duration {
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
            // Release can still run during the farewell period. Once recording
            // owns the device, even an automatic Drop must not write to it.
            let _busy = lent::Busy::with(&self.physical).map_err(|_| Error::Unavailable)?;
            if lent::is_lent(&self.physical) {
                return Err(Error::Unavailable);
            }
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

    fn unit(id: &str) -> adapters::UsbInstance {
        adapters::UsbInstance {
            vid: 0x1b1c,
            pid: 0x0c1a,
            id: id.into(),
        }
    }

    #[test]
    fn broker_events_coalesce_and_do_not_keep_an_inventory_alive() {
        let (sender, receiver) = async_channel::bounded(1);
        let weak = sender.downgrade();
        availability_changed(&weak);
        availability_changed(&weak);
        assert_eq!(receiver.try_recv(), Ok(true));
        assert!(receiver.try_recv().is_err());
        drop(sender);
        availability_changed(&weak);
        assert!(receiver.is_closed());
    }

    #[test]
    fn virtual_host_unresolved_and_radio_paths_are_information_only() {
        let usb = [unit("a"), unit("b")];
        let path = r"\\?\HID#VID_1B1C&PID_0C1A&MI_01#unit";
        assert_eq!(verified_usb(Some("b"), path, "", "", &usb), Some(&usb[1]));
        assert!(verified_usb(None, path, "", "", &usb).is_none());
        assert!(verified_usb(Some("c"), path, "", "", &usb).is_none());
        assert!(verified_usb(Some("b"), path, " PC ", "pc", &usb).is_none());
        for path in [
            r"\\?\HID#HID_DEVICE_SYSTEM_VHF#unit",
            "hid#VID_1B1C&PID_0C23#unit",
            "bluetooth#VID_1B1C&PID_0C1A#unit",
        ] {
            assert!(verified_usb(Some("b"), path, "", "", &usb).is_none());
        }
        assert_eq!(equipment(LampArrayKind::Peripheral), None);
    }

    #[test]
    fn only_standalone_equipment_gets_a_card_and_uses_its_usb_product() {
        assert_ne!(ID, crate::extensions::ID);
        let known = Report {
            entry: &crate::extensions::INTEGRATION,
            device: DetectedDevice {
                instance: Some("A".into()),
                kind: DeviceKind::Keyboard,
                name: "Settings only".into(),
                shared_rgb: false,
            },
        };
        let descriptions = [adapters::UsbDescription {
            usb: unit("b"),
            product: "Standalone model".into(),
            serial: "sensitive".into(),
        }];
        let view = |id, kind| {
            presentation(
                &unit(id),
                kind,
                "HID",
                "PC",
                &descriptions,
                std::slice::from_ref(&known),
            )
        };
        assert_eq!(
            view("a", DeviceKind::Keyboard),
            ("Settings only".into(), true)
        );
        assert_eq!(
            view("b", DeviceKind::Strip),
            ("Standalone model".into(), true)
        );
        for kind in [DeviceKind::Keyboard, DeviceKind::Mouse, DeviceKind::Headset] {
            assert_eq!(view("b", kind), ("Standalone model".into(), false));
        }
    }

    #[test]
    fn positions_preserve_wire_order_and_handle_zero_dimensions() {
        let line = spots(&[(4., 0.), (0., 0.), (2., 0.)]);
        assert_eq!(line[0], Spot::new(1., 0.5));
        assert_eq!(line[2], Spot::new(0.5, 0.5));
        assert_eq!(spots(&[(0., 0.)]), [Spot::new(0.5, 0.5)]);
    }
}
