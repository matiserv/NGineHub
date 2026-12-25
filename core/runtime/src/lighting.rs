//! Prosty profil diod z modulacją jasności i falą.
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
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            mode: Mode::Device,
            brightness: 1.0,
            speed: 0.4,
            color: [255, 0, 0],
        }
    }
}

impl Lighting {
    /// Kolor w chwili `t` (w sekundach). `phase` to położenie na fali.
    pub fn at(&self, t: f32, phase: f32, color: bool) -> Color {
        let period = 6.0 - 5.2 * self.speed;
        let wave = |shift: f32| 0.5 - 0.5 * ((t / period + shift) * TAU).cos();
        let level = match self.mode {
            Mode::Device | Mode::Desk | Mode::Off => 0.0,
            Mode::Solid => 1.0,
            Mode::Breathe => wave(0.0),
            Mode::Wave => wave(phase),
        };
        let color = if color { self.color } else { [255, 0, 0] };
        color.map(|part| (part as f32 * level * self.brightness).round() as u8)
    }
}
