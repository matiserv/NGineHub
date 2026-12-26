//! Warstwa tła ma własny zegar i nie reaguje na liczbę kliknięć.
//! Przy wielu impulsach wygrywa najsilniejszy w danym punkcie mapy.
use super::{Impulse, Point, SyncProfile, WAVE_SPEED, speed_factor};
use crate::config::{Lighting, Rgb};
use crate::layout::{HEIGHT, WIDTH};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backdrop {
    #[default]
    Still,
    Gradient,
    Breath,
    Tide,
    Spectrum,
    NorthernLights,
}

impl Backdrop {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Still, "Jednolity kolor"),
        (Self::Gradient, "Gradient tła"),
        (Self::Breath, "Pulsowanie"),
        (Self::Tide, "Przypływ"),
        (Self::Spectrum, "Tęczowe tło"),
        (Self::NorthernLights, "Zorza polarna"),
    ];

    pub fn animated(self) -> bool {
        !matches!(self, Self::Still | Self::Gradient)
    }

    pub(super) fn sample(self, p: &SyncProfile, at: Point, seconds: f32) -> Rgb {
        if self == Self::Still {
            return if p.background_brightness == 1. {
                p.background
            } else {
                p.background.scale(p.background_brightness)
            };
        }
        let (x, y) = (at.x / WIDTH, at.y / HEIGHT);
        let phase = seconds * speed_factor(p.background_speed) / 10.;
        let mix = |amount| p.background.mix(p.background_accent, amount);
        let color = match self {
            Self::Still => p.background,
            Self::Gradient => mix(x),
            Self::Breath => mix(0.5 - 0.5 * (TAU * phase).cos()),
            Self::Tide => mix(0.5 + 0.5 * (TAU * (x + y * 0.35 - phase)).sin()),
            Self::Spectrum => Rgb::hue(x + y * 0.25 - phase),
            Self::NorthernLights => {
                let curtain = (TAU * (phase + x * 1.5)).sin() * 0.23 + 0.5;
                let folds = (TAU * (phase * 2. + x * 4. - y)).cos();
                mix((1. - (curtain - y).abs() * 1.6).max(0.) * (0.72 + 0.28 * folds))
            }
        };
        color.scale(p.background_brightness)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    Echo,
    Prism,
    Diamond,
    Bloom,
    Beam,
    Spiral,
    Cascade,
    Ink,
}

impl Impact {
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::Echo, "Podwójna fala"),
        (Self::Prism, "Pryzmat"),
        (Self::Diamond, "Diament"),
        (Self::Bloom, "Rozbłysk"),
        (Self::Beam, "Wstęga"),
        (Self::Spiral, "Spirala"),
        (Self::Cascade, "Kaskada"),
        (Self::Ink, "Rozlanie"),
    ];

    pub(super) fn sample(self, profile: &SyncProfile, at: Point, events: &[Impulse]) -> Rgb {
        let mut intensity = 0.0;
        let mut tint = 0.0;
        let width = 1.5 + profile.size * 5.;
        for event in events {
            let dx = at.x - event.origin.x;
            let dy = at.y - event.origin.y;
            let radius = WAVE_SPEED * event.age;
            let distance = dx.hypot(dy);
            let edge = |d: f32| (1. - (d - radius).abs() / width).max(0.);
            let trail = |d: f32, length: f32| {
                if d > radius {
                    edge(d)
                } else {
                    (1. - (radius - d) / length).max(0.)
                }
            };
            let (amount, hue) = match self {
                Self::Echo => {
                    let first = edge(distance);
                    let echo = edge(distance + 2.5 * width) * 0.7;
                    (first.max(echo), if first >= echo { 0. } else { 0.5 })
                }
                Self::Prism => (
                    trail(distance, width * 3.),
                    (radius - distance) / (width * 2.),
                ),
                Self::Diamond => (edge(dx.abs() + dy.abs()), event.age * 0.5),
                Self::Bloom => {
                    let glow = (1. - distance / (width * 2. + radius)).max(0.);
                    (glow * (1. - event.age * 0.75).max(0.), 1. - glow)
                }
                Self::Beam => (edge(dx.abs()), dy.abs() / HEIGHT + event.age * 0.25),
                Self::Spiral => {
                    let angle = dy.atan2(dx) * 3. - distance / width + event.age * 4.;
                    let rays = (0.5 + 0.5 * angle.cos()).powi(3);
                    (trail(distance, width * 6.) * rays, angle / TAU + 0.25)
                }
                Self::Cascade => {
                    let stripe = (dx / width).round();
                    (
                        trail(dy.abs() + stripe.abs() * 1.6, width * 2.),
                        stripe * 0.25,
                    )
                }
                Self::Ink => (trail(distance, 44.), distance / (8. * width)),
            };
            let amount = amount * ((super::RIPPLE_LIFETIME - event.age) * 5.).clamp(0., 1.);
            if amount > intensity {
                intensity = amount;
                tint = hue;
            }
        }
        if intensity == 0. {
            return profile.background;
        }
        let light = Lighting {
            color: profile.color,
            accent: profile.accent,
            palette: profile.palette,
            ..Default::default()
        };
        profile
            .background
            .mix(crate::effects::paint(&light, tint), intensity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        desk::{SyncFrame, SyncMode},
        layout::Layout,
    };

    #[test]
    fn impacts_are_distinct_and_all_reveal_the_underlying_animation() {
        let mut samples = Vec::new();
        for (impact, _) in Impact::ALL {
            let p = SyncProfile {
                mode: SyncMode::Impact(impact),
                backdrop: Backdrop::Tide,
                background: Rgb(0, 0, 25),
                background_accent: Rgb(0, 120, 0),
                brightness: 1.,
                ..Default::default()
            };
            let origin = Point { x: 28., y: 20. };
            let idle = SyncFrame::new(p, Layout::default(), vec![], 450);
            let expired = SyncFrame::from_impulses(
                p,
                Layout::default(),
                vec![Impulse { origin, age: 4. }],
                450,
            );
            assert_eq!(expired.at(origin), idle.at(origin));
            assert_ne!(
                idle.at(origin),
                SyncFrame::new(p, Layout::default(), vec![], 1450).at(origin)
            );
            let hit = SyncFrame::from_impulses(
                p,
                Layout::default(),
                vec![Impulse { origin, age: 0.45 }],
                450,
            );
            let colors = (0..64)
                .map(|x| {
                    hit.at(Point {
                        x: x as f32,
                        y: 23.,
                    })
                })
                .collect::<Vec<_>>();
            assert!(colors.iter().any(|c| c.0 > 0), "{impact:?}");
            assert!(!samples.contains(&colors), "{impact:?}");
            samples.push(colors);
        }
    }

    #[test]
    fn background_has_its_own_brightness_and_does_not_change_foreground() {
        for (backdrop, _) in Backdrop::ALL {
            let p = SyncProfile {
                mode: SyncMode::Desk,
                background: Rgb(140, 90, 20),
                backdrop,
                background_brightness: 0.25,
                brightness: 0.5,
                ..Default::default()
            };
            let layout = Layout::default();
            let origin = layout.keyboard(3., 2.);
            let frame =
                SyncFrame::from_impulses(p, layout.clone(), vec![Impulse { origin, age: 0. }], 0);
            assert_eq!(frame.at(origin), p.color.scale(0.5));
            let idle = SyncFrame::new(p, layout, vec![], 0).at(origin);
            assert!(idle.0 <= 32 && idle.1 <= 32 && idle.2 <= 32);
        }
    }
}
