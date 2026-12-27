//! Obrazy użytkownika zamieniane na dwa kolory.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use image::{AnimationDecoder, DynamicImage, ImageReader, codecs::gif::GifDecoder, imageops};
use ngine_core::oled::{Area, Tone};

use super::bitmap::Bitmap;

/// GIF może mieć wiele klatek.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    frames: Vec<(Bitmap, Duration)>,
}

impl Picture {
    pub fn load(path: &Path, area: Area, tone: Tone) -> Result<Self> {
        let open = || File::open(path).with_context(|| format!("{}", path.display()));
        let is_gif = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        let mut frames = Vec::new();
        if is_gif {
            // Dłuższa animacja zajęłaby tylko pamięć.
            for frame in GifDecoder::new(BufReader::new(open()?))?
                .into_frames()
                .take(600)
            {
                let frame = frame?;
                let delay = Duration::from(frame.delay()).max(Duration::from_millis(40));
                frames.push((convert(&frame.into_buffer().into(), area, tone), delay));
            }
        } else {
            let image = ImageReader::new(BufReader::new(open()?))
                .with_guessed_format()?
                .decode()?;
            frames.push((convert(&image, area, tone), Duration::MAX));
        }
        anyhow::ensure!(!frames.is_empty(), "obraz jest pusty");
        Ok(Self { frames })
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn at(&self, elapsed: Duration) -> &Bitmap {
        if !self.is_animated() {
            return &self.frames[0].0;
        }
        let total: Duration = self.frames.iter().map(|f| f.1).sum();
        let mut left = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
        for (bitmap, delay) in &self.frames {
            if left < *delay {
                return bitmap;
            }
            left -= *delay;
        }
        &self.frames[0].0
    }
}

/// Jasność każdego piksela obrazu dopasowanego do pola, 0.0–1.0.
fn shades(image: &DynamicImage, (width, height): Area) -> (Vec<f32>, usize, usize) {
    let image = image.to_rgba8();
    let scale = (width as f32 / image.width() as f32).min(height as f32 / image.height() as f32);
    let fit = |side: u32, limit: usize| {
        ((side as f32 * scale).round() as u32).clamp(1, limit.max(1) as u32)
    };
    let (w, h) = (fit(image.width(), width), fit(image.height(), height));
    let filter = if scale >= 1.0 {
        imageops::FilterType::Nearest
    } else {
        imageops::FilterType::Triangle
    };
    let light = imageops::resize(&image, w, h, filter)
        .pixels()
        .map(|p| {
            let [r, g, b, a] = p.0.map(|c| c as f32 / 255.0);
            (0.299 * r + 0.587 * g + 0.114 * b) * a
        })
        .collect();
    (light, w as usize, h as usize)
}

pub fn convert(image: &DynamicImage, area: Area, tone: Tone) -> Bitmap {
    let (mut light, w, h) = shades(image, area);
    let (left, top) = ((area.0 - w) / 2, (area.1 - h) / 2);
    let mut out = Bitmap::new(area.0, area.1);
    let source = light.clone();
    let near = |x: usize, y: usize| source[y.min(h - 1) * w + x.min(w - 1)];
    for y in 0..h {
        for x in 0..w {
            let on = match tone {
                Tone::Dither => {
                    let value = light[y * w + x];
                    let on = value >= 0.5;
                    let error = value - on as u8 as f32;
                    // Floyd–Steinberg: błąd przechodzi na sąsiadów.
                    for (dx, dy, share) in [(1, 0, 7.0), (-1, 1, 3.0), (0, 1, 5.0), (1, 1, 1.0)] {
                        let (nx, ny) = (x as i32 + dx, y + dy);
                        if nx >= 0 && (nx as usize) < w && ny < h {
                            light[ny * w + nx as usize] += error * share / 16.0;
                        }
                    }
                    on
                }
                Tone::Sharp => near(x, y) >= 0.5,
                Tone::Edges => {
                    let across = near(x + 1, y) - near(x, y);
                    let down = near(x, y + 1) - near(x, y);
                    across.hypot(down) > 0.18
                }
            };
            out.set(left + x, top + y, on);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(v: u8) -> DynamicImage {
        image::RgbaImage::from_pixel(256, 80, image::Rgba([v, v, v, 255])).into()
    }

    #[test]
    fn tones_treat_brightness_differently() {
        let area = (128, 40);
        let lit = |v, tone| convert(&solid(v), area, tone).lit();
        assert_eq!((lit(0, Tone::Dither), lit(255, Tone::Dither)), (0, 5120));
        assert!((lit(128, Tone::Dither) as f32 / 5120.0 - 0.5).abs() < 0.03);
        assert_eq!((lit(100, Tone::Sharp), lit(200, Tone::Sharp)), (0, 5120));
        assert_eq!(lit(200, Tone::Edges), 0);
    }

    #[test]
    fn any_shape_fits_any_field() {
        for (w, h) in [(1, 500), (500, 1), (33, 77), (1, 1)] {
            let image = image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4]));
            for area in [(128, 64), (7, 3), (1, 1)] {
                let out = convert(&image.clone().into(), area, Tone::Sharp);
                assert_eq!((out.width(), out.height()), area);
                assert!(out.lit() > 0);
            }
        }
    }
}
