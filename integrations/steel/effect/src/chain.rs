//! Korektor dla dowolnej liczby kanałów i częstotliwości. Nie przydziela
//! pamięci w trakcie pracy i nie dodaje opóźnienia.

use steelngine_core::config::{BANDS, Band, BandKind};
use steelngine_core::eq::{Coefficients, design_at};

use crate::share::Shape;

/// Tyle kanałów ma dźwięk 7.1. Nadmiarowe przechodzą bez zmian.
pub const CHANNELS: usize = 8;

#[derive(Clone, Copy)]
struct Filter {
    c: Coefficients,
    state: [[f64; 2]; CHANNELS],
}

#[derive(Clone)]
struct Stage {
    shape: Shape,
    /// Tylko pasma, które coś zmieniają.
    active: [bool; BANDS],
    filters: [Filter; BANDS],
}

fn matters(band: &Band) -> bool {
    let flat = matches!(
        band.kind,
        BandKind::Peak | BandKind::LowShelf | BandKind::HighShelf
    );
    band.on && !(flat && band.gain == 0.0)
}

impl Stage {
    fn new(shape: Shape, rate: f64) -> Self {
        Self {
            shape,
            active: shape.bands.each_ref().map(matters),
            filters: shape.bands.each_ref().map(|band| Filter {
                c: design_at(band, rate),
                state: [[0.0; 2]; CHANNELS],
            }),
        }
    }

    /// Nowy kształt ze stanem starego, żeby nie było słychać skoku.
    fn follow(&mut self, old: &Stage, shape: Shape, rate: f64) {
        *self = Self::new(shape, rate);
        for band in 0..BANDS {
            if self.active[band] && old.active[band] {
                self.filters[band].state = old.filters[band].state;
            }
        }
    }

    fn neutral(&self) -> bool {
        self.shape.gain == 1.0 && !self.active.contains(&true)
    }

    #[inline]
    fn run(&mut self, channel: usize, x: f32) -> f32 {
        let mut x = x as f64 * self.shape.gain as f64;
        for (filter, active) in self.filters.iter_mut().zip(self.active) {
            if active {
                let (c, s) = (&filter.c, &mut filter.state[channel]);
                let y = c.b0 * x + s[0];
                s[0] = c.b1 * x - c.a1 * y + s[1];
                s[1] = c.b2 * x - c.a2 * y;
                x = y;
            }
        }
        x as f32
    }

    /// Po ciszy filtry zostawiają liczby tak małe, że procesor na nich zwalnia.
    fn settle(&mut self) {
        for state in self.filters.iter_mut().flat_map(|f| &mut f.state).flatten() {
            if !state.is_finite() || state.abs() < 1e-15 {
                *state = 0.0;
            }
        }
    }
}

pub struct Chain {
    rate: f64,
    now: Stage,
    next: Stage,
    /// Ile ramek przejścia zostało.
    fading: usize,
    fade: usize,
}

impl Chain {
    pub fn new(rate: f64) -> Self {
        let stage = Stage::new(Shape::default(), rate);
        Self {
            rate,
            now: stage.clone(),
            next: stage,
            fading: 0,
            fade: (rate * 0.01) as usize,
        }
    }

    /// Przechodzi do nowego kształtu w 10 ms. W trakcie przejścia czeka,
    /// aż skończy się poprzednie, więc wołaj to przy każdej porcji.
    pub fn aim(&mut self, shape: &Shape) {
        if self.fading == 0 && *shape != self.now.shape {
            self.next.follow(&self.now, *shape, self.rate);
            self.fading = self.fade;
        }
    }

    /// Przetwarza porcję w miejscu. Neutralny korektor nie rusza ani bitu.
    pub fn run(&mut self, samples: &mut [f32], channels: usize) {
        if self.fading == 0 && self.now.neutral() {
            return;
        }
        for frame in samples.chunks_exact_mut(channels) {
            let used = channels.min(CHANNELS);
            if self.fading == 0 {
                for (channel, x) in frame[..used].iter_mut().enumerate() {
                    *x = self.now.run(channel, *x);
                }
                continue;
            }
            let new = 1.0 - self.fading as f32 / self.fade as f32;
            for (channel, x) in frame[..used].iter_mut().enumerate() {
                let (a, b) = (self.now.run(channel, *x), self.next.run(channel, *x));
                *x = a + (b - a) * new;
            }
            self.fading -= 1;
            if self.fading == 0 {
                std::mem::swap(&mut self.now, &mut self.next);
            }
        }
        self.now.settle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    use steelngine_core::config::{Equalizer, db_to_gain, gain_to_db};
    use steelngine_core::eq::response;

    fn bass() -> (Shape, Equalizer) {
        let mut eq = Equalizer {
            gain: -3.,
            ..Default::default()
        };
        eq.bands[1].gain = 9.0;
        eq.bands[7].gain = -6.0;
        let shape = Shape {
            gain: db_to_gain(eq.gain),
            bands: eq.bands,
        };
        (shape, eq)
    }

    fn level(rate: f64, freq: f64, shape: &Shape) -> f32 {
        let mut chain = Chain::new(rate);
        let mut peak = 0f32;
        for block in 0..100 {
            let mut samples: Vec<f32> = (0..480)
                .flat_map(|i| {
                    let t = (block * 480 + i) as f64 / rate;
                    [(TAU * freq * t).sin() as f32 * 0.25; 2]
                })
                .collect();
            chain.aim(shape);
            chain.run(&mut samples, 2);
            if block > 60 {
                peak = samples.iter().fold(peak, |m, x| m.max(x.abs()));
            }
        }
        gain_to_db(peak / 0.25)
    }

    #[test]
    fn shape_matches_the_drawing_at_every_rate() {
        let (shape, eq) = bass();
        for freq in [62.0f32, 1000.0, 4000.0] {
            let drawn = response(&eq, [freq].into_iter())[0] + eq.gain;
            for rate in [44_100.0, 48_000.0, 96_000.0] {
                let real = level(rate, freq as f64, &shape);
                assert!(
                    (real - drawn).abs() < 0.2,
                    "{freq} Hz {rate}: {real} {drawn}"
                );
            }
        }
    }

    #[test]
    fn there_is_no_delay() {
        let mut chain = Chain::new(48_000.0);
        let mut silence = vec![0.0; 960];
        chain.aim(&bass().0);
        chain.run(&mut silence, 2);
        let mut click = vec![0.0; 960];
        click[..2].fill(1.0);
        chain.run(&mut click, 2);
        let loudest = (0..480).max_by(|a, b| click[a * 2].abs().total_cmp(&click[b * 2].abs()));
        assert_eq!(loudest, Some(0));
    }

    #[test]
    fn neutral_shape_keeps_every_bit() {
        let mut chain = Chain::new(48_000.0);
        let samples: Vec<f32> = (0..960).map(|i| (i as f32 * 0.37).sin()).collect();
        let mut out = samples.clone();
        chain.aim(&Shape::default());
        chain.run(&mut out, 2);
        assert_eq!(out, samples);
    }

    #[test]
    fn changing_shape_does_not_click() {
        let mut chain = Chain::new(48_000.0);
        let (loud, _) = bass();
        let (mut last, mut jump) = (0f32, 0f32);
        for block in 0..60 {
            let mut samples: Vec<f32> = (0..480)
                .map(|i| ((block * 480 + i) as f64 * TAU * 62.0 / 48_000.0).sin() as f32 * 0.25)
                .collect();
            let shape = if block % 6 < 3 {
                loud
            } else {
                Shape::default()
            };
            chain.aim(&shape);
            chain.run(&mut samples, 1);
            for x in samples {
                jump = jump.max((x - last).abs());
                last = x;
            }
        }
        // Sam ton 62 Hz o tej głośności zmienia się o najwyżej 0,004 na próbkę.
        assert!(jump < 0.01, "{jump}");
    }
}
