//! NGine provider extensions. Stock LGS clients may send the individual
//! lighting updates directly. Animations never change the saved snapshots.
use super::{MONO, NAME, PER_KEY, RGB, Rgb, Scene, cell, color, words};
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, time::Instant};

const FLASH: u32 = 0x4e47_0001;
const PULSE: u32 = 0x4e47_0002;
const STOP: u32 = 0x4e47_0003;
const FLASH_KEY: u32 = 0x4e47_0004;
const PULSE_KEY: u32 = 0x4e47_0005;
const STOP_KEY: u32 = 0x4e47_0006;

enum Mode {
    Flash,
    Pulse,
    Ramp(Rgb),
}

struct Effect {
    start: Instant,
    duration: u32,
    interval: u32,
    color: Rgb,
    mode: Mode,
}

impl Effect {
    fn new(start: Instant, duration: u32, interval: u32, color: Rgb, mode: Mode) -> Result<Self> {
        ensure!(
            duration <= i32::MAX as u32 && (1..=i32::MAX as u32).contains(&interval),
            "invalid LED effect timing"
        );
        Ok(Self {
            start,
            duration,
            interval,
            color,
            mode,
        })
    }

    fn sample(&self, now: Instant) -> Option<(Rgb, f32)> {
        let ms = now.saturating_duration_since(self.start).as_millis();
        if self.duration != 0 && ms >= u128::from(self.duration) {
            return None;
        }
        let phase = (ms % u128::from(self.interval)) as f32 / self.interval as f32;
        Some(match self.mode {
            Mode::Flash => (self.color, if phase < 0.5 { 1. } else { 0. }),
            Mode::Pulse => (self.color, 1. - (phase * 2. - 1.).abs()),
            Mode::Ramp(from) => (from.mix(self.color, phase), 1.),
        })
    }
}

#[derive(Default)]
pub(super) struct Effects {
    global: Option<(u32, Effect)>,
    // At most one entry per physical position in the 21 × 6 bitmap.
    keys: BTreeMap<usize, Effect>,
}

impl Effects {
    pub(super) fn active(&self) -> bool {
        self.global.is_some() || !self.keys.is_empty()
    }

    pub(super) fn apply(
        &mut self,
        command: u32,
        body: &[u8],
        target: u32,
        now: Instant,
    ) -> Result<bool> {
        match command {
            FLASH | PULSE => {
                let [r, g, b, ms, interval] = words(body)?;
                let mode = if command == FLASH {
                    Mode::Flash
                } else {
                    Mode::Pulse
                };
                let effect = Effect::new(now, ms, interval, color(r, g, b)?, mode)?;
                if target == 0 {
                    return Ok(false);
                }
                self.global = Some((target, effect));
            }
            STOP => {
                ensure!(body.is_empty(), "unexpected LED stop data");
                return Ok(self.global.take().is_some());
            }
            FLASH_KEY | PULSE_KEY => {
                let (id, effect) = if command == FLASH_KEY {
                    let [id, r, g, b, ms, interval] = words(body)?;
                    (
                        id,
                        Effect::new(now, ms, interval, color(r, g, b)?, Mode::Flash)?,
                    )
                } else {
                    let [id, r, g, b, r2, g2, b2, ms, repeat] = words(body)?;
                    ensure!(repeat <= 1, "invalid LED pulse repeat");
                    let duration = if repeat == 1 { 0 } else { ms };
                    (
                        id,
                        Effect::new(
                            now,
                            duration,
                            ms,
                            color(r2, g2, b2)?,
                            Mode::Ramp(color(r, g, b)?),
                        )?,
                    )
                };
                let Some(i) = cell(NAME, id).filter(|_| target & PER_KEY != 0) else {
                    return Ok(false);
                };
                self.keys.insert(i, effect);
            }
            STOP_KEY => {
                let [id] = words(body)?;
                return Ok(cell(NAME, id).and_then(|i| self.keys.remove(&i)).is_some());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn draw(&mut self, scene: &mut Scene, now: Instant) {
        if let Some((target, effect)) = &self.global {
            if let Some((rgb, strength)) = effect.sample(now) {
                scene.tint(*target, rgb, strength);
            } else {
                self.global = None;
            }
        }
        self.keys.retain(|&i, effect| {
            let Some((rgb, strength)) = effect.sample(now) else {
                return false;
            };
            if strength > 0. {
                scene.keys()[i] = rgb;
            }
            true
        });
    }
}

impl Scene {
    fn tint(&mut self, target: u32, color: Rgb, strength: f32) {
        if strength == 0. {
            return;
        }
        if strength == 1. {
            self.fill(target, color);
            return;
        }
        let tint = |c: &mut Rgb| *c = c.mix(color, strength);
        if target & PER_KEY != 0 {
            self.keys().iter_mut().for_each(tint);
        }
        if target & RGB != 0 {
            tint(self.rgb.get_or_insert_default());
            self.zones.iter_mut().flatten().flatten().for_each(tint);
        }
        if target & MONO != 0 {
            tint(self.mono.get_or_insert_default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ALL, Decoder, FILL, INIT};
    use super::*;
    use std::time::Duration;

    fn body(data: &[u32]) -> Vec<u8> {
        data.iter().copied().flat_map(u32::to_le_bytes).collect()
    }

    #[test]
    fn global_and_per_key_flash_restore_the_latest_static_scene() {
        let mut d = Decoder::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        d.packet(FILL, &body(&[0, 0, 100])).unwrap();
        d.effects
            .apply(FLASH, &body(&[100, 0, 0, 200, 100]), ALL, start)
            .unwrap();
        d.effects
            .apply(FLASH_KEY, &body(&[17, 0, 100, 0, 100, 100]), PER_KEY, start)
            .unwrap();
        let first = d.animate(at(0)).unwrap();
        assert_eq!(first.led_key(26), Some(Rgb(0, 255, 0)));
        assert_eq!(first.zone_color(1, 0.), Some(Rgb(255, 0, 0)));
        assert_eq!(d.animate(at(50)).unwrap().led_key(26), Some(Rgb(0, 0, 255)));
        assert_eq!(
            d.animate(at(100)).unwrap().led_key(26),
            Some(Rgb(255, 0, 0))
        );
        d.apply(FILL, &body(&[100, 100, 100])).unwrap();
        assert_eq!(
            d.animate(at(200)).unwrap().led_key(26),
            Some(Rgb(255, 255, 255))
        );
        assert!(!d.animating());
        assert!(d.animate(at(250)).is_none());
    }

    #[test]
    fn continuous_pulses_stop_independently_and_reinitialization_clears_effects() {
        let mut d = Decoder::default();
        let start = Instant::now();
        d.packet(FILL, &body(&[0, 0, 0])).unwrap();
        d.effects
            .apply(PULSE, &body(&[100, 0, 0, 0, 200]), RGB, start)
            .unwrap();
        d.effects
            .apply(
                PULSE_KEY,
                &body(&[17, 0, 100, 0, 0, 0, 100, 100, 1]),
                ALL,
                start,
            )
            .unwrap();
        let half = d.animate(start + Duration::from_millis(2050)).unwrap();
        assert_eq!(half.zone_color(1, 0.), Some(Rgb(128, 0, 0)));
        assert_eq!(half.led_key(26), Some(Rgb(0, 128, 128)));
        assert_eq!(half.led_key(4), Some(Rgb::default()));
        assert!(d.apply(STOP, &[]).unwrap());
        assert!(!d.apply(STOP, &[]).unwrap());
        assert!(d.animating());
        assert!(!d.apply(STOP_KEY, &body(&[1])).unwrap());
        let stopped = d.packet(STOP_KEY, &body(&[17])).unwrap().unwrap();
        assert_eq!(stopped.led_key(26), Some(Rgb::default()));
        assert!(!d.animating());
        d.packet(FLASH, &body(&[100, 0, 0, 0, 100])).unwrap();
        d.packet(INIT, &[]).unwrap();
        assert!(!d.animating());
    }

    #[test]
    fn bad_parameters_cannot_start_a_timer() {
        let mut d = Decoder::default();
        for (command, data) in [
            (FLASH, vec![1, 2, 3, 10, 0]),
            (PULSE, vec![1, 2, 3, u32::MAX, 100]),
            (PULSE_KEY, vec![17, 1, 2, 3, 4, 5, 6, 100, 2]),
            (PULSE_KEY, vec![17, 1, 2, 3, 4, 5, 6, 0, 1]),
            (FLASH_KEY, vec![17, 101, 2, 3, 10, 100]),
            (STOP, vec![17]),
            (STOP_KEY, vec![]),
        ] {
            assert!(d.packet(command, &body(&data)).is_err());
            assert!(!d.animating());
        }
    }
}
