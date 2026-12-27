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
use windows::Win32::System::SystemInformation::GetLocalTime;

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
        let report = if layout.enabled {
            pixels(&self.renderer.render(layout, MONO).mono())?
        } else {
            frame(Some(time()))
        };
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
            let _ = hid::send(&self.device, &frame(None), false);
        }
    }
}

fn pixels(mono: &[u8]) -> Result<[u8; 992], Error> {
    if mono.len() != 160 * 43 {
        return Err(Error::UnexpectedReply);
    }
    let mut packet = frame(None);
    for (row, line) in mono.chunks_exact(160).enumerate() {
        for (x, &p) in line.iter().enumerate() {
            if p >= 128 {
                packet[32 + (row / 8) * 160 + x] |= 1 << (row % 8);
            }
        }
    }
    Ok(packet)
}

fn time() -> (usize, usize) {
    // SAFETY: odczyt czasu systemowego bez wskaźników użytkownika.
    let now = unsafe { GetLocalTime() };
    (now.wHour.into(), now.wMinute.into())
}

fn frame(value: Option<(usize, usize)>) -> [u8; 992] {
    let mut out = [0u8; 992];
    out[0] = 3;
    let Some((hour, minute)) = value else {
        return out;
    };
    let mut block = |left: usize, top: usize, w: usize, h: usize| {
        for x in left..left + w {
            for y in top..top + h {
                out[32 + 160 * (y / 8) + x] |= 1 << (y % 8);
            }
        }
    };
    let digits = [hour / 10, hour % 10, minute / 10, minute % 10];
    let segments = [
        (3, 0, 15, 3),
        (18, 3, 3, 13),
        (18, 19, 3, 13),
        (3, 32, 15, 3),
        (0, 19, 3, 13),
        (0, 3, 3, 13),
        (3, 16, 15, 3),
    ];
    for (x, n) in [17, 46, 93, 122].into_iter().zip(digits) {
        let active = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111][n];
        for (i, (dx, dy, w, h)) in segments.into_iter().enumerate() {
            if active & (1 << i) != 0 {
                block(x + dx, 4 + dy, w, h);
            }
        }
    }
    block(78, 13, 4, 4);
    block(78, 26, 4, 4);
    out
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
        let bytes = frame(Some((23, 59)));
        assert_eq!(bytes[0], 3);
        assert!(bytes[1..32].iter().all(|n| *n == 0));
        assert_eq!(bytes[32 + 20], 0x70);
        assert_eq!(bytes[32 + 160 + 78], 0xe0);
        assert!(bytes[32 + 5 * 160..].iter().all(|n| n & 0xf8 == 0));
        assert!(frame(None)[1..].iter().all(|v| *v == 0));
    }
}
