//! Klawiatura AORUS K9 Optical (1044:7A35), której nie obsługuje OpenRGB.
//! Bajty, tempo i jasność pochodzą z nagrań USB opisanych w
//! https://github.com/Igoryok95/signalrgb-aorus-k9/blob/main/docs/protocol.md
//! Nie wiadomo, czy klawiatura zapamiętuje efekt, ani jak odczytać bieżący.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngine_core::{
    config::Rgb,
    device::{Choice, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit},
    hid::{Collection, HidDevice},
    t,
};

pub const VID: u16 = 0x1044;
pub const PID: u16 = 0x7a35;

const LIGHTING: Collection = Collection {
    vid: VID,
    pid: PID,
    interface: Some(0),
    usage_page: 0xff02,
    usage: 1,
};

const PALETTE: u8 = 0x14;
const MODE: u8 = 0x08;
const UNIFORM_COLOUR: u8 = 0x20;

/// Klawiatura potrzebuje przerwy, zanim potwierdzi polecenie.
const GUARD: Duration = Duration::from_millis(100);
const REPLY_TIME: Duration = Duration::from_millis(250);

const BLACK: Rgb = Rgb(0, 0, 0);
/// Nagrany efekt fali używa zawsze tej samej palety.
const WAVE_PALETTE: Rgb = Rgb(255, 0, 0);
const BRIGHTEST: u32 = 0x1e;
const SLOW: u8 = 8;
const FAST: u8 = 3;

/// Polecenie bez sumy kontrolnej i bez identyfikatora raportu.
type Command = [u8; 7];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Off,
    Static,
    Breathing,
    Wave,
    Ripple,
    Reactive,
}

impl Effect {
    const ALL: [Self; 6] = [
        Self::Off,
        Self::Static,
        Self::Breathing,
        Self::Wave,
        Self::Ripple,
        Self::Reactive,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Off => t!("device.light.off"),
            Self::Static => t!("device.light.static"),
            Self::Breathing => t!("device.light.breathing"),
            Self::Wave => t!("hub.effect.rainbow_wave"),
            Self::Ripple => t!("device.light.ripples"),
            Self::Reactive => t!("device.light.press_on"),
        }
    }

    /// Numer animacji działającej w klawiaturze.
    fn animation(self) -> Option<u8> {
        match self {
            Self::Off | Self::Static => None,
            Self::Breathing => Some(2),
            Self::Wave => Some(3),
            Self::Ripple => Some(6),
            Self::Reactive => Some(7),
        }
    }

    fn has_colour(self) -> bool {
        !matches!(self, Self::Off | Self::Wave)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Light {
    effect: Effect,
    brightness_percent: u32,
    fast: bool,
    colour: Rgb,
}

impl Light {
    const UNKNOWN: Self = Self {
        effect: Effect::Static,
        brightness_percent: 100,
        fast: false,
        colour: Rgb(255, 255, 255),
    };

    fn settings(self) -> Settings {
        let effects: Arc<[Choice]> = (0..)
            .zip(Effect::ALL)
            .map(|(value, effect)| Choice {
                value,
                label: effect.label(),
            })
            .collect();
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Assumed)
            .with(Setting::Effect, Input::choice(self.effect as u32, &effects));
        if self.effect.animation().is_some() {
            let brightness = Input::range(self.brightness_percent, 0..=100, 10, Unit::Percent);
            settings = settings.with(Setting::Brightness, brightness);
        }
        // Drugie tempo nagrano tylko dla fali.
        if self.effect == Effect::Wave {
            let speed = Input::range(1 + u32::from(self.fast), 1..=2, 1, Unit::Level);
            settings = settings.with(Setting::Speed, speed);
        }
        if self.effect.has_colour() {
            settings = settings.with(Setting::Colour(1), Input::Colour(self.colour));
        }
        settings
    }

    /// Ustawienia, których efekt nie pokazuje, zachowują dotychczasową wartość.
    fn changed_by(self, settings: &Settings) -> Self {
        let effect = settings.number(Setting::Effect);
        let brightness = settings.number(Setting::Brightness);
        let speed = settings.number(Setting::Speed);
        Self {
            effect: effect
                .and_then(|index| Effect::ALL.get(index as usize).copied())
                .unwrap_or(self.effect),
            brightness_percent: brightness.unwrap_or(self.brightness_percent),
            fast: speed.map_or(self.fast, |level| level == 2),
            colour: settings.colour(Setting::Colour(1)).unwrap_or(self.colour),
        }
    }

    fn commands(self) -> Vec<Command> {
        let palette = |Rgb(r, g, b)| [PALETTE, 0, 6, r, g, b, 0];
        let Some(animation) = self.effect.animation() else {
            let Rgb(r, g, b) = match self.effect {
                Effect::Off => BLACK,
                _ => self.colour,
            };
            return vec![
                palette(BLACK),
                [MODE, 0, 1, 0x0a, BRIGHTEST as u8, 6, 0],
                [UNIFORM_COLOUR, 0, 0, r, g, b, 0],
            ];
        };
        let wave = self.effect == Effect::Wave;
        let speed = if wave && self.fast { FAST } else { SLOW };
        let brightness = (self.brightness_percent * BRIGHTEST / 100) as u8;
        let direction = if wave { 2 } else { 0 };
        vec![
            palette(if wave { WAVE_PALETTE } else { self.colour }),
            [MODE, 0, animation, speed, brightness, 6, direction],
        ]
    }
}

/// Raport z identyfikatorem 0 i sumą dopełniającą bajty do FF.
fn report(command: Command) -> [u8; 9] {
    let sum = command
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    let mut report = [0; 9];
    report[1..8].copy_from_slice(&command);
    report[8] = 0xff - sum;
    report
}

trait Port {
    fn send(&mut self, report: &[u8; 9]) -> Result<(), Error>;
    /// Czeka, aż klawiatura powtórzy numer polecenia.
    fn acknowledged(&mut self, command: u8) -> Result<bool, Error>;
}

impl Port for HidDevice {
    fn send(&mut self, report: &[u8; 9]) -> Result<(), Error> {
        self.send_feature_report(report)
            .map_err(|_| Error::Unavailable)
    }

    fn acknowledged(&mut self, command: u8) -> Result<bool, Error> {
        std::thread::sleep(GUARD);
        let deadline = Instant::now() + REPLY_TIME;
        while Instant::now() < deadline {
            let mut reply = [0; 9];
            let size = self
                .get_feature_report(&mut reply)
                .map_err(|_| Error::Unavailable)?;
            if size > 1 && reply[1] == command {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(false)
    }
}

fn apply(port: &mut impl Port, light: Light) -> Result<(), Error> {
    for command in light.commands() {
        port.send(&report(command))?;
        // Zwykły kolor jest jedynym poleceniem bez potwierdzenia.
        if command[0] != UNIFORM_COLOUR && !port.acknowledged(command[0])? {
            return Err(Error::NotConfirmed);
        }
    }
    Ok(())
}

pub struct Keyboard {
    instance: String,
    /// Ostatnio ustawione światło, bo klawiatura nie podaje bieżącego.
    light: Mutex<Light>,
}

impl Keyboard {
    pub fn new(instance: String) -> Self {
        Self {
            instance,
            light: Mutex::new(Light::UNKNOWN),
        }
    }
}

impl Connection for Keyboard {
    fn read(&self) -> Result<Settings, Error> {
        Ok(self.light.lock().unwrap().settings())
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        if changed != Setting::Effect {
            return draft;
        }
        self.light.lock().unwrap().changed_by(&draft).settings()
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let mut light = self.light.lock().unwrap();
        if before != after {
            let wanted = light.changed_by(after);
            apply(&mut LIGHTING.open(&self.instance)?, wanted)?;
            *light = wanted;
        }
        Ok(light.settings())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{device::Value, trace::replay::Replay};

    #[derive(Default)]
    struct Fake {
        sent: Vec<[u8; 9]>,
        silent: bool,
    }

    impl Port for Fake {
        fn send(&mut self, report: &[u8; 9]) -> Result<(), Error> {
            self.sent.push(*report);
            Ok(())
        }

        fn acknowledged(&mut self, command: u8) -> Result<bool, Error> {
            Ok(!self.silent && self.sent.last().unwrap()[1] == command)
        }
    }

    #[test]
    fn checksum_matches_the_documented_packets() {
        assert_eq!(report([0x82, 0, 0, 0, 0, 0, 0])[8], 0x7d);
        assert_eq!(report([0x08, 0, 0x33, 0x0b, 0x1e, 1, 1])[8], 0x99);
    }

    #[test]
    fn effects_use_only_captured_values() {
        let light = |effect, fast| Light {
            effect,
            fast,
            colour: Rgb(1, 2, 3),
            ..Light::UNKNOWN
        };
        assert_eq!(
            light(Effect::Breathing, true).commands(),
            [[0x14, 0, 6, 1, 2, 3, 0], [8, 0, 2, 8, 0x1e, 6, 0]]
        );
        assert_eq!(
            light(Effect::Wave, true).commands(),
            [[0x14, 0, 6, 255, 0, 0, 0], [8, 0, 3, 3, 0x1e, 6, 2]]
        );
        assert_eq!(light(Effect::Wave, false).commands()[1][3], 8);
        assert_eq!(
            light(Effect::Static, false).commands()[2],
            [32, 0, 0, 1, 2, 3, 0]
        );
        assert_eq!(
            light(Effect::Off, false).commands()[2],
            [32, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn missing_acknowledgement_stops_after_the_first_command() {
        let mut keyboard = Fake {
            silent: true,
            ..Fake::default()
        };
        assert_eq!(
            apply(&mut keyboard, Light::UNKNOWN),
            Err(Error::NotConfirmed)
        );
        assert_eq!(keyboard.sent.len(), 1);
        keyboard = Fake::default();
        assert_eq!(apply(&mut keyboard, Light::UNKNOWN), Ok(()));
        assert_eq!(keyboard.sent.len(), 3);
    }

    #[test]
    fn a_recorded_keyboard_is_asked_again_until_it_repeats_the_command() {
        let report = "\
[traffic 1044:7A35#1 if0 FF02:0001 nginehub]
-1.000 >f 0.6 00 14 00 06 01 02 03 00 DF
-0.899 <f 0.4 00 08 +7
-0.897 <f 0.4 00 14 +7
-0.896 >f 0.6 00 08 00 02 08 1E 06 00 C9 ! The device is not connected.
";
        let mut keyboard = HidDevice::replay(Replay::from_report(report, "1044:7A35").unwrap());
        let light = Light {
            effect: Effect::Breathing,
            colour: Rgb(1, 2, 3),
            ..Light::UNKNOWN
        };
        assert_eq!(apply(&mut keyboard, light), Err(Error::Unavailable));
        assert_eq!(keyboard.left(), 0);
    }

    #[test]
    fn choosing_an_effect_shows_only_its_own_controls() {
        let keyboard = Keyboard::new("one".into());
        let mut draft = keyboard.read().unwrap();
        assert_eq!(draft.number(Setting::Brightness), None);
        assert!(draft.set(Setting::Effect, Value::Number(Effect::Wave as u32)));
        let draft = keyboard.reshape(Setting::Effect, draft);
        assert_eq!(draft.number(Setting::Speed), Some(1));
        assert_eq!(draft.colour(Setting::Colour(1)), None);
        assert_eq!(draft.storage, Storage::UntilReconnected);
    }
}
