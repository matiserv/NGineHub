//! One owner for both the session clock and the ScreenNGine editor.
use super::{Board, Error, Mutex, Product, VENDOR, conflict, g19, hid};
use ngine_core::{
    adapters::UsbInstance,
    screen::{
        Display, Layout, Renderer,
        workers::{Output, Service},
    },
};
use std::collections::BTreeSet;

const MONO: Display = Display {
    width: 160,
    height: 43,
    round: false,
    mono: true,
};
static SERVICE: Service = Service::new();
static CLOCKS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

pub fn register_screen(usb: &UsbInstance) {
    if usb.vid != VENDOR {
        return;
    }
    let Some(product) = Product::find(usb.pid) else {
        return;
    };
    if usb.pid == g19::PID {
        SERVICE.register(usb, product.name, g19::DISPLAY);
    } else if Board::new(usb.pid, usb.id.clone()).is_some_and(|b| b.screen()) {
        SERVICE.register(usb, product.name, MONO);
    }
}

pub fn screens_start() {
    SERVICE.start("Logitech LCD", open, |usb| running(&usb.id));
}
pub fn screens_stop() {
    SERVICE.stop();
    CLOCKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub(super) fn running(id: &str) -> bool {
    CLOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(id)
}

pub(super) fn set(board: &Board, on: bool) -> Result<(), Error> {
    if on {
        let _device = board.open('o', 3)?;
        let usb = UsbInstance {
            vid: VENDOR,
            pid: board.pid,
            id: board.id.clone(),
        };
        register_screen(&usb);
        screens_start();
        CLOCKS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(board.id.clone());
    } else {
        CLOCKS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&board.id);
    }
    ngine_core::lights::watch::changed();
    Ok(())
}

pub(super) fn blocked() -> bool {
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_none_or(|(time, _)| time.elapsed() >= Duration::from_millis(500)) {
        *last = Some((Instant::now(), conflict()));
    }
    ngine_core::openrgb::external_active() || last.is_some_and(|(_, busy)| busy)
}

fn open(usb: &UsbInstance) -> Result<Box<dyn Output>, Error> {
    if blocked() {
        return Err(Error::Unavailable);
    }
    if usb.pid == g19::PID {
        return Ok(Box::new(g19::Screen::open(&usb.id)?));
    }
    let board = Board::new(usb.pid, usb.id.clone())
        .filter(Board::screen)
        .ok_or(Error::OtherModel)?;
    Ok(Box::new(Mono {
        device: board.open('o', 3)?,
        renderer: Renderer::default(),
        last: None,
    }))
}

struct Mono {
    device: hid::HidDevice,
    renderer: Renderer,
    last: Option<[u8; 992]>,
}
impl Output for Mono {
    fn draw(&mut self, layout: &Layout) -> Result<(), Error> {
        if blocked() {
            self.last = None;
            return Err(Error::Unavailable);
        }
        let report = pixels(&self.renderer.mono_or_clock(layout, MONO))?;
        if self.last.as_ref() != Some(&report) {
            hid::send(&self.device, &report, false).map_err(|_| Error::Unavailable)?;
            self.last = Some(report);
        }
        Ok(())
    }
}
impl Drop for Mono {
    fn drop(&mut self) {
        if self.last.is_some() && !blocked() {
            let _ = hid::send(&self.device, &empty_report(), false);
        }
    }
}

fn pixels(mono: &[u8]) -> Result<[u8; 992], Error> {
    if mono.len() != 160 * 43 {
        return Err(Error::UnexpectedReply);
    }
    let mut packet = empty_report();
    for (row, line) in mono.as_chunks::<160>().0.iter().enumerate() {
        for (x, &p) in line.iter().enumerate() {
            if p >= 128 {
                packet[32 + (row / 8) * 160 + x] |= 1 << (row % 8);
            }
        }
    }
    Ok(packet)
}

fn empty_report() -> [u8; 992] {
    let mut report = [0u8; 992];
    report[0] = 3;
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_pixels_land_in_the_previous_report_format() {
        let mut data = vec![0; 160 * 43];
        data[0] = 255;
        data[159 + 42 * 160] = 255;
        let packet = pixels(&data).unwrap();
        assert_eq!((packet[0], packet[32], packet[991]), (3, 1, 4));
        assert!(pixels(&data[1..]).is_err());
    }
    #[test]
    fn lcd_has_a_32_byte_header_and_six_vertical_pages() {
        let bytes = pixels(&ngine_core::screen::fallback::mono_clock(
            MONO,
            Some((23, 59)),
        ))
        .unwrap();
        assert_eq!(bytes[0], 3);
        assert!(bytes[1..32].iter().all(|n| *n == 0));
        assert_eq!(bytes[32 + 20], 0x70);
        assert_eq!(bytes[32 + 160 + 78], 0xe0);
        assert!(bytes[32 + 5 * 160..].iter().all(|n| n & 0xf8 == 0));
        assert!(empty_report()[1..].iter().all(|v| *v == 0));
    }
}
