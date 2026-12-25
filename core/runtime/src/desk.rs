//! Jeden układ współrzędnych w jednostkach klawisza (ok. 19 mm).
//! Integracja przekazuje współrzędne strefy, nigdy indeks LED innego modelu.
use crate::config::Rgb;
use crate::layout::Layout;
use crate::moment::Spark;

/// Liczba szerokości klawisza na sekundę, wspólna dla silników i podglądu.
pub const WAVE_SPEED: f32 = 28.0;
/// Czas na pokonanie przekątnej obszaru 64 × 36 wraz z szerokością fali.
pub const RIPPLE_LIFETIME: f32 = 2.8;

pub fn hint() -> &'static str {
    crate::t!("hub.desk.hint")
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Punkt diody jest już na biurku, a naciśnięcia są lokalne dla klawiatury.
pub fn wave(layout: &Layout, at: Point, events: &[Spark], color: Rgb) -> Rgb {
    let mut level = 0.0_f32;
    for event in events
        .iter()
        .filter(|e| (0.0..RIPPLE_LIFETIME).contains(&e.age))
    {
        let from = layout.keyboard(event.x, event.y);
        let distance = (at.x - from.x).hypot(at.y - from.y);
        let edge = (distance - WAVE_SPEED * event.age).abs();
        level = level.max(1.0 - edge / 3.5);
    }
    color.scale(0.04 + level * 0.96)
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
        clock.layout.move_to(Element::Mouse, 34.0, 25.0);
        assert_eq!(mouse(&clock), light.color);
        clock.presses[0].age = 23.0 / WAVE_SPEED;
        assert!(mouse(&clock).0 < 20);
        clock.presses[0].age = 0.0;
        let key = clock.layout.keyboard(3.0, 2.0);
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
        // W po przesunięciu klawiatury leży w (11, 14.5).
        clock.layout.move_to(Element::Mousepad, 25.0, 14.5);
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
        assert_eq!((mouse.x - w.x, mouse.y - w.y), (23.0, 0.0));
        assert!(wave(&clock.layout, mouse, &clock.presses, light.color).0 < 20);
        for (elapsed, expected) in [(23.0 / WAVE_SPEED, true), (0.4, false)] {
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
