//! Optional, passive G-key input. Do not bind the system volume or microphone.
use lifengine_core::VENDOR;
use ngine_core::{adapters::HardwareSnapshot, hid};
const G35: u16 = 0x0a15;
fn path(instance: &str) -> Option<String> {
    if instance.is_empty() {
        return None;
    }
    let collections = hid::instance_collections(VENDOR, G35, instance).ok()?;
    // The keys are on the consumer control report. An ambiguous collection
    // must not cause another interface (especially a keyboard) to be opened.
    let mut found = collections
        .iter()
        .filter(|d| d.usage_page() == 0x0c && d.usage() == 1);
    let path = found.next()?.path().to_str().ok()?;
    found.next().is_none().then(|| path.to_owned())
}
pub fn sources() -> Vec<(String, String)> {
    HardwareSnapshot::default()
        .usb()
        .iter()
        .filter(|u| u.vid == VENDOR && u.pid == G35 && path(&u.id).is_some())
        .map(|u| (u.id.clone(), "Logitech G35 · G1 / G2 / G3".into()))
        .collect()
}

fn press(held: &mut u8, report: &[u8]) -> Option<i16> {
    let [1, flags, ..] = report else { return None };
    let keys = flags & 0x1c;
    let before = std::mem::replace(held, keys);
    if before != 0 {
        return None;
    }
    match keys {
        4 => Some(-1),
        8 => Some(0),
        16 => Some(1),
        _ => None,
    }
}

pub struct Keys {
    device: hid::HidDevice,
    held: u8,
}
impl Keys {
    pub fn open(instance: &str) -> Option<Self> {
        if crate::system::hub_running() {
            return None;
        }
        let device = hid::open_instance_path(&path(instance)?, instance).ok()?;
        Some(Self { device, held: 0 })
    }
    pub fn poll(&mut self) -> Option<Option<i16>> {
        let mut frame = [0; 64];
        let n = self.device.read_timeout(&mut frame, 0).ok()?;
        Some(press(&mut self.held, &frame[..n]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_press_per_release_and_no_volume_or_microphone() {
        let mut held = 0;
        for data in [&[1, 3][..], &[2, 4, 0x15], &[1], &[]] {
            assert_eq!(press(&mut held, data), None);
        }
        for (bit, direction) in [(4, -1), (8, 0), (16, 1)] {
            assert_eq!(press(&mut held, &[1, bit]), Some(direction));
            assert_eq!(press(&mut held, &[1, bit | 2]), None);
            assert_eq!(press(&mut held, &[1, 0]), None);
        }
        assert_eq!(press(&mut held, &[1, 12]), None);
        assert_eq!(press(&mut held, &[1, 8]), None);
    }
}
