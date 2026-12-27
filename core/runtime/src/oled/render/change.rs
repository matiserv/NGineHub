//! Ruch elementów i przejścia między stronami.

use std::time::Duration;

use ngine_core::noise::rnd;
use ngine_core::oled::{Stir, Transition};

use super::bitmap::Bitmap;

/// Tyle trwa zmiana strony.
pub const LENGTH: Duration = Duration::from_millis(420);

/// Element przygotowany do wstawienia: obraz i przesunięcie. `None`: w tej
/// chwili go nie widać.
pub fn stir(field: Bitmap, stir: Stir, bass: f32, now: Duration) -> Option<(Bitmap, i32, i32)> {
    let ms = now.as_millis() as u64;
    let t = (ms % 3_600_000) as f32 / 1000.0;
    let (w, h) = (field.width(), field.height());
    // Każdy punkt przesunięty osobno.
    let warped = |shift: &dyn Fn(usize, usize) -> (i32, i32)| {
        let mut out = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                if field.get(x, y) {
                    let (dx, dy) = shift(x, y);
                    out.plot(x as i32 + dx, y as i32 + dy, true);
                }
            }
        }
        out
    };
    Some(match stir {
        Stir::None => (field, 0, 0),
        Stir::Blink if ms % 1000 >= 650 => return None,
        Stir::Blink => (field, 0, 0),
        Stir::Sway => (field, ((t * 2.0).sin() * 3.0).round() as i32, 0),
        Stir::Bob => (field, 0, ((t * 2.4).sin() * 2.0).round() as i32),
        Stir::Beat => (field, 0, -(bass * bass * 5.0).round() as i32),
        Stir::Wave => {
            let bend = |x: usize, _| (0, ((x as f32 * 0.16 - t * 5.0).sin() * 1.6).round() as i32);
            (warped(&bend), 0, 0)
        }
        Stir::Reveal => {
            // Dwie sekundy odsłaniania, cztery spokoju.
            let edge = (ms % 6000) as f32 / 2000.0 * w as f32;
            let mut shown = field.clone();
            shown.fill(edge as i32, 0, w as i32, h as i32, false);
            if edge < w as f32 {
                shown.fill(edge as i32, 0, 1, h as i32, true);
            }
            (shown, 0, 0)
        }
        Stir::Glitch => {
            let tick = (ms / 60) as u32;
            let burst = rnd((ms / 400) as u32, 1) < 0.2;
            let tear = |_, y: usize| {
                let torn = burst && rnd(tick, y as u32 / 3) < 0.5;
                let far = (rnd(tick, y as u32 / 3 + 99) * 9.0) as i32 - 4;
                (if torn { far } else { 0 }, 0)
            };
            (warped(&tear), 0, 0)
        }
    })
}

/// Klatka przejścia, `done` od 0.0 do 1.0.
pub fn blend(kind: Transition, from: &Bitmap, to: &Bitmap, done: f32) -> Bitmap {
    let (w, h) = (to.width() as i32, to.height() as i32);
    let ease = 1.0 - (1.0 - done.clamp(0.0, 1.0)).powi(3);
    let pasted = |dx: i32, dy: i32| {
        let mut out = Bitmap::new(w as usize, h as usize);
        out.stamp(from, dx, dy, false);
        out.stamp(
            to,
            dx + w * (dx != 0 || dy == 0) as i32,
            dy + h * (dy != 0) as i32,
            false,
        );
        out
    };
    let picked = |new: &dyn Fn(i32, i32) -> bool| {
        let mut out = Bitmap::new(w as usize, h as usize);
        for y in 0..h {
            for x in 0..w {
                let image = if new(x, y) { to } else { from };
                out.plot(x, y, image.get(x as usize, y as usize));
            }
        }
        out
    };
    match kind {
        Transition::Cut => to.clone(),
        Transition::Slide => pasted(-(ease * w as f32) as i32, 0),
        Transition::Rise => match (ease * h as f32) as i32 {
            0 => from.clone(),
            up => pasted(0, -up),
        },
        Transition::Wipe => {
            let edge = (ease * w as f32) as i32;
            let mut out = picked(&|x, _| x < edge);
            out.fill(edge, 0, 1, h, true);
            out
        }
        Transition::Blinds => picked(&|_, y| ((y % 8) as f32) < done * 8.0),
        Transition::Dissolve => picked(&|x, y| rnd(x as u32 / 2, y as u32 / 2) < done),
        Transition::Iris => {
            let reach = ease * (w as f32).hypot(h as f32) / 2.0;
            picked(&|x, y| (x as f32 - w as f32 / 2.0).hypot(y as f32 - h as f32 / 2.0) < reach)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(left: bool) -> Bitmap {
        let mut out = Bitmap::new(128, 40);
        out.fill(if left { 10 } else { 70 }, 5, 40, 30, true);
        out
    }

    #[test]
    fn transitions_start_with_the_old_page_and_end_with_the_new() {
        let (from, to) = (picture(true), picture(false));
        for kind in Transition::ALL.map(|(kind, _)| kind) {
            assert_eq!(blend(kind, &from, &to, 1.0), to, "{kind:?}");
            if kind == Transition::Cut {
                continue;
            }
            let start = blend(kind, &from, &to, 0.0);
            let same = (0..40)
                .flat_map(|y| (1..128).map(move |x| (x, y)))
                .all(|(x, y)| start.get(x, y) == from.get(x, y));
            assert!(same, "{kind:?}");
            let middle = blend(kind, &from, &to, 0.3);
            assert!(middle != from && middle != to, "{kind:?}");
        }
    }

    #[test]
    fn every_stir_changes_the_picture_and_brings_it_back() {
        for kind in Stir::ALL.map(|(kind, _)| kind) {
            let frames: Vec<_> = (0..300u64)
                .map(|n| {
                    let bass = if n % 10 < 3 { 0.9 } else { 0.0 };
                    stir(picture(true), kind, bass, Duration::from_millis(n * 40))
                })
                .collect();
            let calm = Some((picture(true), 0, 0));
            assert!(frames.contains(&calm) || kind == Stir::Wave, "{kind:?}");
            assert_eq!(
                frames.iter().any(|f| *f != calm),
                kind != Stir::None,
                "{kind:?}"
            );
        }
    }
}
