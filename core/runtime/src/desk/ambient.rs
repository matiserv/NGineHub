//! Wzory liczone na całej powierzchni biurka. Do wyznaczenia koloru
//! wystarczają położenie diody, wspólny zegar i ewentualnie poziom audio.
use super::{Point, SyncProfile, speed_factor};
use crate::config::Rgb;
use crate::effects::{Inks, far, paint};
use crate::layout::{HEIGHT, WIDTH};
use crate::noise::{rnd, smooth};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ambient {
    Silk,
    Dunes,
    Eclipse,
    Fireflies,
    Kaleidoscope,
    Orbits,
    Helix,
    Tunnel,
    VuMeter,
    SoundWave,
    Resonance,
    Petals,
    Mist,
    Ink,
    Embers,
    Bubbles,
    Meteors,
    Drops,
    Honeycomb,
    CodeRain,
    Beams,
    Mosaic,
    Spotlights,
    Orb,
}

fn wave(angle: f32) -> f32 {
    0.5 + 0.5 * angle.cos()
}

fn cell(value: f32) -> u32 {
    value.floor() as i32 as u32
}

/// Miękka krawędź pasma zapobiega przeskokom między diodami.
fn band(offset: f32, radius: f32) -> f32 {
    let t = (1.0 - offset.abs() / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Ambient {
    pub const GROUPS: [&'static [(Self, &'static str)]; 3] = [
        &[
            (Self::Silk, "Jedwab"),
            (Self::Dunes, "Wydmy"),
            (Self::Eclipse, "Zaćmienie"),
            (Self::Fireflies, "Świetliki"),
            (Self::Mist, "Mgła"),
            (Self::Ink, "Atrament w wodzie"),
            (Self::Embers, "Iskry ogniska"),
            (Self::Bubbles, "Bąbelki"),
        ],
        &[
            (Self::Kaleidoscope, "Kalejdoskop"),
            (Self::Orbits, "Orbity"),
            (Self::Helix, "Podwójna helisa"),
            (Self::Tunnel, "Tunel świetlny"),
            (Self::Meteors, "Meteory"),
            (Self::Drops, "Krople na wodzie"),
            (Self::Honeycomb, "Plaster miodu"),
            (Self::CodeRain, "Cyfrowy deszcz"),
            (Self::Beams, "Lasery"),
            (Self::Mosaic, "Mozaika"),
        ],
        &[
            (Self::VuMeter, "Wskaźnik VU"),
            (Self::SoundWave, "Fala dźwięku"),
            (Self::Resonance, "Rezonans"),
            (Self::Petals, "Płatki"),
            (Self::Spotlights, "Reflektory"),
            (Self::Orb, "Kula energii"),
        ],
    ];

    pub fn audio(self) -> bool {
        matches!(
            self,
            Self::VuMeter
                | Self::SoundWave
                | Self::Resonance
                | Self::Petals
                | Self::Spotlights
                | Self::Orb
        )
    }

    pub fn sample(self, profile: &SyncProfile, at: Point, seconds: f32, audio: f32) -> Rgb {
        let level = if self.audio() {
            audio.clamp(0., 1.)
        } else {
            1.
        };
        if level == 0. || profile.brightness == 0. {
            return profile.background.scale(profile.brightness);
        }

        // Ta sama skala obu osi zachowuje okrągłe pierścienie. Wzory z ramką
        // wykorzystują dodatkowo u, czyli odległość od środka w półszerokościach.
        let u = (at.x - WIDTH * 0.5) / (WIDTH * 0.5);
        let x = u * WIDTH / HEIGHT;
        let y = (at.y - HEIGHT * 0.5) / (HEIGHT * 0.5);
        let size = 0.6 + 0.8 * profile.size;
        let direction = if profile.reverse { -1. } else { 1. };
        let t = seconds * speed_factor(profile.speed) * direction * (TAU / 12.);

        // Pierwsza wartość to pozycja w palecie, druga to krycie nad tłem.
        let (hue, opacity) = match self {
            Self::Silk => {
                let fold = (x * 3. + y * 1.5) / size + (y * 4. - t).sin();
                let sheen = wave(fold - t);
                let shade = wave(fold * 1.8 + y * 3. + t * 0.6);
                (fold / TAU + t * 0.05, sheen * 0.65 + shade * 0.35)
            }
            Self::Dunes => {
                let ridge = y + 0.3 * (x * 2. - t).sin() + 0.14 * (x * 5. + t).sin();
                let contour = ridge * 11. / size - t;
                (ridge * 0.35, wave(contour).powi(2))
            }
            Self::Eclipse => {
                let dx = x - 1.3 * (t * 0.6).sin();
                let dy = y - 0.6 * t.cos();
                let sun = far(dx, dy) / size;
                let moon = far(dx - 0.46 * (1.4 * t).sin(), dy - 0.2 * t.cos()) / size;
                let crescent = band(sun, 1.2) * ((moon - 0.38) * 5.).clamp(0., 1.);
                (sun * 0.65, crescent)
            }
            Self::Fireflies => {
                // Każda komórka ma własny tor. Nie trzeba przechowywać listy cząstek.
                let col = at.x / (size * 8.);
                let row = at.y / (size * 8.);
                let seed = rnd(col as u32, row as u32);
                let angle = seed * TAU + t * (0.6 + seed);
                let dx = col.fract() - 0.5 - 0.21 * angle.cos();
                let dy = row.fract() - 0.5 - 0.21 * (angle * 1.6).sin();
                (seed, band(far(dx, dy), 0.36) * wave(angle * 2.))
            }
            Self::Kaleidoscope => {
                let mirror = (y.atan2(x) * 6. - t).cos();
                let shard = far(x, y) * 7. / size + t;
                (mirror * 0.3 + shard / TAU, wave(shard + 3. * mirror))
            }
            Self::Orbits => {
                let angle = y.atan2(u);
                let radius = far(u, y);
                let mut brightest = (0., 0.);
                for (orbit, rate) in [(0.36, 1.7), (0.7, -1.4), (1.04, 1.)] {
                    let path = orbit + 0.15 * (2. * angle + rate).sin();
                    let glow = band(radius - path, 0.28 * size) * wave(angle - rate * t).powi(3);
                    if glow > brightest.1 {
                        brightest = (orbit * 0.7, glow);
                    }
                }
                brightest
            }
            Self::Helix => {
                let turn = x * 4. / size - 1.6 * t;
                let height = 0.8 * turn.sin();
                let depth = wave(turn);
                let front = band(y - height, 0.3 * size) * (0.5 + 0.5 * depth);
                let back = band(y + height, 0.3 * size) * (1. - 0.5 * depth);
                if front > back {
                    (0., front)
                } else {
                    (0.5, back)
                }
            }
            Self::Tunnel => {
                let depth = u.abs().max(y.abs()) * 3. / size - t * 0.45;
                (depth / 3., wave(TAU * depth).powi(2))
            }
            Self::VuMeter => {
                let height = 0.5 - 0.5 * y * direction;
                let fill = ((level - height) * 10. + 0.5).clamp(0., 1.);
                let segment = wave(height * TAU * 8. / size);
                (height * 0.5 + t * 0.06, fill * (0.55 + segment * 0.45))
            }
            Self::SoundWave => {
                let phase = x * 4. / size - 2. * t;
                let line = y - 0.8 * level * phase.sin();
                (phase / TAU, band(line, (0.18 + 0.2 * level) * size))
            }
            Self::Resonance => {
                let radius = far(x, y) / size;
                let rings = wave(10. * radius - 3. * t);
                (radius * 0.5 + level * 0.2, rings.powi(2))
            }
            Self::Petals => {
                let angle = y.atan2(x) * 5. - t;
                let edge = (0.3 + 0.85 * level) * size * (0.5 + 0.6 * angle.cos());
                let radius = far(x, y);
                (radius * 0.4 + t * 0.04, band(radius - edge, 0.35 * size))
            }
            Self::Mist => {
                let low = smooth(x * 1.3 / size + t * 0.35, y * 1.6 / size + t * 0.12);
                let high = smooth(x * 2.6 / size - t * 0.25, y * 3. / size + 7.3);
                (
                    low * 0.9 + high * 0.2,
                    (low * 0.9 + high * 0.6 - 0.3).clamp(0., 1.),
                )
            }
            Self::Ink => {
                // Szum przesuwa punkt, w którym czytamy następny szum.
                let bend_x = smooth(x * 1.1 / size + t * 0.2, y * 1.1 / size);
                let bend_y = smooth(x * 1.1 / size - 4.7, y * 1.1 / size - t * 0.2);
                let depth = smooth(
                    (x + 2. * bend_x) * 1.6 / size,
                    (y + 2. * bend_y) * 1.6 / size + t * 0.15,
                );
                (
                    depth + bend_x * 0.4,
                    0.2 + 0.8 * wave((depth * 3. + bend_y) * TAU),
                )
            }
            Self::Embers | Self::Bubbles => {
                let is_ember = self == Self::Embers;
                let wide = size * if is_ember { 5. } else { 9. };
                let column = cell(at.x / wide);
                let mut brightest = (0., 0.);
                for n in 0..if is_ember { 5 } else { 2 } {
                    let seed = rnd(column, n * 7 + 1);
                    let climb = t * (0.22 + 0.2 * seed) + seed * 5. + n as f32 * 0.4;
                    let height = climb.rem_euclid(1.);
                    let place = rnd(column, cell(climb).wrapping_mul(13).wrapping_add(n));
                    let sway = 0.12 * (climb * 9. + seed * TAU).sin();
                    let dx =
                        at.x - (at.x / wide).floor() * wide - wide * (0.3 + 0.4 * place + sway);
                    let dy = at.y - HEIGHT * (1.15 - 1.3 * height);
                    let distance = far(dx, dy);
                    let glow = if is_ember {
                        band(distance, wide * 0.42) * (1. - height).sqrt()
                    } else {
                        let rim = wide * (0.16 + 0.12 * seed);
                        band(distance - rim, wide * 0.13) + 0.25 * band(distance, rim)
                    };
                    if glow > brightest.1 {
                        brightest = (seed * 0.8 + place * 0.2, glow.min(1.));
                    }
                }
                brightest
            }
            Self::Meteors => {
                let along = 0.8 * x + 0.6 * y;
                let lane = (0.8 * y - 0.6 * x) * 3.4 / size;
                let seed = rnd(cell(lane), 3);
                let flight = (t * (0.32 + 0.3 * seed) + seed * 7.).rem_euclid(1.);
                let behind = flight * 6.4 - 2.6 - along;
                let tail = if behind >= 0. {
                    (1. - behind / (1.5 * size)).max(0.).powi(2)
                } else {
                    band(behind, 0.14)
                };
                (seed, tail * band(lane - lane.floor() - 0.5, 0.5))
            }
            Self::Drops => {
                let mut brightest = (0., 0.);
                for i in 0..5 {
                    let turn = t * 0.42 + i as f32 / 5.;
                    let (n, age) = (cell(turn), turn.rem_euclid(1.));
                    let dx = x - (rnd(n, i) * 2. - 1.) * WIDTH / HEIGHT;
                    let dy = y - (rnd(n, i + 9) * 2. - 1.);
                    let ring = far(dx, dy) - age * 1.7 * size;
                    let glow = band(ring, (0.14 + 0.16 * age) * size) * (1. - age);
                    if glow > brightest.1 {
                        brightest = (rnd(n, i + 20), glow);
                    }
                }
                brightest
            }
            Self::Honeycomb => {
                // Zaokrąglenie we współrzędnych sześciennych wskazuje środek komórki.
                let scale = 3.4 / size;
                let (px, py) = (x * scale, y * scale);
                let (q, r) = (0.577_35 * px - py / 3., py * 2. / 3.);
                let s = -q - r;
                let (mut near_q, mut near_r, near_s) = (q.round(), r.round(), s.round());
                let (dq, dr, ds) = ((near_q - q).abs(), (near_r - r).abs(), (near_s - s).abs());
                if dq > dr && dq > ds {
                    near_q = -near_r - near_s;
                } else if dr > ds {
                    near_r = -near_q - near_s;
                }
                let dx = px - 1.732_05 * (near_q + near_r / 2.);
                let dy = py - 1.5 * near_r;
                let seed = rnd(cell(near_q), cell(near_r));
                let pulse = wave(t * (1.2 + 1.4 * seed) + seed * TAU).powi(2);
                let rim = (3.2 * (0.98 - far(dx, dy))).clamp(0., 1.);
                (seed, (0.1 + 0.9 * pulse) * rim)
            }
            Self::CodeRain => {
                let column = at.x / (0.9 + size * 1.1);
                let seed = rnd(cell(column), 5);
                let tail = 5. + 15. * size;
                let head = (t * (0.18 + 0.26 * seed) + seed * 3.).rem_euclid(1.) * (HEIGHT + tail);
                let above = head - at.y;
                let trail = if above >= 0. {
                    (1. - above / tail).max(0.)
                } else {
                    band(above, 0.8)
                };
                let glyph = rnd(
                    cell(column),
                    cell(at.y / 1.5).wrapping_add(cell(t * 5.).wrapping_mul(31)),
                );
                (0.5 * trail.powi(6), trail.powf(1.4) * (0.55 + 0.45 * glyph))
            }
            Self::Beams => {
                let mut brightest = (0., 0.);
                for (i, side) in [-1.3_f32, 0., 1.3].into_iter().enumerate() {
                    let i = i as f32;
                    let tilt = 0.85 * (t * (1.1 + 0.27 * i) + i * 2.1).sin();
                    let (s, c) = tilt.sin_cos();
                    let off = (x - side) * c + (y - 1.25) * s;
                    let glow = band(off, 0.16 * size) + 0.22 * band(off, 0.6 * size);
                    if glow > brightest.1 {
                        brightest = (i * 0.25, glow.min(1.));
                    }
                }
                brightest
            }
            Self::Mosaic => {
                let wide = 5.5 * size;
                let tile = cell(at.x / wide)
                    .wrapping_mul(97)
                    .wrapping_add(cell(at.y / wide));
                let turn = t * 0.55 + rnd(tile, 1);
                let (n, part) = (cell(turn), turn.rem_euclid(1.));
                let blend = part * part * (3. - 2. * part);
                let mix = |salt: u32| {
                    let (from, to) = (
                        rnd(tile, n.wrapping_add(salt)),
                        rnd(tile, n.wrapping_add(salt + 1)),
                    );
                    from + (to - from) * blend
                };
                (mix(3), 0.25 + 0.75 * mix(4001))
            }
            Self::Spotlights => {
                let mut brightest = (0., 0.);
                for i in 0..4 {
                    let i = i as f32;
                    let tilt = 0.7 * (t * (0.9 + 0.2 * i) + i * 1.7).sin();
                    let (s, c) = tilt.sin_cos();
                    let (dx, dy) = (x + 1.35 - 0.9 * i, y + 1.2);
                    let depth = dy * c - dx * s;
                    let glow = band(
                        dx * c + dy * s,
                        (0.08 + 0.3 * level) * size * depth.max(0.2),
                    );
                    if glow > brightest.1 {
                        brightest = (i * 0.22, glow);
                    }
                }
                brightest
            }
            Self::Orb => {
                let core = (0.2 + 0.85 * level) * size;
                let radius = far(x, y);
                let flare = wave(y.atan2(x) * 7. - 3. * t);
                let glow = band(radius, core) + 0.6 * flare * band(radius - core, 0.4 * size);
                (radius * 0.45 + 0.1 * flare, glow.min(1.))
            }
        };
        profile
            .background
            .mix(paint(Inks::from(profile), hue), opacity * level)
            .scale(profile.brightness)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(mode: Ambient, profile: &SyncProfile, level: f32) -> Vec<Rgb> {
        (0..5)
            .flat_map(|i| {
                (0..48).map(move |j| {
                    let at = Point {
                        x: j as f32 * WIDTH / 47.,
                        y: 7. + i as f32 * 5.,
                    };
                    mode.sample(profile, at, i as f32 * 1.3, level)
                })
            })
            .collect()
    }

    #[test]
    fn all_patterns_are_distinct_reversible_and_keep_the_background() {
        let profile = SyncProfile {
            background: Rgb(0, 55, 13),
            brightness: 1.,
            ..Default::default()
        };
        let mut gallery = Vec::new();
        for &(mode, _) in Ambient::GROUPS.into_iter().flatten() {
            let colors = samples(mode, &profile, 1.);
            assert!(!gallery.contains(&colors), "{mode:?}");
            for other in [
                SyncProfile {
                    reverse: true,
                    ..profile
                },
                SyncProfile {
                    size: 0.,
                    ..profile
                },
                SyncProfile {
                    background: Rgb::default(),
                    ..profile
                },
                SyncProfile {
                    accent: Rgb::default(),
                    ..profile
                },
            ] {
                assert!(colors != samples(mode, &other, 1.), "{mode:?} {other:?}");
            }
            gallery.push(colors);
        }
        assert_eq!(gallery.len(), 24);
    }

    #[test]
    fn audio_patterns_fade_to_the_dimmed_background_in_silence() {
        let profile = SyncProfile {
            background: Rgb(10, 40, 100),
            brightness: 0.5,
            ..Default::default()
        };
        for (index, group) in Ambient::GROUPS.iter().enumerate() {
            for &(mode, _) in *group {
                assert_eq!(mode.audio(), index == 2);
                let quiet = samples(mode, &profile, 0.);
                if mode.audio() {
                    assert!(quiet.iter().all(|c| *c == Rgb(5, 20, 50)));
                } else {
                    assert_eq!(quiet, samples(mode, &profile, 1.));
                }
            }
        }
    }
}
