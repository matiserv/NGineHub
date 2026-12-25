//! Wzory liczone na całej powierzchni biurka. Do wyznaczenia koloru
//! wystarczają położenie diody, wspólny zegar i ewentualnie poziom audio.
use super::{Point, SyncProfile, speed_factor};
use crate::config::{Lighting, Rgb};
use crate::effects::paint;
use crate::layout::{HEIGHT, WIDTH};
use crate::noise::rnd;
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
}

fn wave(angle: f32) -> f32 {
    0.5 + 0.5 * angle.cos()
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
        ],
        &[
            (Self::Kaleidoscope, "Kalejdoskop"),
            (Self::Orbits, "Orbity"),
            (Self::Helix, "Podwójna helisa"),
            (Self::Tunnel, "Tunel świetlny"),
        ],
        &[
            (Self::VuMeter, "Wskaźnik VU"),
            (Self::SoundWave, "Fala dźwięku"),
            (Self::Resonance, "Rezonans"),
            (Self::Petals, "Płatki"),
        ],
    ];

    pub fn audio(self) -> bool {
        matches!(
            self,
            Self::VuMeter | Self::SoundWave | Self::Resonance | Self::Petals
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
                let sun = dx.hypot(dy) / size;
                let moon = (dx - 0.46 * (1.4 * t).sin()).hypot(dy - 0.2 * t.cos()) / size;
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
                (seed, band(dx.hypot(dy), 0.36) * wave(angle * 2.))
            }
            Self::Kaleidoscope => {
                let mirror = (y.atan2(x) * 6. - t).cos();
                let shard = x.hypot(y) * 7. / size + t;
                (mirror * 0.3 + shard / TAU, wave(shard + 3. * mirror))
            }
            Self::Orbits => {
                let angle = y.atan2(u);
                let radius = u.hypot(y);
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
                let radius = x.hypot(y) / size;
                let rings = wave(10. * radius - 3. * t);
                (radius * 0.5 + level * 0.2, rings.powi(2))
            }
            Self::Petals => {
                let angle = y.atan2(x) * 5. - t;
                let edge = (0.3 + 0.85 * level) * size * (0.5 + 0.6 * angle.cos());
                let radius = x.hypot(y);
                (radius * 0.4 + t * 0.04, band(radius - edge, 0.35 * size))
            }
        };
        let light = Lighting {
            color: profile.color,
            accent: profile.accent,
            palette: profile.palette,
            ..Default::default()
        };
        profile
            .background
            .mix(paint(&light, hue), opacity * level)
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
        assert_eq!(gallery.len(), 12);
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
