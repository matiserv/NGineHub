//! Stan, który zgłosiło urządzenie albo Windows.

use crate::audio::Level;
use crate::devices::{Charge, Noise, Polar};
use crate::protocol::Change;

/// `None` oznacza, że urządzenie jeszcze tego nie podało.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub muted: Option<bool>,
    pub polar: Option<Polar>,
    pub high_pass: Option<bool>,
    pub sidetone: Option<bool>,
    pub voice_prompts: Option<bool>,
    /// Bramka szumów mikrofonu.
    pub gate: Option<bool>,
    /// Minuty bezczynności, po których słuchawki się wyłączą.
    pub auto_off: Option<u16>,
    pub noise: Option<Noise>,
    pub gain: Option<Level>,
    pub volume: Option<Level>,
    pub battery: Option<u8>,
    pub charge: Charge,
}

impl State {
    /// Zwraca `false`, gdy raport tylko powtarza znany stan.
    pub fn update(&mut self, change: Change) -> bool {
        let before = *self;
        match change {
            // O zasięgu decyduje sposób połączenia, więc pilnuje go hub.
            Change::Awake(_) => {}
            Change::Muted(muted) => self.muted = Some(muted),
            Change::Polar(polar) => self.polar = Some(polar),
            Change::HighPass(on) => self.high_pass = Some(on),
            Change::Battery(percent) => self.battery = Some(percent),
            Change::Charge(charge) => self.charge = charge,
            Change::Sidetone(on) => self.sidetone = Some(on),
            Change::VoicePrompts(on) => self.voice_prompts = Some(on),
            Change::Gate(on) => self.gate = Some(on),
            Change::AutoOff(minutes) => self.auto_off = Some(minutes),
            Change::Noise(noise) => self.noise = Some(noise),
            Change::Gain(level) => self.gain = level,
            Change::Volume(level) => self.volume = level,
        }
        *self != before
    }

    /// Mikrofon milczy, jeśli wyciszono go w urządzeniu albo w Windows.
    pub fn silent(&self) -> bool {
        self.muted == Some(true) || self.gain.is_some_and(|gain| gain.muted)
    }
}
