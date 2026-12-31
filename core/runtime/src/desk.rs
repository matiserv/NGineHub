//! Jeden układ współrzędnych w jednostkach klawisza (ok. 19 mm).
//! Integracja przekazuje współrzędne strefy, nigdy indeks LED innego modelu.
use crate::config::Rgb;
use crate::layout::Layout;
use crate::moment::Spark;

mod ambient;
pub mod catalogue;
mod favorites;
mod input;
pub(crate) mod local;
pub use local::LocalEffect;
pub mod media;
#[cfg(windows)]
mod mouse;
mod patterns;
mod route;
pub use route::Route;
pub mod script;
pub mod studio;
mod sync;
pub use crate::tempo::factor as speed_factor;
pub use ambient::Ambient;
pub use favorites::Favorites;
pub use input::{DeskInput, test_mouse};
pub use patterns::{Backdrop, Impact};
pub use sync::{ProfileCache, Sampler, SyncClock, SyncFrame, SyncMode, SyncProfile, test_wave};

/// Liczba szerokości klawisza na sekundę, wspólna dla silników i podglądu.
pub const WAVE_SPEED: f32 = 28.0;
/// Czas na pokonanie przekątnej obszaru 64 × 36 wraz z szerokością fali.
pub const RIPPLE_LIFETIME: f32 = 2.8;

pub fn hint() -> &'static str {
    crate::t!("hub.desk.hint")
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Początek w jednostkach mapy. Różne integracje widzą tę samą geometrię.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impulse {
    pub origin: Point,
    pub age: f32,
}

impl Impulse {
    pub fn key(layout: &Layout, spark: &Spark) -> Self {
        Self {
            origin: layout.keyboard(spark.x, spark.y),
            age: spark.age,
        }
    }
}

/// Punkt diody jest już na biurku, a naciśnięcia są lokalne dla klawiatury.
pub fn wave(layout: &Layout, at: Point, events: &[Spark], color: Rgb) -> Rgb {
    wave_on(layout, at, events, color, Rgb::default())
}

pub fn wave_on(layout: &Layout, at: Point, events: &[Spark], color: Rgb, background: Rgb) -> Rgb {
    on_background(wave_level(layout, at, events), color, background)
}

fn on_background(level: f32, color: Rgb, background: Rgb) -> Rgb {
    if background == Rgb::default() {
        color.scale(0.04 + level * 0.96)
    } else {
        background.mix(color, level)
    }
}

pub fn wave_level(layout: &Layout, at: Point, events: &[Spark]) -> f32 {
    strength(at, events.iter().map(|event| Impulse::key(layout, event)))
}

pub fn ripple(at: Point, events: &[Impulse], color: Rgb, background: Rgb) -> Rgb {
    on_background(strength(at, events.iter().copied()), color, background)
}

fn strength(at: Point, events: impl Iterator<Item = Impulse>) -> f32 {
    let mut level = 0.0_f32;
    for event in events.filter(|e| (0.0..RIPPLE_LIFETIME).contains(&e.age)) {
        let distance = crate::effects::far(at.x - event.origin.x, at.y - event.origin.y);
        let edge = (distance - WAVE_SPEED * event.age).abs();
        level = level.max(1.0 - edge / 3.5);
    }
    level
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{Effect, Lighting},
        effects,
        keys::Key,
        layout::{Element, HEIGHT, WIDTH},
        moment::{Input, Moment},
    };
    use std::collections::BTreeMap;

    #[test]
    fn shared_wave_arrives_at_identical_mice_at_different_times() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "first", "Rival 5 #1");
        layout.assign(Element::Mouse, "second", "Rival 5 #2");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.move_to(second, 58., 28.5);
        let point = layout.instance_point(Element::Mouse, Some("first"), 0.5, 0.5);
        let key = layout.keyboard(3., 2.);
        let age = (point.x - key.x).hypot(point.y - key.y) / WAVE_SPEED;
        let profile = SyncProfile {
            speed: 0.5,
            mode: SyncMode::Desk,
            ..Default::default()
        };
        let spark = Spark {
            x: 3.,
            y: 2.,
            seed: 1,
            age: age / speed_factor(profile.speed),
        };
        let frame = SyncFrame::new(profile, layout, vec![spark], 0);
        let first = frame.instance_color(Element::Mouse, Some("first"), 0.5);
        let second = frame.instance_point(Element::Mouse, Some("second"), 0.5, 0.5);
        assert!(first.0 > second.0);
    }

    #[test]
    fn moving_the_mouse_changes_arrival_time_without_changing_the_key() {
        let mut clock = Moment::default();
        let light = Lighting {
            effect: Effect::Desk,
            color: Rgb(255, 0, 0),
            ..Default::default()
        };
        clock.presses.push(Spark {
            x: 3.0,
            y: 2.0,
            age: 12.0 / WAVE_SPEED,
            seed: 1,
        });
        let mouse = |now: &Moment| effects::zones(&light, now, &[0.4]).unwrap()[0];
        assert!(mouse(&clock).0 < 20);
        let key = clock.layout.keyboard(3.0, 2.0);
        let initial = clock.layout.strip(Element::Mouse, 0.4);
        let offset = clock.layout.get(Element::Mouse).y - initial.y;
        clock
            .layout
            .move_to(Element::Mouse, key.x + 12.0, key.y + offset);
        assert_eq!(mouse(&clock), light.color);
        clock.presses[0].age = (initial.x - key.x).hypot(initial.y - key.y) / WAVE_SPEED;
        assert!(mouse(&clock).0 < 20);
        clock.presses[0].age = 0.0;
        assert_eq!(
            wave(&clock.layout, key, &clock.presses, light.color),
            light.color
        );
    }

    #[test]
    fn mousepad_and_mouse_use_their_own_positions_relative_to_the_keyboard() {
        let mut clock = Moment::default();
        let light = Lighting {
            effect: Effect::Desk,
            color: Rgb(255, 0, 0),
            ..Default::default()
        };
        clock.layout.move_to(Element::Keyboard, 19.0, 15.0);
        let w = clock.layout.keyboard(3.0, 2.0);
        clock.layout.move_to(Element::Mousepad, w.x + 14.0, w.y);
        clock.presses.push(Spark {
            x: 3.0,
            y: 2.0,
            age: 0.5,
            seed: 1,
        });
        let sample = |element| effects::zones_for(element, &light, &clock, &[0.5]).unwrap()[0];
        assert_eq!(sample(Element::Mousepad), light.color);
        assert!(sample(Element::Mouse).0 < 20);
    }

    #[test]
    fn wave_reaches_the_opposite_corner_before_expiring() {
        let mut layout = Layout::default();
        layout.move_to(Element::Keyboard, 0.0, 0.0);
        let target = Point {
            x: WIDTH,
            y: HEIGHT,
        };
        let age = target.x.hypot(target.y) / WAVE_SPEED;
        let spark = Spark {
            x: 0.0,
            y: 0.0,
            age,
            seed: 1,
        };
        let color = Rgb(255, 0, 0);
        assert_eq!(wave(&layout, target, &[spark], color), color);
        assert!(age < RIPPLE_LIFETIME);
    }

    #[test]
    fn w_hits_keyboard_then_mouse_in_a_second_integration() {
        let mut clock = Moment::default();
        let press = Input {
            down: |k: &Key| k.hid == 26,
            click: false,
            spectrum: vec![],
            cooling: 0.4,
        };
        let light = Lighting {
            effect: Effect::Desk,
            color: Rgb(255, 0, 0),
            ..Default::default()
        };
        clock.step(0.01, press);
        let keys = effects::keys(&light, &BTreeMap::new(), &clock, true).unwrap();
        assert_eq!(keys.iter().find(|k| k.0 == 26).unwrap().1, light.color);
        let mouse = clock.layout.strip(Element::Mouse, 0.4);
        let w = clock.layout.keyboard(3.0, 2.0);
        assert!(mouse.x > w.x);
        let distance = (mouse.x - w.x).hypot(mouse.y - w.y);
        assert!(wave(&clock.layout, mouse, &clock.presses, light.color).0 < 20);
        for (elapsed, expected) in [(distance / WAVE_SPEED, true), (0.4, false)] {
            clock.step(
                elapsed,
                Input {
                    down: |_: &Key| false,
                    click: false,
                    spectrum: vec![],
                    cooling: 0.4,
                },
            );
            let other = wave(&clock.layout, mouse, &clock.presses, light.color);
            assert_eq!(other.0 > 240, expected);
            assert_eq!(effects::zones(&light, &clock, &[0.4]).unwrap()[0], other);
        }
    }
}
