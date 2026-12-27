//! Czarno-biały obraz i kształty rysowane na nim.

use std::convert::Infallible;

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use ngine_core::oled::Area;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    width: usize,
    bits: Vec<bool>,
}

impl Bitmap {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width: width.max(1),
            bits: vec![false; width.max(1) * height],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.bits.len() / self.width
    }

    pub fn get(&self, x: usize, y: usize) -> bool {
        x < self.width && self.bits.get(y * self.width + x) == Some(&true)
    }

    pub fn set(&mut self, x: usize, y: usize, on: bool) {
        if x < self.width
            && let Some(bit) = self.bits.get_mut(y * self.width + x)
        {
            *bit = on;
        }
    }

    /// Punkt poza obrazem po prostu znika.
    pub fn plot(&mut self, x: i32, y: i32, on: bool) {
        if x >= 0 && y >= 0 {
            self.set(x as usize, y as usize, on);
        }
    }

    pub fn lit(&self) -> usize {
        self.bits.iter().filter(|bit| **bit).count()
    }

    /// Wiersze od góry, najstarszy bit z lewej. Tak rysują gry przez GameSense.
    pub fn from_rows((width, height): Area, bytes: impl Iterator<Item = u8>) -> Self {
        let mut bitmap = Self::new(width, height);
        for (n, byte) in bytes.take(width * height / 8).enumerate() {
            for bit in 0..8 {
                bitmap.bits[n * 8 + bit] = byte & (0x80 >> bit) != 0;
            }
        }
        bitmap
    }

    pub fn fill(&mut self, x: i32, y: i32, width: i32, height: i32, on: bool) {
        for row in y..y + height {
            for column in x..x + width {
                self.plot(column, row, on);
            }
        }
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let x = (from.0 + dx * t).round() as i32;
            let y = (from.1 + dy * t).round() as i32;
            self.plot(x, y, true);
        }
    }

    pub fn frame(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.fill(x, y, width, 1, true);
        self.fill(x, y + height - 1, width, 1, true);
        self.fill(x, y, 1, height, true);
        self.fill(x + width - 1, y, 1, height, true);
    }

    pub fn bar(&mut self, x: i32, y: i32, width: i32, height: i32, value: f32) {
        // Na cienkim pasku ramka nie zostawiłaby miejsca na wypełnienie.
        if height < 6 {
            let filled = (width as f32 * value.clamp(0.0, 1.0)).round() as i32;
            self.fill(x, y + height - 1, width, 1, true);
            self.fill(x, y, filled, height, true);
            return;
        }
        self.frame(x, y, width, height);
        let inner = ((width - 4) as f32 * value.clamp(0.0, 1.0)).round() as i32;
        self.fill(x + 2, y + 2, inner, height - 4, true);
    }

    /// Nakłada mniejszy obraz. Czarne piksele są przezroczyste.
    pub fn stamp(&mut self, from: &Bitmap, x: i32, y: i32, invert: bool) {
        for sy in 0..from.height() {
            for sx in 0..from.width {
                let on = from.get(sx, sy);
                if invert {
                    self.plot(x + sx as i32, y + sy as i32, !on);
                } else if on {
                    self.plot(x + sx as i32, y + sy as i32, true);
                }
            }
        }
    }

    pub fn invert(&mut self) {
        self.bits.iter_mut().for_each(|bit| *bit = !*bit);
    }

    /// Przesuwa cały obraz. Odsłonięta krawędź jest czarna.
    pub fn shifted(&self, dx: i32, dy: i32) -> Self {
        let mut out = Self::new(self.width, self.height());
        out.stamp(self, dx, dy, false);
        out
    }
}

impl OriginDimensions for Bitmap {
    fn size(&self) -> Size {
        Size::new(self.width as u32, self.height() as u32)
    }
}

impl DrawTarget for Bitmap {
    type Color = BinaryColor;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Infallible>
    where
        I: IntoIterator<Item = Pixel<BinaryColor>>,
    {
        for Pixel(at, color) in pixels {
            self.plot(at.x, at.y, color.is_on());
        }
        Ok(())
    }
}
