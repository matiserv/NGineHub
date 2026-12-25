//! Prosty profil diod z modulacją jasności i falą.
use crate::config::Rgb;
use std::f32::consts::TAU;

pub type Color = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Nic nie wysyłamy, urządzenie świeci po swojemu.
    Device,
    Solid,
    Breathe,
    Wave,
    Desk,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 6] = [
        Mode::Device,
        Mode::Solid,
        Mode::Breathe,
        Mode::Wave,
        Mode::Desk,
        Mode::Off,
    ];

    pub fn animated(self) -> bool {
        matches!(self, Mode::Breathe | Mode::Wave | Mode::Desk)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    pub mode: Mode,
    /// 0.0–1.0
    pub brightness: f32,
    /// 0.0–1.0
    pub speed: f32,
    /// Mikrofony z czerwonymi diodami go pomijają.
    pub color: Color,
    /// Barwa między impulsami. Tło nie włącza wyłączonego urządzenia.
    pub background: Color,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            mode: Mode::Device,
            brightness: 1.0,
            speed: 0.4,
            color: [255, 0, 0],
            background: [0; 3],
        }
    }
}

impl Lighting {
    /// Barwy przed zastosowaniem jasności. Diody jednobarwne są czerwone.
    pub fn palette(&self, color: bool) -> (Rgb, Rgb) {
        if !color {
            return (Rgb(255, 0, 0), Rgb::default());
        }
        let [r, g, b] = self.color;
        let [br, bg, bb] = self.background;
        (Rgb(r, g, b), Rgb(br, bg, bb))
    }

    pub fn period(&self) -> f32 {
        6.0 - 5.2 * self.speed
    }

    /// Kolor w chwili `t` (w sekundach). `phase` to położenie na fali.
    pub fn at(&self, t: f32, phase: f32, color: bool) -> Color {
        let wave = |shift: f32| 0.5 - 0.5 * ((t / self.period() + shift) * TAU).cos();
        let level = match self.mode {
            Mode::Device | Mode::Desk | Mode::Off => return [0; 3],
            Mode::Solid => 1.0,
            Mode::Breathe => wave(0.0),
            Mode::Wave => wave(phase),
        };
        let (effect, background) = self.palette(color);
        let Rgb(r, g, b) = background.mix(effect, level).scale(self.brightness);
        [r, g, b]
    }

    /// Jedna próbka całego cyklu do statycznego podglądu w panelu.
    pub fn preview(&self, progress: f32, color: bool) -> Rgb {
        if self.mode == Mode::Desk {
            let (effect, background) = self.palette(color);
            let intensity = 1.0 - (progress - 0.5).abs() * 4.0;
            let resting = if background == Rgb::default() {
                effect.scale(0.04)
            } else {
                background
            };
            return resting.mix(effect, intensity).scale(self.brightness);
        }
        let [r, g, b] = self.at(progress * self.period(), 0.0, color);
        Rgb(r, g, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_animation_moves_between_background_and_foreground_at_selected_brightness() {
        for mode in [Mode::Breathe, Mode::Wave, Mode::Desk] {
            let light = Lighting {
                mode,
                brightness: 0.5,
                color: [0, 200, 0],
                background: [0, 0, 240],
                ..Default::default()
            };
            assert_eq!(light.preview(0.0, true), Rgb(0, 0, 120));
            assert_eq!(light.preview(0.5, true), Rgb(0, 100, 0));
            assert_eq!(light.preview(1.0, true), Rgb(0, 0, 120));
        }
    }

    #[test]
    fn background_cannot_light_an_off_device_or_recolor_a_single_channel() {
        let mut light = Lighting {
            background: [255; 3],
            ..Default::default()
        };
        for mode in [Mode::Device, Mode::Off] {
            light.mode = mode;
            assert_eq!(light.at(0., 0., true), [0; 3]);
        }
        light.mode = Mode::Breathe;
        assert_eq!(light.at(0., 0., false), [0; 3]);
        assert_eq!(light.at(light.period() * 0.5, 0., false), [255, 0, 0]);
    }
}
