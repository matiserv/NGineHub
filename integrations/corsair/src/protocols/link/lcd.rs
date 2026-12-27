//! USB 1B1C:0C4E i 1B1C:0C43. Nie wiążemy ekranu z pierwszą znalezioną pompą.
//! Numer raportu 2 należy do obrazu. Raport 3 przywraca ekran sprzętowy.

use super::{Debt, Error, Frame, Lease, Output, Port, REFRESH, Shape, UsbInstance, rival};
use crate::protocols::HidPort;
use image::{RgbImage, codecs::jpeg::JpegEncoder, imageops};
use ngine_core::screen::{self, workers};
use ngine_core::{config::Rgb, hid, lights::Spot};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;

mod settings;
pub(super) use settings::{Content, Settings};

const SIZE: u32 = 480;
const SAMPLES: usize = 24;
const ROOM: usize = 1023;
const PART: usize = ROOM - 7;
const MAX_FRAME: usize = 256 * PART;
const DISPLAY: screen::Display = screen::Display {
    width: SIZE,
    height: SIZE,
    round: true,
    mono: false,
};
const TICK: Duration = Duration::from_millis(100);
static SCREENS: workers::Service = workers::Service::new();

pub fn register_screen(usb: &UsbInstance, name: &str) {
    if usb.vid == super::CORSAIR && super::is_lcd(usb.pid) {
        SCREENS.register(usb, name, DISPLAY);
    }
}

pub fn screens_start() {
    SCREENS.start(
        "LINK LCD",
        |usb| {
            if rival() {
                return Err(Error::Unavailable);
            }
            let lease = Lease::claim(&usb.id)?;
            Ok(Box::new(open(usb, lease)?))
        },
        |_| false,
    );
}

pub fn screens_stop() {
    SCREENS.stop();
}

pub(super) fn shape() -> Shape {
    Shape::zones((0..SAMPLES).map(|i| {
        let angle = std::f32::consts::TAU * i as f32 / SAMPLES as f32;
        Spot::new(0.5 + 0.46 * angle.sin(), 0.5 - 0.46 * angle.cos())
    }))
}

pub(super) fn open(usb: &UsbInstance, lease: Lease) -> Result<Screen<HidPort>, Error> {
    let matches = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
    let mut matching = matches
        .iter()
        .filter(|info| info.usage_page() >= 0xff00 && matches!(info.interface_number(), -1 | 0));
    let info = matching.next().ok_or(Error::Unavailable)?;
    if matching.next().is_some() {
        return Err(Error::Ambiguous);
    }
    let port = super::open(usb, (info.usage_page(), Some(info.usage())), None)?;
    Screen::new(port, lease, rival)
}

pub(super) struct Screen<P: Port> {
    port: P,
    _lease: Lease,
    debt: Debt,
    rival: fn() -> bool,
    revision: usize,
    sent: Option<Instant>,
    minute: Option<(u16, u16)>,
    renderer: screen::Renderer,
    custom: bool,
    checked: std::cell::Cell<Option<Instant>>,
    last_pixels: Option<RgbImage>,
}

impl<P: Port> Screen<P> {
    fn new(port: P, lease: Lease, rival: fn() -> bool) -> Result<Self, Error> {
        if port.room() != ROOM {
            return Err(Error::OtherModel);
        }
        Ok(Self {
            port,
            debt: Debt(lease.0.clone()),
            _lease: lease,
            rival,
            revision: 0,
            sent: None,
            minute: None,
            renderer: screen::Renderer::default(),
            custom: false,
            checked: std::cell::Cell::new(None),
            last_pixels: None,
        })
    }

    fn transmit(&mut self, jpeg: &[u8]) -> Result<(), Error> {
        if jpeg.is_empty() || jpeg.len() > MAX_FRAME {
            return Err(Error::LightingUnavailable);
        }
        let count = jpeg.len().div_ceil(PART);
        self.debt.owe();
        for (index, chunk) in jpeg.chunks(PART).enumerate() {
            if (self.rival)() {
                self.debt.settle();
                return Err(Error::Unavailable);
            }
            let mut data = [0; ROOM];
            let [lo, hi] = (chunk.len() as u16).to_le_bytes();
            let last = u8::from(index + 1 == count);
            data[..7].copy_from_slice(&[5, 1, last, index as u8, 0, lo, hi]);
            data[7..7 + chunk.len()].copy_from_slice(chunk);
            self.port.send(2, &data)?;
        }
        Ok(())
    }
}

// Ta sama blokada Lease obejmuje niezależną sesję ekranu i wyjście RGB.
// Jeśli RGB już trzyma uchwyt, samo renderuje widżety w pierwszej kolejności.
impl<P: Port> workers::Output for Screen<P> {
    fn draw(&mut self, layout: &screen::Layout) -> Result<(), Error> {
        if (self.rival)() {
            return Err(Error::Unavailable);
        }
        if self.custom && self.sent.is_some_and(|at| at.elapsed() < TICK) {
            return Ok(());
        }
        let pixels = self.renderer.render(layout, DISPLAY);
        let image = RgbImage::from_raw(SIZE, SIZE, pixels.rgb).ok_or(Error::LightingUnavailable)?;
        self.custom = true;
        if self.last_pixels.as_ref() == Some(&image)
            && self.sent.is_some_and(|at| at.elapsed() < REFRESH)
        {
            return Ok(());
        }
        self.transmit(&encode(&image)?)?;
        self.sent = Some(Instant::now());
        self.last_pixels = Some(image);
        self.minute = None;
        Ok(())
    }
}

impl<P: Port> Output for Screen<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.checked.set(Some(Instant::now()));
        let layout = screen::load(&self.debt.0);
        if layout.enabled {
            return workers::Output::draw(self, &layout);
        }
        if self.custom {
            self.custom = false;
            self.renderer = screen::Renderer::default();
            self.last_pixels = None;
        }
        let settings = Settings::get(&self.debt.0);
        let time = now();
        let image = render(&settings, &frame.zones, time);
        if self.last_pixels.as_ref() == Some(&image)
            && self.sent.is_some_and(|at| at.elapsed() < REFRESH)
        {
            self.minute = (settings.content == Content::Clock).then_some(time);
            self.revision = settings.revision;
            return Ok(());
        }
        let jpeg = encode(&image)?;
        if let Err(error) = self.transmit(&jpeg) {
            let _ = self.release();
            return Err(error);
        }
        self.minute = (settings.content == Content::Clock).then_some(time);
        self.sent = Some(Instant::now());
        self.last_pixels = Some(image);
        self.revision = settings.revision;
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.debt.is_owed() {
            if !(self.rival)() {
                // Obydwie próby, nawet po błędzie pierwszej. Nie zmieniamy
                // sprzętowej jasności ani orientacji ekranu.
                let first = self.port.send_feature(3, &[0x1e, 1, 1]);
                first.and(self.port.send_feature(3, &[0x1d, 0, 1]))?;
            }
            self.debt.settle();
        }
        self.sent = None;
        self.minute = None;
        self.last_pixels = None;
        self.custom = false;
        self.checked.set(None);
        Ok(())
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.checked.get().map(|at| {
            at + if self.custom {
                TICK
            } else {
                Duration::from_secs(1)
            }
        })
    }

    fn refresh(&self) -> bool {
        let due = self.refresh_at().is_some_and(|at| at <= Instant::now());
        if due {
            self.checked.set(Some(Instant::now()));
        }
        self.sent.is_some_and(|at| {
            at.elapsed() >= REFRESH
                || due && (self.custom || screen::load(&self.debt.0).enabled)
                || self.minute.is_some_and(|minute| minute != now())
                || !self.custom && self.revision != Settings::get(&self.debt.0).revision
        })
    }

    fn pause(&self) -> Duration {
        Duration::from_millis(50)
    }
}

impl<P: Port> Drop for Screen<P> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

fn now() -> (u16, u16) {
    // SAFETY: wywołanie bez argumentów zwraca SYSTEMTIME przez wartość.
    let time = unsafe { GetLocalTime() };
    (time.wHour, time.wMinute)
}

fn encode(pixels: &RgbImage) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    for quality in [86, 68, 45] {
        data.clear();
        JpegEncoder::new_with_quality(&mut data, quality)
            .encode_image(pixels)
            .map_err(|_| Error::LightingUnavailable)?;
        if data.len() <= MAX_FRAME {
            return Ok(data);
        }
    }
    Err(Error::LightingUnavailable)
}

// Indeks kątowy z ułamkiem do interpolacji pomiędzy próbkami RGB.
fn ring() -> &'static [(u32, u32, usize, u16)] {
    use std::sync::OnceLock;
    type Pixel = (u32, u32, usize, u16);
    static RING: OnceLock<Vec<Pixel>> = OnceLock::new();
    RING.get_or_init(|| {
        let mut pixels = Vec::new();
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (dx, dy) = (x as f32 - 239.5, 239.5 - y as f32);
                if !(214.0..236.0).contains(&dx.hypot(dy)) {
                    continue;
                }
                let angle = dx.atan2(dy) / std::f32::consts::TAU;
                let index = angle.rem_euclid(1.) * SAMPLES as f32;
                pixels.push((
                    x,
                    y,
                    index as usize % SAMPLES,
                    (256. * index.fract()) as u16,
                ));
            }
        }
        pixels
    })
}

pub(super) fn render(settings: &Settings, colors: &[Rgb], time: (u16, u16)) -> RgbImage {
    if colors.len() != SAMPLES || colors.iter().all(|rgb| *rgb == Rgb(0, 0, 0)) {
        return RgbImage::new(SIZE, SIZE);
    }
    let blank = || RgbImage::new(SIZE, SIZE);
    let mut image = match settings.content {
        Content::Photo => settings.photo.as_deref().cloned().unwrap_or_else(blank),
        Content::Clock => {
            let mut image = blank();
            clock(&mut image, time);
            image
        }
        Content::Rgb => blank(),
    };
    for &(x, y, index, weight) in ring() {
        let Rgb(r, g, b) = colors[index];
        let Rgb(rr, gg, bb) = colors[(index + 1) % SAMPLES];
        let mix =
            |a: u8, b: u8| ((u16::from(a) * (256 - weight) + u16::from(b) * weight) / 256) as u8;
        image.put_pixel(x, y, image::Rgb([mix(r, rr), mix(g, gg), mix(b, bb)]));
    }
    if settings.brightness < 100 {
        for value in image.as_mut() {
            *value = (u16::from(*value) * u16::from(settings.brightness) / 100) as u8;
        }
    }
    match settings.rotation {
        1 => imageops::rotate90(&image),
        2 => imageops::rotate180(&image),
        3 => imageops::rotate270(&image),
        _ => image,
    }
}

fn clock(image: &mut RgbImage, (hour, minute): (u16, u16)) {
    const DIGITS: [u8; 10] = [0x3f, 6, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 7, 0x7f, 0x6f];
    let mut rect = |x, y, w, h| {
        for row in y..y + h {
            for col in x..x + w {
                image.put_pixel(col, row, image::Rgb([235, 244, 255]));
            }
        }
    };
    let values = [hour / 10, hour % 10, minute / 10, minute % 10];
    for (x, digit) in [82, 158, 258, 334].into_iter().zip(values) {
        for (n, (dx, dy, w, h)) in [
            (5, 0, 54, 10),
            (54, 6, 10, 52),
            (54, 60, 10, 52),
            (5, 108, 54, 10),
            (0, 60, 10, 52),
            (0, 6, 10, 52),
            (5, 54, 54, 10),
        ]
        .into_iter()
        .enumerate()
        {
            if DIGITS[usize::from(digit)] & (1 << n) != 0 {
                rect(x + dx, 181 + dy, w, h);
            }
        }
    }
    rect(234, 212, 12, 12);
    rect(234, 256, 12, 12);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::link::tests::Fake;

    fn new(port: Fake, rival: fn() -> bool) -> Screen<Fake> {
        Screen::new(port, Lease::claim(&Debt::fresh().0).unwrap(), rival).unwrap()
    }

    fn port() -> Fake {
        Fake {
            room: ROOM,
            ..Default::default()
        }
    }

    #[test]
    fn editor_takes_priority_skips_unchanged_pixels_then_restores_the_original() {
        let fake = port();
        let mut screen = new(fake.clone(), || false);
        let saved = screen::Layout {
            enabled: true,
            background: [5, 110, 15],
            widgets: Vec::new(),
            ..Default::default()
        };
        let sdk = screen::Layout {
            background: [80, 30, 40],
            ..saved.clone()
        };
        workers::Output::draw(&mut screen, &saved).unwrap();
        let initial = fake.sent.borrow().clone();
        assert!(!initial.is_empty());
        screen.sent = Some(Instant::now() - Duration::from_secs(1));
        workers::Output::draw(&mut screen, &saved).unwrap();
        assert_eq!(*fake.sent.borrow(), initial);
        workers::Output::draw(&mut screen, &sdk).unwrap();
        assert!(fake.sent.borrow().len() > initial.len());
        fake.sent.borrow_mut().clear();
        screen.sent = Some(Instant::now() - Duration::from_secs(1));
        workers::Output::draw(&mut screen, &saved).unwrap();
        assert_eq!(*fake.sent.borrow(), initial);
        screen.release().unwrap();
        assert!(screen.last_pixels.is_none());
    }

    #[test]
    fn packets_mark_the_actual_last_chunk_and_restore_once() {
        let fake = port();
        let mut screen = new(fake.clone(), || false);
        assert!(screen.transmit(&[]).is_err());
        assert!(screen.transmit(&vec![1; MAX_FRAME + 1]).is_err());
        assert!(fake.sent.borrow().is_empty());
        screen.transmit(&vec![9; PART * 2]).unwrap();
        screen.transmit(&vec![7; PART + 1]).unwrap();
        screen.release().unwrap();
        drop(screen);
        let reports = fake.sent.borrow();
        assert_eq!(reports.len(), 4);
        assert!(reports.iter().all(|report| report.len() == 1024));
        assert_eq!(&reports[0][..8], &[2, 5, 1, 0, 0, 0, 0xf8, 3]);
        assert_eq!(&reports[1][..8], &[2, 5, 1, 1, 1, 0, 0xf8, 3]);
        assert_eq!(&reports[3][..9], &[2, 5, 1, 1, 1, 0, 1, 0, 7]);
        assert!(reports[3][9..].iter().all(|n| *n == 0));
        assert_eq!(*fake.features.borrow(), [[3, 0x1e, 1, 1], [3, 0x1d, 0, 1]]);
    }

    #[test]
    fn lcd_stays_idle_for_other_programs_and_wrong_collections() {
        let fake = port();
        let mut screen = new(fake.clone(), || true);
        assert!(screen.transmit(&[1, 2, 3]).is_err());
        drop(screen);
        assert!(fake.sent.borrow().is_empty());
        assert!(fake.features.borrow().is_empty());
        assert!(
            Screen::new(
                Fake::default(),
                Lease::claim(&Debt::fresh().0).unwrap(),
                || false
            )
            .is_err()
        );
    }

    #[test]
    fn jpeg_decodes_to_480_square_and_dark_frame_is_black() {
        let fake = port();
        let mut screen = new(fake.clone(), || false);
        let frame = Frame {
            keys: vec![],
            zones: vec![Rgb(70, 80, 254); 24],
        };
        screen.send(&frame).unwrap();
        let reports = fake.sent.borrow();
        let mut jpeg = Vec::new();
        for (index, packet) in reports.iter().enumerate() {
            let size = usize::from(u16::from_le_bytes([packet[6], packet[7]]));
            assert_eq!(usize::from(packet[4]), index);
            jpeg.extend_from_slice(&packet[8..8 + size]);
        }
        let image = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (480, 480));
        assert!(image.get_pixel(240, 15).0[2] > 245);
        let settings = Settings {
            content: Content::Clock,
            brightness: 50,
            rotation: 1,
            ..Default::default()
        };
        let clock = render(&settings, &frame.zones, (11, 55));
        assert_eq!(clock.get_pixel(479 - 214, 235).0, [117, 122, 127]);
        let dark = render(&settings, &[Rgb(0, 0, 0); 24], (23, 59));
        assert!(dark.as_raw().iter().all(|byte| *byte == 0));
    }
}
