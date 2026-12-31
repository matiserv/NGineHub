//! Raporty wyjściowe. Układ pól jest ten sam przez kabel i Bluetooth, zmienia
//! się tylko początek i suma kontrolna.

use std::sync::atomic::{AtomicU8, Ordering};

use ngine_core::{
    config::Rgb,
    device::{Hand, Setting, Settings, TriggerPart, Value},
    t,
};

use super::{FULL, Kind};

/// Pierwszy bajt sumy: nagłówek, który Bluetooth dokłada do raportu.
pub const INPUT: u8 = 0xa1;
const OUTPUT: u8 = 0xa2;
/// Raport przez Bluetooth razem z sumą.
const RADIO: usize = 78;

/// CRC-32 z nagłówkiem, zapisane od najmłodszego bajtu.
pub fn crc(header: u8, report: &[u8]) -> [u8; 4] {
    let mut sum = u32::MAX;
    for byte in std::iter::once(&header).chain(report) {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            let low = sum & 1;
            sum = sum >> 1 ^ (0xedb8_8320 & low.wrapping_neg());
        }
    }
    (!sum).to_le_bytes()
}

/// Efekt spustu z oficjalnego zestawu. Trybów serwisowych tu nie ma, bo
/// potrafią zablokować spust do użycia przycisku reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Effect {
    Off,
    Feedback,
    Weapon,
    Vibration,
}

impl Effect {
    pub const ALL: [Self; 4] = [Self::Off, Self::Feedback, Self::Weapon, Self::Vibration];

    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.get(number as usize).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => t!("pad.effect.off"),
            Self::Feedback => t!("pad.effect.feedback"),
            Self::Weapon => t!("pad.effect.weapon"),
            Self::Vibration => t!("pad.effect.vibration"),
        }
    }
}

/// Jedenaście bajtów efektu. `None`, gdy brakuje któregoś ustawienia.
pub fn trigger(settings: &Settings, hand: Hand) -> Option<[u8; 11]> {
    let number = |part| settings.number(Setting::Trigger(hand, part));
    let effect = Effect::from_number(number(TriggerPart::Effect)?)?;
    let mut data = [0; 11];
    if effect == Effect::Off {
        data[0] = 0x05;
        return Some(data);
    }
    let start = number(TriggerPart::Start)?.min(9);
    let strength = number(TriggerPart::Strength)?.clamp(1, 8) - 1;
    // Dziesięć stref skoku i po trzy bity siły na każdą.
    let zones: u16 = (start..=9).map(|zone| 1 << zone).sum();
    let force: u32 = (start..=9).map(|zone| strength << (3 * zone)).sum();
    match effect {
        Effect::Off => {}
        Effect::Weapon => {
            let start = start.clamp(2, 7);
            let end = number(TriggerPart::End)?.clamp(start + 1, 8);
            data[0] = 0x25;
            data[1..3].copy_from_slice(&(1_u16 << start | 1 << end).to_le_bytes());
            data[3] = strength as u8;
        }
        Effect::Feedback | Effect::Vibration => {
            data[0] = 0x21;
            data[1..3].copy_from_slice(&zones.to_le_bytes());
            data[3..7].copy_from_slice(&force.to_le_bytes());
            if effect == Effect::Vibration {
                data[0] = 0x26;
                data[9] = number(TriggerPart::Frequency)?.clamp(1, 255) as u8;
            }
        }
    }
    Some(data)
}

/// Zmiany do wysłania. Puste pole nie ma flagi, więc pad zostawia je w spokoju.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Output {
    motors: Option<(u8, u8)>,
    /// Nowe oprogramowanie DualSense ma dokładniejsze wibracje pod inną flagą.
    is_new_vibration: bool,
    light: Option<Rgb>,
    takes_lights: bool,
    players: Option<u8>,
    mute: Option<u8>,
    /// O ile ósmych osłabić wibracje i efekty spustów.
    reduction: Option<(u8, u8)>,
    triggers: [Option<[u8; 11]>; 2],
}

impl Output {
    pub fn motors(strong: u8, weak: u8, is_new_vibration: bool) -> Self {
        Self {
            motors: Some((strong, weak)),
            is_new_vibration,
            ..Self::default()
        }
    }

    pub fn take_lights() -> Self {
        Self {
            takes_lights: true,
            ..Self::default()
        }
    }

    pub fn new(kind: Kind, after: &Settings, changed: &[Setting]) -> Option<Self> {
        let has = |setting| changed.contains(&setting);
        let mut output = Self::default();
        if has(Setting::LightBar) {
            let Some(Value::Colour(colour)) = after.value(Setting::LightBar) else {
                return None;
            };
            output.light = Some(colour);
        }
        if !kind.is_dualsense() {
            return Some(output);
        }
        if has(Setting::PlayerLights) {
            // Środkowe lampki dla nieparzystych, a bit 5 pomija przenikanie.
            const PLAYERS: [u8; 6] = [0x00, 0x04, 0x0a, 0x15, 0x1b, 0x1f];
            let player = after.number(Setting::PlayerLights)? as usize;
            output.players = Some(PLAYERS.get(player)? | 0x20);
        }
        if has(Setting::MuteLight) {
            output.mute = Some(after.number(Setting::MuteLight)?.min(2) as u8);
        }
        if has(Setting::VibrationStrength) || has(Setting::TriggerForce) {
            let less = |setting| Some((FULL - after.number(setting)?.clamp(1, FULL)) as u8);
            output.reduction = Some((
                less(Setting::VibrationStrength)?,
                less(Setting::TriggerForce)?,
            ));
        }
        for (place, hand) in [Hand::Left, Hand::Right].into_iter().enumerate() {
            let is_changed =
                |setting: &Setting| matches!(setting, Setting::Trigger(side, _) if *side == hand);
            if changed.iter().any(is_changed) {
                output.triggers[place] = Some(trigger(after, hand)?);
            }
        }
        Some(output)
    }

    fn dualsense(&self) -> [u8; 47] {
        let mut data = [0; 47];
        if let Some((strong, weak)) = self.motors {
            match self.is_new_vibration {
                true => {
                    data[0] |= 0x02;
                    data[38] |= 0x04;
                }
                false => data[0] |= 0x03,
            }
            data[2] = weak;
            data[3] = strong;
        }
        for (side, flag, start) in [(0, 0x08, 21), (1, 0x04, 10)] {
            if let Some(effect) = self.triggers[side] {
                data[0] |= flag;
                data[start..start + 11].copy_from_slice(&effect);
            }
        }
        if let Some(mute) = self.mute {
            data[1] |= 0x01;
            data[8] = mute;
        }
        if let Some(Rgb(r, g, b)) = self.light {
            data[1] |= 0x04;
            data[44..].copy_from_slice(&[r, g, b]);
        }
        if let Some(players) = self.players {
            data[1] |= 0x10;
            data[43] = players;
        }
        if let Some((motors, triggers)) = self.reduction {
            data[1] |= 0x40;
            data[36] = triggers << 4 | motors;
        }
        if self.takes_lights {
            data[38] |= 0x02;
            data[41] = 0x02;
        }
        data
    }

    pub fn dualsense_usb(&self) -> Vec<u8> {
        [&[0x02][..], &self.dualsense()].concat()
    }

    pub fn dualsense_radio(&self) -> Vec<u8> {
        /// Pad odrzuca powtórzony numer jako tę samą paczkę.
        static NUMBER: AtomicU8 = AtomicU8::new(0);
        let number = NUMBER.fetch_add(0x10, Ordering::Relaxed);
        radio(&[0x31, number, 0x10], &self.dualsense())
    }

    /// Część wspólna DualShocka 4, od flag do czasów migania.
    fn dualshock(&self) -> [u8; 10] {
        let mut data = [0; 10];
        if let Some((strong, weak)) = self.motors {
            data[0] |= 0x01;
            data[3] = weak;
            data[4] = strong;
        }
        if let Some(Rgb(r, g, b)) = self.light {
            data[0] |= 0x02;
            data[5..8].copy_from_slice(&[r, g, b]);
        }
        data
    }

    pub fn dualshock_usb(&self) -> Vec<u8> {
        let mut report = [&[0x05][..], &self.dualshock()].concat();
        report.resize(32, 0);
        report
    }

    pub fn dualshock_radio(&self) -> Vec<u8> {
        // Dane HID z sumą i zwykły odstęp raportów, czyli 4 ms.
        const CONTROL: u8 = 0x80 | 0x40 | 4;
        radio(&[0x11, CONTROL, 0], &self.dualshock())
    }
}

fn radio(start: &[u8], common: &[u8]) -> Vec<u8> {
    let mut report = [start, common].concat();
    report.resize(RADIO - 4, 0);
    let sum = crc(OUTPUT, &report);
    report.extend(sum);
    report
}
