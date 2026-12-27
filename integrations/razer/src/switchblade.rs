//! Switchblade MCU, osobny interfejs USB 3. Protokół i odniesienia w docs/razer-coverage.md.
use ngine_core::adapters::UsbInstance;
#[cfg(any(test, windows))]
use ngine_core::screen::Display;
#[cfg(windows)]
mod port;
#[cfg(windows)]
pub(crate) use port::retain_connected;

pub fn supports(pid: u16) -> bool {
    matches!(pid, 0x0114 | 0x0116)
}
#[cfg(windows)]
static SCREENS: ngine_core::screen::workers::Service = ngine_core::screen::workers::Service::new();

pub fn screens_start() {
    #[cfg(windows)]
    SCREENS.start("Switchblade", port::open, |_| false);
}
pub fn screens_stop() {
    #[cfg(windows)]
    SCREENS.stop();
}

pub fn register(usb: &UsbInstance, name: &str) {
    #[cfg(not(windows))]
    let _ = (usb, name);
    #[cfg(windows)]
    if supports(usb.pid) && usb.vid == 0x1532 && !usb.id.is_empty() {
        for n in 0..=10 {
            let slot = UsbInstance {
                id: format!("switchblade:{n}:{}", usb.id),
                ..usb.clone()
            };
            let label = if n == 0 {
                "LCD".into()
            } else {
                format!("LCD {n}")
            };
            SCREENS.register_for(
                &slot,
                &usb.id,
                &format!("Razer {name} · {label}"),
                Target::new(n).unwrap().display,
            );
        }
    }
}

#[cfg(any(test, windows))]
struct Target {
    display: Display,
    pipe: u8,
    header: [u8; 12],
}
#[cfg(any(test, windows))]
impl Target {
    fn new(index: u8) -> Option<Self> {
        let (width, height, pipe, x, y, right, bottom): (u32, u32, u8, u16, u16, u16, u16) =
            match index {
                0 => (800, 480, 1, 0, 0, 799, 479),
                1..=10 => {
                    let x = [9, 178, 346, 515, 683][usize::from(index - 1) % 5];
                    let y = if index <= 5 { 318 } else { 151 };
                    (115, 115, 2, x, y, x + 115, y + 115)
                }
                _ => return None,
            };
        let mut header = [0; 12];
        let mut sum = 0;
        for (pair, v) in header
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip([1, x, y, right, bottom])
        {
            pair.copy_from_slice(&v.to_be_bytes());
            sum ^= v;
        }
        header[10..].copy_from_slice(&sum.to_be_bytes());
        Some(Self {
            display: Display {
                width,
                height,
                mono: false,
                round: false,
            },
            pipe,
            header,
        })
    }
    fn encode(&self, rgb: &[u8]) -> Option<Vec<u8>> {
        let n = (self.display.width * self.display.height) as usize;
        if rgb.len() != n * 3 {
            return None;
        }
        let mut out = Vec::with_capacity(n * 2);
        for px in rgb.as_chunks::<3>().0 {
            let high = px[0] & 248 | px[1] >> 5;
            let low = (px[1] & 28) << 3 | px[2] >> 3;
            out.extend([low, high]);
        }
        Some(out)
    }
    fn send(&self, pixels: &[u8], mut write: impl FnMut(u8, &[u8]) -> Option<usize>) -> bool {
        pixels.len() == (self.display.width * self.display.height * 2) as usize
            && write(self.pipe, &self.header) == Some(12)
            && write(self.pipe, pixels) == Some(pixels.len())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_surfaces_and_rgb565() {
        let mut seen = std::collections::BTreeSet::new();
        for n in 0..=10 {
            let target = Target::new(n).unwrap();
            assert!(target.display.valid());
            assert!(seen.insert(target.header));
            assert_eq!(
                target
                    .header
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_be_bytes([p[0], p[1]]))
                    .fold(0, |a, b| a ^ b),
                0
            );
            let pixels = if n == 0 { 800 * 480 } else { 115 * 115 };
            let rgb = [255, 0, 0, 0, 255, 0, 0, 0, 255].repeat(pixels / 3 + 1);
            let encoded = target.encode(&rgb[..pixels * 3]).unwrap();
            assert_eq!(&encoded[..6], &[0, 248, 224, 7, 31, 0]);
            assert_eq!(encoded.len(), pixels * 2);
            let mut writes = 0;
            assert!(!target.send(&encoded, |ep, _| {
                writes += 1;
                assert_eq!(ep, if n == 0 { 1 } else { 2 });
                Some(8)
            }));
            assert_eq!(writes, 1);
        }
        assert!(Target::new(11).is_none());
    }
}
