//! Tłumaczy pamięć urządzenia na kontrolki wspólnego panelu i z powrotem.

use std::sync::Arc;

use ngine_core::config::Rgb;
use ngine_core::device::{
    Choice, Input, MouseButton, Origin, Profiles, Setting, Settings, Storage, Unit, key_name,
};
use ngine_core::t;

use super::buttons::{Action, Assignment, Shortcut};
use super::lighting::{Effect, Kind, Lighting};
use super::memory::Memory;
use super::models::Model;
use super::sensitivity::{Dpi, MIN_DPI, Stages};
use super::switches::Wheel;

/// Wartość spoza protokołu. Panel pokazuje ją jako „Inne, z urządzenia”.
const UNKNOWN: u32 = u32::MAX;
const DPI_STEP: u32 = 50;
const STAGE_NUMBERS: [&str; 5] = ["1", "2", "3", "4", "5"];
const WHITE: Rgb = Rgb(255, 255, 255);

impl Memory {
    pub fn describe(&self) -> Settings {
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        if let Some(b) = self.battery {
            settings.battery_percent = Some(b.percent);
            settings.charging = b.charging;
        }
        settings.profiles = self.profiles.map(|profiles| Profiles {
            active: profiles.active,
            count: profiles.highest(),
        });
        if matches!(
            self.model.bank,
            super::profiles::Bank::ActiveKeyboardProfile | super::profiles::Bank::Selected(_)
        ) {
            settings.physical_profile = Some(self.bank.into());
        }
        settings = self.describe_sensitivity(settings);
        if let Some(tracking) = self.tracking {
            settings = tracking.describe(settings);
        }
        if let (Some(polling), Some(hertz)) = (self.model.polling, self.polling_hertz) {
            let options = polling_options(polling.rates());
            settings = settings.with(
                Setting::PollingRate,
                Input::choice(u32::from(hertz), &options),
            );
            if !polling.is_stored() {
                settings.maybe_forgotten.push(Setting::PollingRate);
            }
        }
        for assignment in &self.buttons {
            settings = describe_button(settings, assignment);
        }
        for (wheel, on) in &self.wheel {
            settings = settings.with(wheel_setting(*wheel), wheel_input(*wheel, *on));
        }
        if let Some(lighting) = self.model.lighting {
            settings = self.describe_lighting(settings, lighting);
        }
        if let (Some(mode), Some(on)) = (self.model.game_mode, self.game_mode) {
            settings = settings.with(Setting::GameMode, Input::Toggle(on));
            if !mode.is_stored() {
                settings.maybe_forgotten.push(Setting::GameMode);
            }
        }
        if let Some(seconds) = self.sleep_seconds {
            let minutes = (u32::from(seconds) + 30) / 60;
            settings = settings.with(
                Setting::SleepTime,
                Input::range(minutes, 1..=15, 1, Unit::MinutesOrOff),
            );
        }
        if let Some(level) = self.low_battery {
            let extended = self.model.low_battery.is_some_and(|warning| warning.padded);
            if extended && self.polling_hertz.is_none_or(|hz| hz > 1000) {
                settings.details.push((
                    Setting::LowBatteryWarning.label(),
                    format!("{}% (≤ 1000 Hz)", percent(level)),
                ));
            } else {
                settings = settings.with(
                    Setting::LowBatteryWarning,
                    Input::range(
                        percent(level),
                        5..=if extended { 100 } else { 25 },
                        5,
                        Unit::Percent,
                    ),
                );
            }
        }
        for value in &self.extra {
            settings = value.describe(settings);
        }
        for threshold in &self.analog {
            settings = threshold.describe(settings);
        }
        if let Some(matrix) = &self.matrix {
            settings = matrix.describe(settings);
        }
        summarise(settings)
    }

    fn describe_sensitivity(&self, settings: Settings) -> Settings {
        let max = self.model.max_dpi;
        if let Some(stages) = &self.stages {
            let numbers: Vec<_> = (1..).zip(STAGE_NUMBERS).take(stages.count()).collect();
            let active = Input::choice(stages.active() as u32 + 1, &Choice::list(&numbers));
            let settings = settings.with(Setting::ActiveDpiStage, active);
            return (0..stages.count()).fold(settings, |settings, index| {
                describe_dpi(settings, index as u8 + 1, stages.dpi(index), max)
            });
        }
        match self.current_dpi {
            Some(dpi) => describe_dpi(settings, 1, dpi, max),
            None => settings,
        }
    }

    fn describe_lighting(&self, mut settings: Settings, lighting: Lighting) -> Settings {
        let options = Choice::list(
            &lighting
                .effects
                .iter()
                .map(|kind| (*kind as u32, effect_name(*kind)))
                .collect::<Vec<_>>(),
        );
        let selected = self.effect.map_or(UNKNOWN, |effect| effect.kind() as u32);
        settings = settings.with(Setting::Effect, Input::choice(selected, &options));
        if let Some(effect) = self.effect {
            settings = describe_effect(settings, effect, lighting);
        }
        if !lighting.reports_effect() {
            settings.not_reported.push(Setting::Effect);
        }
        // Odmowa odczytu znaczy, że urządzenie nie zna też zapisu.
        let refused = lighting.reports_brightness() && self.brightness.is_none();
        if lighting.has_brightness() && !refused {
            let level = percent(self.brightness.unwrap_or(u8::MAX));
            settings = settings.with(
                Setting::Brightness,
                Input::range(level, 0..=100, 1, Unit::Percent),
            );
            if !lighting.reports_brightness() {
                settings.not_reported.push(Setting::Brightness);
            }
        }
        settings
    }

    /// Przenosi do pamięci tylko to, co użytkownik zmienił w panelu.
    pub fn apply(&mut self, before: &Settings, after: &Settings) {
        if let Some(matrix) = &mut self.matrix {
            matrix.recall(after);
        }
        if let Some(tracking) = &mut self.tracking {
            tracking.apply(after);
        }
        for threshold in &mut self.analog {
            threshold.apply(after);
        }
        for value in &mut self.extra {
            value.apply(before, after);
        }
        let changes = after.changed_from(before);
        let changed = |setting| changes.contains(&setting);
        self.apply_sensitivity(&changes, after);
        if changed(Setting::PollingRate) {
            self.polling_hertz = after.number(Setting::PollingRate).map(|rate| rate as u16);
        }
        for assignment in &mut self.buttons {
            let button = assignment.button();
            if (changed(Setting::Button(button)) || changed(Setting::ButtonModifiers(button)))
                && let Some(action) = chosen_action(after, button)
            {
                assignment.assign(action);
            }
        }
        for (wheel, on) in &mut self.wheel {
            let setting = wheel_setting(*wheel);
            if changed(setting) {
                *on = is_chosen(after, setting);
            }
        }
        if let Some(lighting) = self.model.lighting
            && EFFECT_SETTINGS.into_iter().any(changed)
        {
            self.effect = chosen_effect(after, lighting);
        }
        if changed(Setting::Brightness) {
            self.brightness = after.number(Setting::Brightness).map(rounded_level);
        }
        if changed(Setting::GameMode) {
            self.game_mode = after.is_on(Setting::GameMode);
        }
        if changed(Setting::SleepTime) {
            self.sleep_seconds = after
                .number(Setting::SleepTime)
                .map(|minutes| minutes as u16 * 60);
        }
        if changed(Setting::LowBatteryWarning) {
            let padded = self.model.low_battery.is_some_and(|warning| warning.padded);
            self.low_battery = after.number(Setting::LowBatteryWarning).map(|percent| {
                if padded {
                    rounded_level(percent)
                } else {
                    (percent * 255 / 100) as u8
                }
            });
        }
    }

    fn apply_sensitivity(&mut self, changes: &[Setting], after: &Settings) {
        let Some(stages) = &mut self.stages else {
            if let Some(dpi) = &mut self.current_dpi {
                *dpi = edited_dpi(1, *dpi, changes, after);
            }
            return;
        };
        let old = (stages.active(), stages.dpi(stages.active()));
        for index in 0..stages.count() {
            let dpi = edited_dpi(index as u8 + 1, stages.dpi(index), changes, after);
            stages.set_dpi(index, dpi);
        }
        if changes.contains(&Setting::ActiveDpiStage)
            && let Some(number) = after.number(Setting::ActiveDpiStage)
        {
            stages.activate(number as usize - 1);
        }
        let new = active_stage(stages);
        if new != old && self.current_dpi.is_some() {
            self.current_dpi = Some(new.1);
        }
    }

    /// Urządzenie nie podaje tych wartości, więc zostają ostatnio zapisane.
    pub fn recall_unreported(&mut self, shown: &Settings) {
        if let Some(matrix) = &mut self.matrix {
            matrix.recall(shown);
        }
        let Some(lighting) = self.model.lighting else {
            return;
        };
        if !lighting.reports_effect() {
            self.effect = chosen_effect(shown, lighting);
        }
        if lighting.has_brightness() && !lighting.reports_brightness() {
            self.brightness = shown.number(Setting::Brightness).map(rounded_level);
        }
    }
}

fn active_stage(stages: &Stages) -> (usize, Dpi) {
    (stages.active(), stages.dpi(stages.active()))
}

/// Gdy zastrzeżenie dotyczy wszystkich kontrolek, opisuje je cały panel.
fn summarise(mut settings: Settings) -> Settings {
    let empty = Settings::new(Storage::Device, Origin::Device);
    let controls = settings.changed_from(&empty);
    let covers = |exceptions: &[Setting]| {
        !controls.is_empty() && controls.iter().all(|setting| exceptions.contains(setting))
    };
    if covers(&settings.maybe_forgotten) {
        settings.storage = Storage::UntilReconnected;
        settings.maybe_forgotten.clear();
    }
    if covers(&settings.not_reported) {
        settings.origin = Origin::Assumed;
        settings.not_reported.clear();
    }
    settings
}

/// Dopasowuje kopię roboczą, gdy od zmiany zależą inne kontrolki.
pub fn reshape(model: Model, changed: Setting, draft: Settings) -> Settings {
    match changed {
        Setting::Effect | Setting::RandomColour => match model.lighting {
            Some(lighting) => reshape_effect(draft, lighting),
            None => draft,
        },
        Setting::Button(button) => reshape_modifiers(draft, button),
        _ => draft,
    }
}

fn percent(level: u8) -> u32 {
    (u32::from(level) * 100 + 127) / 255
}

fn rounded_level(percent: u32) -> u8 {
    ((percent * 255 + 50) / 100) as u8
}

fn is_chosen(settings: &Settings, setting: Setting) -> bool {
    // Tryb rolki jest wyborem z dwóch nazw, a reszta przełącznikami.
    settings
        .is_on(setting)
        .unwrap_or(settings.number(setting) == Some(1))
}

// Czułość

fn describe_dpi(settings: Settings, stage: u8, dpi: Dpi, max: u16) -> Settings {
    let input = |value| {
        let limits = u32::from(MIN_DPI)..=u32::from(max);
        Input::range(u32::from(value), limits, DPI_STEP, Unit::Dpi)
    };
    settings
        .with(Setting::DpiStage(stage), input(dpi[0]))
        .with(Setting::DpiStageVertical(stage), input(dpi[1]))
}

fn edited_dpi(stage: u8, old: Dpi, changes: &[Setting], after: &Settings) -> Dpi {
    let axis = |setting, old| {
        let chosen = after.number(setting).map(|dpi| dpi as u16);
        chosen.filter(|_| changes.contains(&setting)).unwrap_or(old)
    };
    [
        axis(Setting::DpiStage(stage), old[0]),
        axis(Setting::DpiStageVertical(stage), old[1]),
    ]
}

fn polling_options(rates: &[u16]) -> Arc<[Choice]> {
    let label = |rate| match rate {
        125 => "125 Hz",
        250 => "250 Hz",
        500 => "500 Hz",
        1000 => "1000 Hz",
        2000 => "2000 Hz",
        4000 => "4000 Hz",
        _ => "8000 Hz",
    };
    let options: Vec<_> = rates
        .iter()
        .map(|rate| (u32::from(*rate), label(*rate)))
        .collect();
    Choice::list(&options)
}

// Rolka

fn wheel_setting(wheel: Wheel) -> Setting {
    match wheel {
        Wheel::FreeSpin => Setting::WheelMode,
        Wheel::Acceleration => Setting::WheelAcceleration,
        Wheel::SmartReel => Setting::SmartWheel,
    }
}

fn wheel_input(wheel: Wheel, on: bool) -> Input {
    if wheel != Wheel::FreeSpin {
        return Input::Toggle(on);
    }
    let modes = Choice::list(&[
        (0, t!("device.wheel.ratchet")),
        (1, t!("device.wheel.free")),
    ]);
    Input::choice(u32::from(on), &modes)
}

// Podświetlenie

/// Kontrolki, z których powstaje jedno polecenie efektu.
const EFFECT_SETTINGS: [Setting; 5] = [
    Setting::Effect,
    Setting::Speed,
    Setting::Direction,
    Setting::RandomColour,
    Setting::Colour(1),
];

fn effect_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Off => t!("device.light.off"),
        Kind::Static => t!("device.light.static"),
        Kind::Breathing => t!("device.light.breathing"),
        Kind::Spectrum => t!("device.light.spectrum"),
        Kind::Wave => t!("device.light.waves"),
        Kind::Reactive => t!("device.light.press_on"),
        Kind::Starlight => t!("device.light.stars"),
        Kind::Wheel => t!("device.light.windmill"),
    }
}

/// Najdłuższy rozbłysk, a zarazem liczba stopni tempa.
fn longest_flash(kind: Kind) -> u32 {
    if kind == Kind::Reactive { 4 } else { 3 }
}

fn describe_effect(mut settings: Settings, effect: Effect, lighting: Lighting) -> Settings {
    let kind = effect.kind();
    let (colour, duration, direction) = match effect {
        Effect::Off | Effect::Spectrum => (None, None, None),
        Effect::Static(colour) => (Some(colour), None, None),
        Effect::Breathing(colour) => (colour, None, None),
        Effect::Wave { direction } | Effect::Wheel { direction } => (None, None, Some(direction)),
        Effect::Reactive { duration, colour } => (Some(colour), Some(duration), None),
        Effect::Starlight { duration, colour } => (colour, Some(duration), None),
    };
    if kind.can_be_random() {
        settings = settings.with(Setting::RandomColour, Input::Toggle(colour.is_none()));
    }
    if let Some(colour) = colour {
        settings = settings.with(Setting::Colour(1), Input::Colour(colour));
    }
    if let Some(duration) = duration {
        let longest = longest_flash(kind);
        // Protokół podaje czas rozbłysku, a panel pokazuje tempo.
        let speed = (longest + 1).saturating_sub(u32::from(duration));
        settings = settings.with(
            Setting::Speed,
            Input::range(speed, 1..=longest, 1, Unit::Level),
        );
    }
    if let Some(direction) = direction {
        let [right, left] = lighting.directions.map(u32::from);
        let options = Choice::list(&[
            (right, t!("device.direction.right")),
            (left, t!("device.direction.left")),
        ]);
        settings = settings.with(
            Setting::Direction,
            Input::choice(u32::from(direction), &options),
        );
    }
    settings
}

/// Brakujące parametry dostają wartości początkowe. `None` to efekt nieznany.
fn chosen_effect(settings: &Settings, lighting: Lighting) -> Option<Effect> {
    let number = settings.number(Setting::Effect)?;
    let kind = *lighting
        .effects
        .iter()
        .find(|kind| **kind as u32 == number)?;
    let colour = settings.colour(Setting::Colour(1)).unwrap_or(WHITE);
    let is_random = settings.is_on(Setting::RandomColour).unwrap_or(false);
    let own_colour = (!is_random).then_some(colour);
    let longest = longest_flash(kind);
    let speed = settings
        .number(Setting::Speed)
        .map_or(2, |speed| speed.min(longest));
    let duration = (longest + 1 - speed) as u8;
    let direction = settings
        .number(Setting::Direction)
        .map_or(lighting.directions[0], |direction| direction as u8);
    Some(match kind {
        Kind::Off => Effect::Off,
        Kind::Static => Effect::Static(colour),
        Kind::Breathing => Effect::Breathing(own_colour),
        Kind::Spectrum => Effect::Spectrum,
        Kind::Wave => Effect::Wave { direction },
        Kind::Reactive => Effect::Reactive { duration, colour },
        Kind::Starlight => Effect::Starlight {
            duration,
            colour: own_colour,
        },
        Kind::Wheel => Effect::Wheel { direction },
    })
}

fn reshape_effect(draft: Settings, lighting: Lighting) -> Settings {
    let effect = chosen_effect(&draft, lighting);
    let settings = EFFECT_SETTINGS
        .into_iter()
        .filter(|setting| *setting != Setting::Effect)
        .fold(draft, Settings::without);
    match effect {
        Some(effect) => describe_effect(settings, effect, lighting),
        None => settings,
    }
}

// Przyciski

/// Klawisz zajmuje najmłodszy bajt, a ten bit odróżnia go od reszty funkcji.
const KEY: u32 = 0x100;
const SHORTCUT_MODIFIERS: [(u32, &str); 17] = [
    (0x01, "Ctrl"),
    (0x02, "Shift"),
    (0x04, "Alt"),
    (0x08, "Win"),
    (0x40, "AltGr"),
    (0x03, "Ctrl + Shift"),
    (0x05, "Ctrl + Alt"),
    (0x06, "Shift + Alt"),
    (0x07, "Ctrl + Shift + Alt"),
    (0x09, "Ctrl + Win"),
    (0x0a, "Shift + Win"),
    (0x0c, "Alt + Win"),
    (0x0b, "Ctrl + Shift + Win"),
    (0x0d, "Ctrl + Alt + Win"),
    (0x0e, "Shift + Alt + Win"),
    (0x0f, "Ctrl + Shift + Alt + Win"),
    (0x42, "Shift + AltGr"),
];

fn simple_actions(with_profiles: bool) -> Vec<(Action, &'static str)> {
    let mut actions = vec![
        (Action::Middle, t!("device.key.middle_click")),
        (Action::Back, t!("device.mouse.back")),
        (Action::Forward, t!("device.mouse.forward")),
        (Action::WheelUp, t!("device.mouse.wheel_up")),
        (Action::WheelDown, t!("device.mouse.wheel_down")),
        (Action::NextDpi, t!("device.mouse.next_dpi")),
    ];
    if with_profiles {
        actions.push((Action::NextProfile, t!("device.mouse.next_profile")));
    }
    actions
}

fn action_number(action: Action) -> u32 {
    match action {
        Action::Factory => 0,
        Action::Middle => 1,
        Action::Back => 2,
        Action::Forward => 3,
        Action::WheelUp => 4,
        Action::WheelDown => 5,
        Action::NextDpi => 6,
        Action::NextProfile => 7,
        Action::Shortcut(shortcut) => KEY | u32::from(shortcut.key),
    }
}

fn describe_button(settings: Settings, assignment: &Assignment) -> Settings {
    let button = assignment.button();
    let Some(action) = assignment.action() else {
        // Makro zostaje jedyną pozycją listy, więc nie da się go nadpisać.
        let locked = Input::choice(UNKNOWN, &Choice::list(&[]));
        return settings.with(Setting::Button(button), locked);
    };
    let mut options = Vec::new();
    if assignment.has_factory_action() {
        options.push((action_number(Action::Factory), t!("device.key.factory")));
    }
    let with_profiles = assignment.layout().can_switch_profile();
    options.extend(
        simple_actions(with_profiles)
            .into_iter()
            .map(|(action, name)| (action_number(action), name)),
    );
    options.extend(Shortcut::keys().map(|key| (KEY | u32::from(key), key_name(key))));
    let settings = settings.with(
        Setting::Button(button),
        Input::choice(action_number(action), &Choice::list(&options)),
    );
    match action {
        Action::Shortcut(shortcut) => describe_modifiers(settings, button, shortcut.modifiers),
        _ => settings,
    }
}

fn describe_modifiers(settings: Settings, button: MouseButton, mask: u8) -> Settings {
    let mut options = vec![(0, t!("device.modifiers.none"))];
    options.extend(SHORTCUT_MODIFIERS);
    settings.with(
        Setting::ButtonModifiers(button),
        Input::choice(u32::from(mask), &Choice::list(&options)),
    )
}

fn reshape_modifiers(draft: Settings, button: MouseButton) -> Settings {
    let setting = Setting::ButtonModifiers(button);
    match chosen_action(&draft, button) {
        Some(Action::Shortcut(shortcut)) => {
            describe_modifiers(draft.without(setting), button, shortcut.modifiers)
        }
        _ => draft.without(setting),
    }
}

fn chosen_action(settings: &Settings, button: MouseButton) -> Option<Action> {
    let number = settings.number(Setting::Button(button))?;
    if number != UNKNOWN && number & KEY != 0 {
        return Some(Action::Shortcut(Shortcut {
            key: (number & 0xff) as u8,
            modifiers: settings
                .number(Setting::ButtonModifiers(button))
                .unwrap_or(0) as u8,
        }));
    }
    [
        Action::Factory,
        Action::Middle,
        Action::Back,
        Action::Forward,
        Action::WheelUp,
        Action::WheelDown,
        Action::NextDpi,
        Action::NextProfile,
    ]
    .into_iter()
    .find(|action| action_number(*action) == number)
}
