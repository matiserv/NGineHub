//! Compatibility content used only when no ScreenNGine project owns the
//! display. Drivers supply geometry, cached RGB and output packet formats.
use super::{Display, Layout, Renderer};
use crate::config::Rgb;
use image::{
    ImageFormat, ImageReader, Limits, RgbImage,
    imageops::{self, FilterType},
};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, OnceLock},
};

pub type Minute = (u16, u16);

pub fn minute() -> Option<Minute> {
    crate::telemetry::clock().map(|time| (time.hour, time.minute))
}

impl Renderer {
    /// The session clock and the editor use exactly the same monochrome
    /// output format. Only an enabled project loads widgets or their inputs.
    pub fn mono_or_clock(&mut self, layout: &Layout, display: Display) -> Vec<u8> {
        if layout.enabled {
            self.render(layout, display).mono()
        } else {
            mono_clock(display, minute())
        }
    }
}

type Rect = (u32, u32, u32, u32);

struct Digits {
    canvas: (u32, u32),
    origins: [u32; 4],
    top: u32,
    bars: [Rect; 7],
    colon: [Rect; 2],
}

// Virtual coordinates preserve both original clock faces at native size.
const WIDE: Digits = Digits {
    canvas: (160, 43),
    origins: [17, 46, 93, 122],
    top: 4,
    bars: [
        (3, 0, 15, 3),
        (18, 3, 3, 13),
        (18, 19, 3, 13),
        (3, 32, 15, 3),
        (0, 19, 3, 13),
        (0, 3, 3, 13),
        (3, 16, 15, 3),
    ],
    colon: [(78, 13, 4, 4), (78, 26, 4, 4)],
};

const SQUARE: Digits = Digits {
    canvas: (480, 480),
    origins: [82, 158, 258, 334],
    top: 181,
    bars: [
        (5, 0, 54, 10),
        (54, 6, 10, 52),
        (54, 60, 10, 52),
        (5, 108, 54, 10),
        (0, 60, 10, 52),
        (0, 6, 10, 52),
        (5, 54, 54, 10),
    ],
    colon: [(234, 212, 12, 12), (234, 256, 12, 12)],
};

impl Digits {
    fn draw(&self, size: (u32, u32), time: Option<Minute>, mut put: impl FnMut(u32, u32)) {
        const SEGMENTS: [u8; 10] = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111];
        let Some((hour @ 0..=23, minute @ 0..=59)) = time else {
            return;
        };
        let mut block = |(x, y, w, h): Rect| {
            let xx = |v| v * size.0 / self.canvas.0;
            let yy = |v| v * size.1 / self.canvas.1;
            for row in yy(y)..yy(y + h) {
                for col in xx(x)..xx(x + w) {
                    put(col, row);
                }
            }
        };
        let digits = [hour / 10, hour % 10, minute / 10, minute % 10];
        for (x, digit) in self.origins.into_iter().zip(digits) {
            for (i, (dx, dy, w, h)) in self.bars.into_iter().enumerate() {
                if SEGMENTS[usize::from(digit)] & (1 << i) != 0 {
                    block((x + dx, self.top + dy, w, h));
                }
            }
        }
        for dot in self.colon {
            block(dot);
        }
    }
}

pub fn mono_clock(display: Display, time: Option<Minute>) -> Vec<u8> {
    if !display.valid() {
        return Vec::new();
    }
    let mut pixels = vec![0; (display.width * display.height) as usize];
    WIDE.draw((display.width, display.height), time, |x, y| {
        pixels[(y * display.width + x) as usize] = 255;
    });
    pixels
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Content {
    Rgb,
    Clock,
    Photo,
}

pub struct Background<'a> {
    pub content: Content,
    pub photo: Option<&'a RgbImage>,
    pub brightness: u8,
    pub rotation: u8,
}

struct Pixel {
    x: u32,
    y: u32,
    index: usize,
    weight: u16,
}

/// The angular map depends only on the physical ring, never on a photo,
/// color or device identity. All displays of one geometry can share it.
pub struct Ring {
    side: u32,
    samples: usize,
    inner: f32,
    outer: f32,
    pixels: OnceLock<Vec<Pixel>>,
}

impl Ring {
    pub const fn new(side: u32, samples: usize, inner: f32, outer: f32) -> Self {
        assert!(side > 0 && side <= 2048 && samples > 0 && samples <= 65536);
        Self {
            side,
            samples,
            inner,
            outer,
            pixels: OnceLock::new(),
        }
    }

    fn pixels(&self) -> &[Pixel] {
        self.pixels.get_or_init(|| {
            let mut pixels = Vec::new();
            let center = (self.side as f32 - 1.) * 0.5;
            for y in 0..self.side {
                for x in 0..self.side {
                    let (dx, dy) = (x as f32 - center, center - y as f32);
                    if !(self.inner..self.outer).contains(&dx.hypot(dy)) {
                        continue;
                    }
                    let angle = dx.atan2(dy) / std::f32::consts::TAU;
                    let index = angle.rem_euclid(1.) * self.samples as f32;
                    pixels.push(Pixel {
                        x,
                        y,
                        index: index as usize % self.samples,
                        weight: (256. * index.fract()) as u16,
                    });
                }
            }
            pixels
        })
    }

    pub fn preview(&self, settings: Background<'_>) -> RgbImage {
        let colors: Vec<_> = (0..self.samples)
            .map(|i| {
                let n = (480 * i.min(self.samples - i) / self.samples) as u8;
                Rgb(255 - n, 152, 15 + n)
            })
            .collect();
        self.image(settings, &colors, Some((12, 34)))
    }

    pub fn image(
        &self,
        settings: Background<'_>,
        colors: &[Rgb],
        time: Option<Minute>,
    ) -> RgbImage {
        let blank = || RgbImage::new(self.side, self.side);
        if colors.len() != self.samples || colors.iter().all(|rgb| *rgb == Rgb(0, 0, 0)) {
            return blank();
        }
        let mut image = match settings.content {
            Content::Photo => settings
                .photo
                .filter(|p| p.dimensions() == (self.side, self.side))
                .cloned()
                .unwrap_or_else(blank),
            Content::Clock => {
                let mut image = blank();
                SQUARE.draw(image.dimensions(), time, |x, y| {
                    image.put_pixel(x, y, image::Rgb([235, 244, 255]))
                });
                image
            }
            Content::Rgb => blank(),
        };
        for &Pixel {
            x,
            y,
            index,
            weight,
        } in self.pixels()
        {
            let Rgb(r, g, b) = colors[index];
            let Rgb(rr, gg, bb) = colors[(index + 1) % self.samples];
            let mix = |a: u8, b: u8| {
                ((u16::from(a) * (256 - weight) + u16::from(b) * weight) / 256) as u8
            };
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

    pub fn import(&self, path: &Path) -> Option<Arc<RgbImage>> {
        const MAX_FILE: u64 = 16 * 1024 * 1024;
        let mut bytes = Vec::new();
        let file = File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_FILE {
            return None;
        }
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        if !matches!(
            reader.format(),
            Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Bmp | ImageFormat::Gif)
        ) {
            return None;
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let source = reader.decode().ok()?;
        // Najpierw kadrowanie. Skalowanie całej bardzo cienkiej panoramy
        // do wysokości ekranu mogłoby wymagać kilku gigabajtów.
        let side = source.width().min(source.height());
        if side == 0 {
            return None;
        }
        let square = source.crop_imm(
            (source.width() - side) / 2,
            (source.height() - side) / 2,
            side,
            side,
        );
        Some(Arc::new(
            square
                .resize_exact(self.side, self.side, FilterType::Triangle)
                .into_rgb8(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_time_and_malformed_settings_never_draw_a_false_clock() {
        let display = Display {
            width: 160,
            height: 43,
            round: false,
            mono: true,
        };
        for time in [None, Some((24, 0)), Some((0, 60))] {
            assert!(mono_clock(display, time).iter().all(|p| *p == 0));
        }
        let midnight = mono_clock(display, Some((0, 0)));
        assert_eq!(midnight.len(), 160 * 43);
        assert!(midnight.contains(&255));
        assert_ne!(midnight, mono_clock(display, Some((23, 59))));
    }

    #[test]
    fn ring_and_photo_share_rotation_and_global_brightness() {
        let ring = Ring::new(80, 8, 35., 39.);
        let photo = RgbImage::from_pixel(80, 80, image::Rgb([20, 40, 60]));
        let background = || Background {
            content: Content::Photo,
            photo: Some(&photo),
            brightness: 50,
            rotation: 1,
        };
        let pixels = ring.image(background(), &[Rgb(100, 220, 34); 8], None);
        assert_eq!(pixels.get_pixel(39, 39).0, [10, 20, 30]);
        assert_eq!(pixels.get_pixel(76, 40).0, [50, 110, 17]);
        assert!(
            ring.image(background(), &[], None)
                .as_raw()
                .iter()
                .all(|v| *v == 0)
        );
        assert!(
            ring.image(background(), &[Rgb(0, 0, 0); 8], None)
                .as_raw()
                .iter()
                .all(|v| *v == 0)
        );
    }
}
