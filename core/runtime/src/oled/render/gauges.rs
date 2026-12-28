//! Wskaźniki i obrazy, które wypełniają całe pole: łuk ze wskazówką, słup,
//! segmenty, kalendarz miesiąca i faza księżyca.
use super::{Bitmap, Fonts};
use crate::oled::Font;
use std::f32::consts::{FRAC_PI_6, PI, TAU};

/// Dni miesiąca potrzebne do narysowania siatki.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Month {
    pub day: u8,
    pub days: u8,
    /// Kolumna pierwszego dnia, 0 to poniedziałek.
    pub first: u8,
}

/// Liczba we wskaźniku o promieniu `r`. Na dużym ekranie LCD gładkie pismo
/// rośnie razem ze wskaźnikiem.
pub(super) fn number(fonts: &mut Fonts, text: &str, r: f32) -> Bitmap {
    let (font, size) = match r {
        r if r >= 44. => (Font::Bahnschrift, (r * 0.62) as u8),
        r if r >= 18. => (Font::Pixel, 13),
        _ => (Font::Pixel, 8),
    };
    fonts.render(text, font, size)
}

/// Łuk 240° otwarty u dołu, jak zegar w samochodzie.
pub(super) fn dial(fonts: &mut Fonts, out: &mut Bitmap, value: f32, text: &str) {
    const START: f32 = PI - FRAC_PI_6;
    const SWEEP: f32 = PI + 2. * FRAC_PI_6;
    let (w, h) = (out.width() as f32, out.height() as f32);
    let r = ((w - 1.) / 2.).min((h - 1.) / 1.5);
    let (cx, cy) = ((w - 1.) / 2., (h - 1. - 1.5 * r) / 2. + r);
    let thick = (r * 0.2).max(2.);
    for y in 0..out.height() {
        for x in 0..out.width() {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let far = dx.hypot(dy);
            let turn = (dy.atan2(dx) - START).rem_euclid(TAU) / SWEEP;
            let band = turn <= 1. && far <= r + 0.3;
            let rim = far > r - 0.8;
            out.set(x, y, band && (rim || far > r - thick && turn <= value));
        }
    }
    let angle = START + SWEEP * value;
    let at = |far: f32| (cx + angle.cos() * far, cy + angle.sin() * far);
    out.line((cx, cy), at(r - thick - 1.));
    let hub = (r * 0.07).round() as i32;
    let (left, top) = (cx.round() as i32 - hub, cy.round() as i32 - hub);
    out.fill(left, top, 2 * hub + 1, 2 * hub + 1, true);
    if r < 18. {
        return;
    }
    // Wewnątrz łuku jest mniej miejsca niż w pełnym pierścieniu.
    let drawn = number(fonts, text, r * 0.7);
    let x = (out.width() as i32 - drawn.width() as i32 + 1) / 2;
    let y = (cy + r * 0.47).round() as i32 - drawn.height() as i32;
    out.stamp(&drawn, x, y, false);
}

/// Pionowy słup z podziałką, jak w termometrze.
pub(super) fn column(out: &mut Bitmap, value: f32) {
    let (w, h) = (out.width() as i32, out.height() as i32);
    let wide = (h / 3).clamp(1, w);
    let ticks = if w >= wide * 2 { (h / 8).max(3) } else { 0 };
    let left = (w - wide - ticks) / 2;
    out.frame(left, 0, wide, h);
    let tall = ((h - 4).max(1) as f32 * value).round() as i32;
    out.fill(left + 2, h - 2 - tall, wide - 4, tall, true);
    if ticks > 0 {
        for step in 0..=4 {
            let length = if step % 2 == 0 { ticks - 1 } else { ticks / 2 };
            out.fill(left + wide + 1, step * (h - 1) / 4, length, 1, true);
        }
    }
}

/// Rząd osobnych segmentów wzdłuż dłuższego boku.
pub(super) fn cells(out: &mut Bitmap, value: f32) {
    let (w, h) = (out.width() as i32, out.height() as i32);
    let flat = w >= h;
    let (long, short) = if flat { (w, h) } else { (h, w) };
    let count = (long / 9).clamp(3, 14);
    let lit = (value * count as f32).round() as i32;
    for n in 0..count {
        let (from, to) = (n * long / count, (n + 1) * long / count - 2);
        let length = (to - from).max(1);
        // Pionowy rząd rośnie od dołu.
        let (x, y, width, height) = if flat {
            (from, 0, length, short)
        } else {
            (0, h - from - length, short, length)
        };
        if n < lit {
            out.fill(x, y, width, height, true);
        } else {
            out.frame(x, y, width, height);
        }
    }
}

/// Siatka miesiąca. W małym polu dni są kwadratami, a dzisiejszy zajmuje
/// całe miejsce.
pub(crate) fn calendar(fonts: &mut Fonts, area: (usize, usize), month: Month) -> Bitmap {
    let mut out = Bitmap::new(area.0, area.1);
    let rows = (i32::from(month.first) + i32::from(month.days) + 6) / 7;
    let (w, h) = ((area.0 as i32).min(area.1 as i32 * 3), area.1 as i32);
    let (cell, tall) = (w / 7, h / rows);
    if cell < 2 || tall < 2 {
        return out;
    }
    let (left, top) = ((area.0 as i32 - cell * 7) / 2, (h - tall * rows) / 2);
    let size = match (cell, tall) {
        (24.., 16..) => Some(13),
        (16.., 12..) => Some(10),
        (13.., 9..) => Some(8),
        _ => None,
    };
    for day in 1..=month.days {
        let slot = i32::from(month.first) + i32::from(day) - 1;
        let (x, y) = (left + slot % 7 * cell, top + slot / 7 * tall);
        let today = day == month.day;
        if today {
            out.fill(x, y, cell - 1, tall - 1, true);
        }
        if let Some(size) = size {
            let drawn = fonts.render(&day.to_string(), Font::Pixel, size);
            let x = x + (cell - drawn.width() as i32) / 2;
            let y = y + (tall - drawn.height() as i32) / 2;
            out.stamp(&drawn, x, y, today);
        } else if !today {
            let side = if day < month.day {
                (tall - 3).max(1)
            } else {
                1
            };
            let (dx, dy) = ((cell - 1 - side) / 2, (tall - 1 - side) / 2);
            out.fill(x + dx, y + dy, side, side, true);
        }
    }
    out
}

/// `phase` od nowiu (0) przez pełnię (0,5) do następnego nowiu (1).
pub(crate) fn moon(area: (usize, usize), phase: f32) -> Bitmap {
    /// Morza widoczne na tarczy: środek i promień w ułamkach promienia tarczy.
    const SEAS: [(f32, f32, f32); 5] = [
        (-0.3, -0.35, 0.24),
        (0.28, -0.3, 0.16),
        (0.4, 0.12, 0.13),
        (-0.42, 0.22, 0.15),
        (0.02, 0.5, 0.1),
    ];
    let mut out = Bitmap::new(area.0, area.1);
    let (w, h) = (area.0 as f32, area.1 as f32);
    let (cx, cy) = ((w - 1.) / 2., (h - 1.) / 2.);
    let r = (w.min(h) / 2. - 1.).max(1.);
    let edge = (phase * TAU).cos();
    for y in 0..area.1 {
        for x in 0..area.0 {
            let (dx, dy) = ((x as f32 - cx) / r, (y as f32 - cy) / r);
            let far = dx.hypot(dy);
            if far > 1. {
                // Kilka stałych gwiazd, zawsze w tych samych miejscach.
                let star = crate::noise::rnd(x as u32 + 7, y as u32) < 0.006;
                out.set(x, y, far > 1.25 && star);
                continue;
            }
            let half = (1. - dy * dy).max(0.).sqrt();
            let lit = if phase < 0.5 {
                dx > half * edge
            } else {
                dx < -half * edge
            };
            let sea = SEAS
                .iter()
                .any(|(sx, sy, wide)| (dx - sx).hypot(dy - sy) < *wide);
            let rim = far > 1. - 1.2 / r;
            out.set(x, y, rim || lit && (!sea || (x + y) % 2 == 0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gauge_grows_with_its_value() {
        let mut fonts = Fonts::default();
        for area in [(128, 40), (128, 64), (60, 60), (12, 60)] {
            let mut lit = |value| {
                let mut draws = [(); 3].map(|()| Bitmap::new(area.0, area.1));
                dial(&mut fonts, &mut draws[0], value, "");
                column(&mut draws[1], value);
                cells(&mut draws[2], value);
                draws.map(|out| out.lit())
            };
            let (low, high) = (lit(0.1), lit(0.95));
            assert!(low.iter().zip(high).all(|(a, b)| *a < b), "{area:?}");
        }
    }

    #[test]
    fn the_moon_waxes_on_the_right_and_wanes_on_the_left() {
        let sides = |phase| {
            let out = moon((41, 41), phase);
            let count = |from: usize, to: usize| {
                (from..to)
                    .flat_map(|x| (8..33).map(move |y| (x, y)))
                    .filter(|(x, y)| out.get(*x, *y))
                    .count()
            };
            (count(5, 20), count(21, 36))
        };
        let (left, right) = sides(0.25);
        assert!(left < 20 && right > 200, "{left} {right}");
        let (left, right) = sides(0.75);
        assert!(left > 200 && right < 20, "{left} {right}");
        assert!(moon((41, 41), 0.5).lit() > 3 * moon((41, 41), 0.).lit());
    }

    #[test]
    fn a_month_fits_even_a_low_panel_and_marks_today() {
        let mut fonts = Fonts::default();
        for (first, days) in [(6, 31), (0, 28), (4, 30)] {
            for area in [(128, 40), (256, 128), (64, 48), (7, 4)] {
                let month = |day| Month { day, days, first };
                let drawn = calendar(&mut fonts, area, month(1));
                assert_eq!((drawn.width(), drawn.height()), area);
                if area.1 >= 40 {
                    assert!(drawn.lit() > 30);
                    assert!(drawn != calendar(&mut fonts, area, month(2)));
                }
            }
        }
    }
}
