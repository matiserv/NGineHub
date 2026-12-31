//! rgbNgine consumes the private SDK's inventory. The hardware list belongs
//! to OpenRGB. We only map its types, physical identities and capabilities.
use super::{Controller, Details, Found, modes};
use crate::{adapters::interface_key, hid, layout::Element};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
mod tests;

pub const ID: &str = "rgbngine";
static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
}

/// Device types in OpenRGB 1.1, SDK v5. Lights, accessories, storage,
/// controllers and future types without a specific illustration use a strip.
pub fn position(device: &Controller) -> Element {
    match device.kind {
        0 | 19 => Element::Motherboard,
        1 => Element::Ram,
        2 => Element::Gpu,
        3 => Element::Fan,
        5 | 18 => Element::Keyboard,
        6 => Element::Mouse,
        7 => Element::Mousepad,
        8 => Element::Headset,
        10 => Element::Gamepad,
        12 => Element::Speakers,
        15 => Element::Case,
        16 => Element::Microphone,
        20 => Element::Monitor,
        _ => Element::Strip,
    }
}

fn hid_path(location: &str) -> Option<&str> {
    let path = location
        .split_once(':')
        .filter(|(prefix, _)| {
            matches!(
                prefix.trim().to_ascii_lowercase().as_str(),
                "hid" | "usb" | "hidapi"
            )
        })
        .map_or(location, |(_, path)| path.trim());
    if path
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case(r"\\?\hid#"))
        || path
            .strip_prefix("/dev/hidraw")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    {
        Some(path)
    } else {
        None
    }
}

/// For a real USB collection use exactly the same parent as native drivers
/// and LampArray. Never replace a disconnected USB device with a synthetic
/// identity. SDK-only transports are keyed by endpoint, never list index.
pub fn identify(device: &Controller) -> Option<String> {
    identify_with(device, hid::usb_instance_for_hid)
}

fn identify_with(
    device: &Controller,
    parent: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let location = device.location.trim();
    if let Some(path) = hid_path(location) {
        if let Some(id) = parent(path) {
            return Some(id);
        }
        if hid::model(path).is_some() || path.to_ascii_lowercase().contains("#vid_") {
            return None;
        }
        #[cfg(target_os = "linux")]
        if path.starts_with("/dev/hidraw") {
            let file = std::path::Path::new(path).file_name()?;
            let node = std::fs::canonicalize(
                std::path::Path::new("/sys/class/hidraw")
                    .join(file)
                    .join("device"),
            )
            .ok()?;
            return Some(interface_key(&format!("openrgb:{}", node.display())));
        }
    }
    let name = device.name.trim();
    if name.is_empty() && location.is_empty() {
        return None;
    }
    Some(interface_key(&format!(
        "openrgb\0{}\0{}\0{}\0{location}",
        device.kind,
        device.vendor.trim(),
        name
    )))
}

pub(super) fn current(device: &Controller, expected: &str) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(path) = hid_path(device.location.trim())
        && path.starts_with("/dev/hidraw")
        && rustix::fs::access(
            path,
            rustix::fs::Access::READ_OK | rustix::fs::Access::WRITE_OK,
        )
        .is_err()
    {
        return false;
    }
    enabled() && identify(device).as_deref() == Some(expected)
}

pub(super) fn can_stream(info: &Details) -> bool {
    info.device.leds > 0
        && !info.device.name.trim().is_empty()
        && modes::streams_colors(&info.device.vendor, &info.modes)
        && (!info.direct
            || info
                .modes
                .get(info.active)
                .is_some_and(|mode| !mode.saves_itself()))
}

pub(super) fn found(info: Details) -> Found {
    let paintable = can_stream(&info);
    let has_effects = info.active < info.modes.len()
        && (!paintable
            || info.modes.len() > 1
            || info.modes.iter().any(|mode| mode.has_brightness()))
        && !modes::volatile_effects(&info.modes).is_empty();
    Found {
        paintable,
        has_effects,
        // Resizing ports is a dedicated driver operation. The generic
        // provider uses the actual LED and zone counts supplied by the SDK.
        digital: None,
        zones: info.led_zones(),
        positions: info.positions,
        device: info.device,
    }
}
