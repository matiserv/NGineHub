//! Napisy: pisma bitmapowe do małych i pisma z Windows do dużych.

use std::collections::HashMap;
use std::path::PathBuf;

use embedded_graphics::mono_font::{MonoFont, MonoTextStyle, iso_8859_2 as fonts};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Baseline, Text};
use ngine_core::oled::Font;

use crate::bitmap::Bitmap;

#[derive(Default)]
pub struct Fonts {
    /// `None`: pisma nie ma na tym komputerze.
    loaded: HashMap<Font, Option<fontdue::Font>>,
}

fn file(font: Font) -> &'static str {
    match font {
        Font::Segoe => "segoeuib.ttf",
        Font::Bahnschrift => "bahnschrift.ttf",
        Font::Consolas => "consolab.ttf",
        Font::Impact => "impact.ttf",
        Font::Pixel | Font::PixelBold => "",
    }
}

fn pixel_font(size: u8, bold: bool) -> &'static MonoFont<'static> {
    match (size, bold) {
        (0..=8, _) => &fonts::FONT_5X8,
        (9..=11, _) => &fonts::FONT_6X10,
        (12..=14, false) => &fonts::FONT_7X13,
        (12..=14, true) => &fonts::FONT_7X13_BOLD,
        (15..=17, true) => &fonts::FONT_9X15_BOLD,
        (15..=17, false) => &fonts::FONT_9X15,
        (18..=19, true) => &fonts::FONT_9X18_BOLD,
        (18..=19, false) => &fonts::FONT_9X18,
        _ => &fonts::FONT_10X20,
    }
}

impl Fonts {
    /// Rysuje napis na obrazie przyciętym do samych liter.
    pub fn render(&mut self, text: &str, font: Font, size: u8) -> Bitmap {
        let size = size.clamp(6, 64);
        let text = &plain(text);
        let pixel = matches!(font, Font::Pixel | Font::PixelBold);
        // Pismo bitmapowe zna tylko litery środkowej Europy. Tytuł po
        // japońsku czy rosyjsku rysuje Segoe UI, o ile zna te znaki.
        let font = if pixel && !text.chars().all(in_pixel_font) {
            Font::Segoe
        } else {
            font
        };
        if !matches!(font, Font::Pixel | Font::PixelBold)
            && let Some(font) = self.load(font)
        {
            return outline(font, text, size as f32);
        }
        pixels(text, size, font == Font::PixelBold)
    }

    fn load(&mut self, font: Font) -> Option<&fontdue::Font> {
        self.loaded
            .entry(font)
            .or_insert_with(|| {
                let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into());
                let path = PathBuf::from(windows).join("Fonts").join(file(font));
                let bytes = std::fs::read(path).ok()?;
                fontdue::Font::from_bytes(bytes, Default::default()).ok()
            })
            .as_ref()
    }
}

/// Znaki typograficzne zamienia na zwykłe, a niewidoczne usuwa.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for letter in text.chars() {
        match letter {
            '„' | '”' | '“' | '«' | '»' => out.push('"'),
            '’' | '‘' | '‚' | '`' => out.push('\''),
            '—' | '−' | '‐' | '‑' => out.push('–'),
            '…' => out.push_str("..."),
            '•' | '·' => out.push('*'),
            '\u{a0}' | '\u{2009}' | '\u{202f}' | '\t' => out.push(' '),
            '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn in_pixel_font(letter: char) -> bool {
    let mapping = fonts::FONT_6X10.glyph_mapping;
    letter == '?' || is_drawn(letter) || mapping.index(letter) != mapping.index('?')
}

/// Mały napis bez wczytywania pism z Windows.
pub fn caption(text: &str, bold: bool) -> Bitmap {
    pixels(&plain(text), if bold { 13 } else { 10 }, bold)
}

fn pixels(text: &str, size: u8, bold: bool) -> Bitmap {
    // Większe pismo to powiększone całkowitą liczbę razy, więc zostaje ostre.
    let scale = (size as usize / 20).max(1);
    let font = pixel_font(size / scale as u8, bold);
    let cell = font.character_size;
    let width = text.chars().count() * (cell.width + font.character_spacing) as usize;
    let mut small = Bitmap::new(width, cell.height as usize);
    let style = MonoTextStyle::new(font, BinaryColor::On);
    // Tych znaków nie ma w pismach bitmapowych, więc rysujemy je sami.
    let plain: String = text
        .chars()
        .map(|c| if is_drawn(c) { ' ' } else { c })
        .collect();
    let _ = Text::with_baseline(&plain, Point::zero(), style, Baseline::Top).draw(&mut small);
    for (n, letter) in text.chars().enumerate().filter(|(_, c)| is_drawn(*c)) {
        let left = n as i32 * (cell.width + font.character_spacing) as i32;
        draw_sign(&mut small, letter, left, cell.height as i32);
    }
    if scale == 1 {
        return small;
    }
    let mut out = Bitmap::new(width * scale, cell.height as usize * scale);
    for y in 0..small.height() {
        for x in 0..small.width() {
            if small.get(x, y) {
                let side = scale as i32;
                out.fill(x as i32 * side, y as i32 * side, side, side, true);
            }
        }
    }
    out
}

fn is_drawn(letter: char) -> bool {
    matches!(letter, '↑' | '↓' | '–')
}

fn draw_sign(out: &mut Bitmap, letter: char, left: i32, height: i32) {
    let middle = height / 2;
    match letter {
        '–' => out.fill(left + 1, middle, 4, 1, true),
        arrow => {
            out.fill(left + 2, middle - 3, 1, 7, true);
            let tip = if arrow == '↑' {
                middle - 3
            } else {
                middle + 3
            };
            let step = if arrow == '↑' { 1 } else { -1 };
            for n in 1..=2 {
                out.plot(left + 2 - n, tip + n * step, true);
                out.plot(left + 2 + n, tip + n * step, true);
            }
        }
    }
}

fn outline(font: &fontdue::Font, text: &str, size: f32) -> Bitmap {
    // Znak, którego pismo nie ma (na przykład emoji), wyglądałby jak ramka.
    let known = text.chars().filter(|c| font.lookup_glyph_index(*c) != 0);
    let glyphs: Vec<_> = known.map(|c| font.rasterize(c, size)).collect();
    let lines = font.horizontal_line_metrics(size);
    let ascent = lines.map_or(size * 0.8, |l| l.ascent).round() as i32;
    let descent = lines.map_or(size * 0.2, |l| -l.descent).ceil() as i32;
    let width: f32 = glyphs.iter().map(|(m, _)| m.advance_width.round()).sum();
    let mut out = Bitmap::new(width.ceil() as usize, (ascent + descent).max(1) as usize);
    let mut pen = 0;
    for (metrics, shades) in &glyphs {
        let top = ascent - metrics.height as i32 - metrics.ymin;
        for (n, shade) in shades.iter().enumerate() {
            if *shade >= 110 {
                let (x, y) = (n % metrics.width, n / metrics.width);
                out.plot(pen + metrics.xmin + x as i32, top + y as i32, true);
            }
        }
        pen += metrics.advance_width.round() as i32;
    }
    trimmed(out)
}

/// Ucina puste wiersze u góry i u dołu, żeby napis dało się wyśrodkować.
fn trimmed(from: Bitmap) -> Bitmap {
    let used = |y: &usize| (0..from.width()).any(|x| from.get(x, *y));
    let Some(top) = (0..from.height()).find(used) else {
        return from;
    };
    let bottom = (0..from.height()).rev().find(used).unwrap_or(top);
    let mut out = Bitmap::new(from.width(), bottom - top + 1);
    out.stamp(&from, 0, -(top as i32), false);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_letters_have_their_own_glyphs() {
        let mut fonts = Fonts::default();
        for font in [Font::Pixel, Font::Segoe, Font::Bahnschrift, Font::Impact] {
            let unknown = fonts.render("?", font, 13);
            for letter in "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ°↑↓–".chars() {
                // Strzałek nie ma w każdym piśmie z Windows.
                if matches!(letter, '↑' | '↓') && font != Font::Pixel {
                    continue;
                }
                let glyph = fonts.render(&letter.to_string(), font, 13);
                assert!(glyph.lit() > 0 && glyph != unknown, "{font:?} {letter}");
            }
        }
    }

    #[test]
    fn titles_from_the_internet_stay_readable() {
        let mut fonts = Fonts::default();
        let mut render = |text: &str| fonts.render(text, Font::Pixel, 13);
        assert_eq!(render("„Żółć” — live…"), render("\"Żółć\" – live..."));
        // Cyrylica dostaje prawdziwe litery, a emoji znika bez śladu.
        assert_ne!(render("Кино"), render("????"));
        assert!(render("Кино").lit() > 40);
        assert_eq!(render("Кино🔥"), render("Кино"));
        assert_eq!(render("🔥").lit(), 0);
    }

    #[test]
    fn size_is_respected() {
        let mut fonts = Fonts::default();
        for font in [Font::Pixel, Font::Segoe, Font::Bahnschrift] {
            let height = |fonts: &mut Fonts, size| fonts.render("Ąg0", font, size).height();
            assert!(height(&mut fonts, 40) > height(&mut fonts, 13), "{font:?}");
            assert!(height(&mut fonts, 40) <= 56);
        }
    }
}
