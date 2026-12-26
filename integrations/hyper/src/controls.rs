//! Ustawienia, które właściciel urządzenia zna z jego zgłoszeń, opisane
//! wspólnym modelem. Pamięć urządzeń opisuje osobno `memory`.

use std::sync::Arc;

use ngine_core::device::{Choice, Input, Origin, Setting, Settings, Storage, Unit, Value};
use ngine_core::t;

use crate::audio::Side;
use crate::config::RATES;
use crate::devices::{Charge, Model, Noise, Polar};
use crate::hub::{Order, View};
use crate::memory::Memory;
use crate::protocol::{AUTO_OFF, Command, Motion, Protocol};

/// Tyle pokazujemy, dopóki użytkownik nie ustawi ruchu z programu.
const USUAL: Motion = Motion {
    dpi: 800,
    rate: 1000,
};

/// Windows zaokrągla głośność do kroku karty dźwiękowej.
const LEVEL_TOLERANCE: u32 = 2;

/// Opis zebrany z tego, co urządzenie już zgłosiło.
pub fn describe(view: &View) -> Settings {
    let model = view.target.model;
    let remembers = |memory: &dyn Memory| memory.survives_unplugging();
    let storage = if model.keeps_settings || model.memory.is_some_and(remembers) {
        Storage::Device
    } else {
        Storage::UntilReconnected
    };
    let mut settings = Settings::new(storage, Origin::Device);
    settings.battery_percent = view.state.battery;
    settings.charging = view
        .state
        .battery
        .map(|_| view.state.charge == Charge::Charging);
    let sheet = Sheet {
        settings,
        keeps: model.keeps_settings,
    };
    let sheet = motion(microphone(sound(sheet, view), view), view);
    power(sheet, view).settings
}

fn power(sheet: Sheet, view: &View) -> Sheet {
    let model = view.target.model;
    if !model.protocol.auto_off(model) {
        return sheet;
    }
    let options = Choice::list(&[
        (AUTO_OFF[0].into(), t!("device.off")),
        (AUTO_OFF[1].into(), "10 min"),
        (AUTO_OFF[2].into(), "20 min"),
        (AUTO_OFF[3].into(), "30 min"),
    ]);
    let minutes = view.state.auto_off.map(u32::from);
    sheet.add(Setting::SleepTime, minutes, |minutes| {
        Input::choice(minutes, &options)
    })
}

/// Zbiera kontrolki razem z informacją, czego urządzenie nie podało
/// i czego nie zapamięta.
struct Sheet {
    settings: Settings,
    keeps: bool,
}

impl Sheet {
    fn add<T: Default>(
        mut self,
        setting: Setting,
        reported: Option<T>,
        input: impl FnOnce(T) -> Input,
    ) -> Self {
        if reported.is_none() {
            self.settings.not_reported.push(setting);
        }
        let stored = self.keeps;
        self.insert(setting, input(reported.unwrap_or_default()), stored)
    }

    fn insert(mut self, setting: Setting, input: Input, stored: bool) -> Self {
        if !stored && self.settings.storage == Storage::Device {
            self.settings.maybe_forgotten.push(setting);
        }
        self.settings = self.settings.with(setting, input);
        self
    }
}

fn sound(mut sheet: Sheet, view: &View) -> Sheet {
    let (model, state) = (view.target.model, &view.state);
    // Poziomy trzyma Windows, więc znamy je tylko przy aktywnej karcie.
    for (setting, level) in [
        (Setting::Volume, state.volume),
        (Setting::MicrophoneVolume, state.gain),
    ] {
        if let Some(level) = level {
            let percent = (level.value * 100.).round() as u32;
            let input = Input::range(percent, 0..=100, 1, Unit::Percent);
            sheet = sheet.insert(setting, input, false);
        }
    }
    if model.protocol.sidetone() {
        sheet = sheet.add(Setting::Sidetone, state.sidetone, Input::Toggle);
    }
    if model.protocol.voice_prompts() {
        sheet = sheet.add(Setting::VoicePrompts, state.voice_prompts, Input::Toggle);
    }
    if model.protocol.noise() {
        let options = Choice::list(&[
            (noise_value(Noise::Off), t!("device.off")),
            (noise_value(Noise::Cancel), t!("hyper.noise_cancel")),
            (noise_value(Noise::Ambient), t!("hyper.ambient")),
        ]);
        let noise = state.noise.map(noise_value);
        sheet = sheet.add(Setting::NoiseCancelling, noise, |noise| {
            Input::choice(noise, &options)
        });
    }
    sheet
}

fn microphone(mut sheet: Sheet, view: &View) -> Sheet {
    let (model, state) = (view.target.model, &view.state);
    if model.protocol.mutes() {
        let muted = state.muted.map(|_| state.silent());
        sheet = sheet.add(Setting::MicrophoneMute, muted, Input::Toggle);
    } else if let Some(gain) = state.gain {
        // Tych mikrofonów nie da się wyciszyć poleceniem, robi to Windows.
        sheet = sheet.insert(Setting::MicrophoneMute, Input::Toggle(gain.muted), false);
    }
    if !model.polars.is_empty() && !model.polar_by_hand() {
        let options = polar_choices(model);
        let polar = state.polar.and_then(|polar| model.raw(polar));
        sheet = sheet.add(Setting::PolarPattern, polar, |polar| {
            Input::choice(polar.into(), &options)
        });
    }
    if model.high_pass {
        sheet = sheet.add(Setting::HighPassFilter, state.high_pass, Input::Toggle);
    }
    if model.protocol.gate() {
        sheet = sheet.add(Setting::MicrophoneGate, state.gate, Input::Toggle);
    }
    sheet
}

/// Rozdzielczość myszy bez własnej pamięci program wysyła po podłączeniu.
fn motion(mut sheet: Sheet, view: &View) -> Sheet {
    let model = view.target.model;
    let Some(max) = model.max_dpi else {
        return sheet;
    };
    let motion = view.motion.unwrap_or(USUAL);
    let dpi = Input::range(motion.dpi.into(), 200..=max.into(), 50, Unit::Dpi);
    sheet = sheet.insert(Setting::DpiStage(1), dpi, false);
    let mut shown = vec![Setting::DpiStage(1)];
    if model.protocol == Protocol::Universal {
        let rate = Input::choice(motion.rate.into(), &rate_choices());
        sheet = sheet.insert(Setting::PollingRate, rate, false);
        shown.push(Setting::PollingRate);
    }
    if view.motion.is_none() {
        sheet.settings.not_reported.extend(shown);
    } else {
        sheet.settings.can_restore_factory = true;
        sheet.settings.notice = Some(t!("hyper.mouse_hint"));
    }
    sheet
}

pub fn rate_choices() -> Arc<[Choice]> {
    let [slowest, slow, fast, fastest] = RATES.map(u32::from);
    Choice::list(&[
        (slowest, "125 Hz"),
        (slow, "250 Hz"),
        (fast, "500 Hz"),
        (fastest, "1000 Hz"),
    ])
}

fn polar_choices(model: &Model) -> Arc<[Choice]> {
    let choices: Vec<_> = model
        .polars
        .iter()
        .map(|&(raw, polar)| (raw.into(), polar.label()))
        .collect();
    Choice::list(&choices)
}

fn noise_value(noise: Noise) -> u32 {
    noise as u32
}

fn noise_from(value: u32) -> Option<Noise> {
    [Noise::Off, Noise::Cancel, Noise::Ambient]
        .into_iter()
        .find(|noise| noise_value(*noise) == value)
}

/// Rozkazy dla właściciela urządzenia. Ustawień z pamięci tu nie ma.
pub fn orders(model: &Model, before: &Settings, after: &Settings) -> Vec<Order> {
    let changed = after.changed_from(before);
    let mut orders: Vec<_> = changed
        .iter()
        .filter_map(|setting| order(model, *setting, after))
        .collect();
    let moves = changed
        .iter()
        .any(|setting| matches!(setting, Setting::DpiStage(1) | Setting::PollingRate));
    if model.max_dpi.is_some() && moves {
        orders.extend(motion_from(after).map(|motion| Order::Motion(Some(motion))));
    }
    orders
}

fn order(model: &Model, setting: Setting, wanted: &Settings) -> Option<Order> {
    let command = match setting {
        Setting::Volume => return Some(Order::Level(Side::Volume, wanted.number(setting)?)),
        Setting::MicrophoneVolume => {
            return Some(Order::Level(Side::Gain, wanted.number(setting)?));
        }
        Setting::MicrophoneMute => return Some(Order::Mute(wanted.is_on(setting)?)),
        Setting::Sidetone => Command::Sidetone(wanted.is_on(setting)?),
        Setting::HighPassFilter => Command::HighPass(wanted.is_on(setting)?),
        Setting::MicrophoneGate => Command::Gate(wanted.is_on(setting)?),
        Setting::VoicePrompts => Command::VoicePrompts(wanted.is_on(setting)?),
        Setting::NoiseCancelling => Command::Noise(noise_from(wanted.number(setting)?)?),
        Setting::PolarPattern => {
            let raw = u8::try_from(wanted.number(setting)?).ok()?;
            Command::Polar(model.polar(raw)?)
        }
        Setting::SleepTime => Command::AutoOff(wanted.number(setting)?.try_into().ok()?),
        _ => return None,
    };
    Some(Order::Command(command))
}

fn motion_from(settings: &Settings) -> Option<Motion> {
    let dpi = settings.number(Setting::DpiStage(1))?.try_into().ok()?;
    let rate = settings
        .number(Setting::PollingRate)
        .and_then(|rate| rate.try_into().ok())
        .unwrap_or(USUAL.rate);
    Some(Motion { dpi, rate })
}

/// Różnica w granicach kroku karty dźwiękowej nie jest błędem zapisu.
pub fn accept_rounded_levels(shown: &mut Settings, wanted: &Settings) {
    for setting in [Setting::Volume, Setting::MicrophoneVolume] {
        if let (Some(real), Some(asked)) = (shown.number(setting), wanted.number(setting))
            && real.abs_diff(asked) <= LEVEL_TOLERANCE
        {
            shown.set(setting, Value::Number(asked));
        }
    }
}

impl Polar {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cardioid => t!("hyper.cardioid"),
            Self::Omni => t!("hyper.omni"),
            Self::Bidirectional => t!("hyper.bi"),
            Self::Stereo => "Stereo",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Target;
    use crate::protocol::named;
    use crate::state::State;

    fn described(name: &str) -> Settings {
        describe(&View {
            target: Target::new(named(name), "usb", "path"),
            awake: true,
            state: State {
                muted: Some(false),
                polar: Some(Polar::Cardioid),
                high_pass: Some(true),
                ..State::default()
            },
            motion: None,
            notes: Default::default(),
        })
    }

    #[test]
    fn the_panel_says_what_each_microphone_keeps() {
        let forgetful = described("QuadCast 2");
        assert_eq!(forgetful.storage, Storage::UntilReconnected);
        assert!(forgetful.maybe_forgotten.is_empty());

        let light_only = described("QuadCast 2 S");
        assert_eq!(light_only.storage, Storage::Device);
        assert_eq!(
            light_only.maybe_forgotten,
            [
                Setting::MicrophoneMute,
                Setting::PolarPattern,
                Setting::HighPassFilter
            ]
        );

        let everything = described("DuoCast");
        assert_eq!(everything.storage, Storage::Device);
        assert!(everything.maybe_forgotten.is_empty());
        assert_eq!(everything.not_reported, [Setting::Sidetone]);
    }

    #[test]
    fn temporary_resolution_becomes_one_order() {
        let model = named("Pulsefire Haste 2");
        let before = described("Pulsefire Haste 2");
        assert_eq!(before.storage, Storage::UntilReconnected);
        let mut after = before.clone();
        after.set(Setting::DpiStage(1), Value::Number(1600));
        after.set(Setting::PollingRate, Value::Number(500));
        let orders = orders(model, &before, &after);
        let expected = Motion {
            dpi: 1600,
            rate: 500,
        };
        assert!(matches!(orders[..], [Order::Motion(Some(motion))] if motion == expected));
    }
}
