//! Opisuje urządzenie HID++ językiem wspólnego panelu ustawień. Niczego sam
//! nie wysyła, a zmiany z panelu zamienia na polecenia moduł `plan`.

mod plan;

use ngine_core::device::{
    Choice, Input, Origin, Profiles, Setting, Settings, Storage, Topic, Unit,
};
use ngine_core::{i18n, t};

use crate::Reading;
use crate::config::Rgb;
use crate::controls::{
    Control, button_controls, dpi_input, level_controls, rate_input, sleep_times,
};
use crate::gadget::{Dial, Effect, Equalizer, Gadget, GadgetSettings, Light};
use crate::onboard::{Onboard, Press, Stored, as_stored};
pub use plan::{Plan, plan};

/// Pozycje listy efektów, które nie są numerami efektów HID++.
const FROM_DEVICE: u32 = 0x1_0000;
const PER_KEY: u32 = 0x1_0001;
const UNKNOWN: u32 = 0x1_0002;

/// Najkrótszy cykl efektu i krok między kolejnymi tempami, w milisekundach.
const PERIOD_STEP: u16 = 1000;
const SPEEDS: u16 = 20;

/// Tylko te częstotliwości umiemy zapisać w profilu myszy.
const PROFILE_RATES: [u16; 4] = [125, 250, 500, 1000];

/// To, co panel ma pokazać. Mysz z profilami pokazuje swój działający profil,
/// a pozostałe urządzenia bieżące wartości.
pub fn describe(reading: &Reading) -> Settings {
    let gadget = &reading.gadget;
    let imposed = imposed(&reading.settings);
    let (mut controls, unsaved) = match gadget.onboard.as_ref().and_then(Onboard::current) {
        Some(stored) => {
            let shown = with_program(stored, &imposed);
            (profile_controls(gadget, &shown), shown != *stored)
        }
        None => program_controls(gadget, &imposed),
    };
    controls.extend(sound_controls(gadget, &imposed));

    let forgotten: Vec<_> = controls
        .iter()
        .map(|(setting, _)| *setting)
        .filter(|setting| !is_kept(gadget, *setting))
        .collect();
    let stores = forgotten.len() < controls.len();
    let storage = if stores {
        Storage::Device
    } else {
        Storage::UntilReconnected
    };
    let mut settings = controls.into_iter().fold(
        Settings::new(storage, Origin::Device),
        |settings, (setting, input)| settings.with(setting, input),
    );
    if stores {
        settings.maybe_forgotten = forgotten;
    }
    settings.unsaved = unsaved;
    settings.battery_percent = gadget.battery.and_then(|battery| battery.percent);
    settings.profiles = gadget.onboard.as_ref().and_then(profiles);
    settings
}

/// Panel numeruje od jedynki same włączone profile, bo wyłączonych mysz
/// nie przyjmuje.
fn profiles(onboard: &Onboard) -> Option<Profiles> {
    let enabled = onboard.enabled();
    let active = enabled.iter().position(|n| *n == onboard.active)?;
    (enabled.len() > 1).then_some(Profiles {
        active: active as u8 + 1,
        count: enabled.len() as u8,
    })
}

/// Miejsce w pamięci myszy dla numeru, który wybrano w panelu.
pub fn profile_place(gadget: &Gadget, number: u8) -> Option<u8> {
    let place = usize::from(number.checked_sub(1)?);
    gadget.onboard.as_ref()?.enabled().get(place).copied()
}

/// Czy urządzenie zachowa to ustawienie bez programu.
fn is_kept(gadget: &Gadget, setting: Setting) -> bool {
    let has_profiles = gadget.onboard.is_some();
    match setting.topic() {
        Topic::Sensitivity | Topic::Response | Topic::Buttons => has_profiles,
        Topic::Lighting if has_profiles => true,
        Topic::Lighting if setting == Setting::Brightness && gadget.brightness.is_some() => {
            gadget.keeps_brightness
        }
        Topic::Lighting => gadget.stores_light,
        _ => false,
    }
}

/// Dopóki użytkownik nie oddał sterowania, program niczego nie narzuca.
fn imposed(settings: &GadgetSettings) -> GadgetSettings {
    if settings.managed {
        settings.clone()
    } else {
        GadgetSettings {
            stored_light: settings.stored_light,
            ..Default::default()
        }
    }
}

/// Efekt z programu, który da się wiernie zapisać w urządzeniu. Palet, tła
/// i kolorów klawiszy pamięć urządzenia nie obejmuje.
fn plain_light(settings: &GadgetSettings) -> Option<Light> {
    let plain = settings.colors.is_none()
        && settings.background == Rgb::default()
        && settings.tint == ngine_core::config::Tint::Original;
    settings.light.filter(|_| plain).map(as_stored)
}

/// Profil z wartościami, które narzuca program. Panel proponuje ich zapis,
/// więc po nim program nie jest już potrzebny.
fn with_program(stored: &Stored, settings: &GadgetSettings) -> Stored {
    let mut shown = stored.clone();
    if let (Some(dpi), Some(level)) = (settings.dpi, shown.dpi.get_mut(usize::from(shown.usual))) {
        *level = dpi;
    }
    if let Some(rate) = settings.rate.filter(|rate| PROFILE_RATES.contains(rate)) {
        shown.rate = rate;
    }
    shown.light = plain_light(settings).or(shown.light);
    shown
}

fn profile_controls(gadget: &Gadget, profile: &Stored) -> Vec<Control> {
    let mut list = Vec::new();
    if let Some(dial) = &gadget.dpi {
        list.extend(level_controls(dial, &profile.dpi, profile.usual));
    }
    if let Some(dial) = gadget.rate.as_ref().filter(|dial| fits_profile(dial)) {
        list.push((
            Setting::PollingRate,
            rate_input(&dial.options, profile.rate),
        ));
    }
    if let Some(on) = profile.snapping {
        list.push((Setting::AngleSnapping, Input::Toggle(on)));
    }
    if !gadget.effects.is_empty() {
        let effect = profile.light.map_or(UNKNOWN, |light| code(light.effect));
        let light = profile.light.unwrap_or_default();
        list.extend(light_controls(&gadget.effects, &[], effect, light));
        list.push(level_input(light));
    }
    let presses: Vec<u32> = profile.buttons.iter().map(|press| press.code()).collect();
    list.extend(button_controls(
        &presses,
        Press::Mouse(1).code(),
        &actions(),
    ));
    list
}

/// Szybsze myszy zapisują częstotliwość inaczej, a tego zapisu nie znamy.
fn fits_profile(rate: &Dial) -> bool {
    rate.options.iter().all(|rate| *rate <= 1000)
}

fn code(effect: Effect) -> u32 {
    effect.code().into()
}

fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Off => t!("device.light.off"),
        Effect::Solid => t!("device.light.static"),
        Effect::Breathe => t!("device.light.breathing"),
        Effect::Cycle => t!("device.light.spectrum"),
    }
}

/// Efekt, kolor i tempo. Pokazujemy to, czego używa choć jeden efekt.
fn light_controls(
    effects: &[Effect],
    others: &[(u32, &'static str)],
    selected: u32,
    light: Light,
) -> Vec<Control> {
    let names = effects.iter().map(|e| (code(*e), effect_name(*e)));
    let options: Vec<_> = others.iter().copied().chain(names).collect();
    let mut list = vec![(
        Setting::Effect,
        Input::choice(selected, &Choice::list(&options)),
    )];
    if effects.contains(&Effect::Solid) || effects.contains(&Effect::Breathe) {
        list.push((Setting::Colour(1), Input::Colour(light.color)));
    }
    if effects.iter().any(|effect| effect.animated()) {
        let speed = Input::range(speed(light.period), 1..=SPEEDS.into(), 1, Unit::Level);
        list.push((Setting::Speed, speed));
    }
    list
}

fn level_input(light: Light) -> Control {
    let level = Input::range(light.level.into(), 1..=100, 1, Unit::Percent);
    (Setting::Brightness, level)
}

/// Urządzenie zna czas cyklu, a panel tempo: im więcej, tym szybciej.
fn speed(period: u16) -> u32 {
    let steps = (period / PERIOD_STEP).clamp(1, SPEEDS);
    (SPEEDS + 1 - steps).into()
}

fn period(speed: u32) -> u16 {
    (SPEEDS + 1 - speed.clamp(1, SPEEDS.into()) as u16) * PERIOD_STEP
}

fn actions() -> std::sync::Arc<[Choice]> {
    let named = [
        (Press::Nothing, t!("device.key.disabled")),
        (Press::Mouse(1), t!("device.key.left_click")),
        (Press::Mouse(2), t!("device.key.right_click")),
        (Press::Mouse(3), t!("device.key.middle_click")),
        (Press::Mouse(4), t!("device.mouse.back")),
        (Press::Mouse(5), t!("device.mouse.forward")),
        (Press::Media(0xcd), t!("device.key.play")),
        (Press::Media(0xb5), t!("device.key.next")),
        (Press::Media(0xb6), t!("device.key.previous")),
        (Press::Media(0xe9), t!("device.key.volume_up")),
        (Press::Media(0xea), t!("device.key.volume_down")),
        (Press::Media(0xe2), t!("device.key.mute")),
    ];
    let special = Press::SPECIAL
        .into_iter()
        .map(|(code, name)| (Press::Special(code), i18n::label(name)));
    named
        .into_iter()
        .chain(special)
        .map(|(press, label)| Choice {
            value: press.code(),
            label,
        })
        .collect()
}

/// Ustawienia urządzenia bez profili. Zwraca też, czy efekt z programu
/// czeka na zapis w urządzeniu.
fn program_controls(gadget: &Gadget, wanted: &GadgetSettings) -> (Vec<Control>, bool) {
    let mut list = Vec::new();
    if let Some(dial) = &gadget.dpi {
        let input = dpi_input(dial, wanted.dpi.unwrap_or(dial.value));
        list.extend(input.map(|input| (Setting::DpiStage(1), input)));
    }
    if let Some(dial) = &gadget.rate {
        let input = rate_input(&dial.options, wanted.rate.unwrap_or(dial.value));
        list.push((Setting::PollingRate, input));
    }
    if let Some(span) = gadget.brightness {
        let value = wanted.brightness.unwrap_or(span.value).into();
        let input = Input::range(value, span.low.into()..=span.high.into(), 1, Unit::Level);
        list.push((Setting::Brightness, input));
    }
    if gadget.effects.is_empty() {
        return (list, false);
    }
    let light = shown_light(gadget, wanted);
    list.extend(light_controls(
        &gadget.effects,
        &light.others,
        light.selected,
        light.light,
    ));
    if gadget.brightness.is_none() {
        list.push(level_input(light.light));
    }
    (list, light.unsaved)
}

struct ShownLight {
    selected: u32,
    light: Light,
    /// Pozycje listy poza efektami, które zna urządzenie.
    others: Vec<(u32, &'static str)>,
    unsaved: bool,
}

fn shown_light(gadget: &Gadget, wanted: &GadgetSettings) -> ShownLight {
    if gadget.stores_light {
        let stored = gadget.stored_light.or(wanted.stored_light);
        let shown = plain_light(wanted).or(stored);
        return ShownLight {
            selected: shown.map_or(UNKNOWN, |light| code(light.effect)),
            light: shown.unwrap_or_default(),
            others: Vec::new(),
            unsaved: shown != stored,
        };
    }
    let mut others = vec![(FROM_DEVICE, t!("life.gadgets.device_default"))];
    let mut light = wanted.light.unwrap_or_default();
    let selected = match (&wanted.colors, wanted.light) {
        (Some(keys), _) => {
            others.push((PER_KEY, t!("device.light.per_key")));
            light.color = keys.base;
            PER_KEY
        }
        (None, Some(light)) => code(light.effect),
        (None, None) => FROM_DEVICE,
    };
    ShownLight {
        selected,
        light,
        others,
        unsaved: false,
    }
}

fn sound_controls(gadget: &Gadget, wanted: &GadgetSettings) -> Vec<Control> {
    let mut list = Vec::new();
    if let Some(now) = gadget.sidetone {
        let level = wanted.sidetone.unwrap_or(now).into();
        let input = Input::range(level, 0..=100, 1, Unit::Percent);
        list.push((Setting::Sidetone, input));
    }
    if let Some(equalizer) = &gadget.equalizer {
        list.extend(band_controls(equalizer, wanted.equalizer.as_deref()));
    }
    if let Some(now) = gadget.sleep {
        let minutes = wanted.sleep.unwrap_or(now).into();
        list.push((Setting::SleepTime, Input::choice(minutes, &sleep_times())));
    }
    list
}

fn band_controls(equalizer: &Equalizer, wanted: Option<&[i8]>) -> Vec<Control> {
    let gains = shown_gains(equalizer, wanted);
    let (low, high) = (i32::from(equalizer.low), i32::from(equalizer.high));
    let half = |decibels: i32| (2 * decibels).max(0) as u32;
    let mut list: Vec<Control> = Vec::new();
    for (band, gain) in equalizer.bands.iter().zip(gains) {
        let setting = Setting::EqualiserBand(*band);
        // Powtórzone pasmo byłoby na stronie nie do odróżnienia.
        if list.iter().any(|(other, _)| *other == setting) {
            continue;
        }
        let input = Input::range(
            half(i32::from(gain) - low),
            0..=half(high - low),
            2,
            Unit::HalfDecibels { zero: half(-low) },
        );
        list.push((setting, input));
    }
    list
}

fn shown_gains(equalizer: &Equalizer, wanted: Option<&[i8]>) -> Vec<i8> {
    wanted
        .filter(|gains| gains.len() == equalizer.gains.len())
        .unwrap_or(&equalizer.gains)
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OnboardOrder;
    use crate::config::{Action, Binding};
    use crate::gadget::{Battery, Kind, Span};
    use ngine_core::config::Tint;
    use ngine_core::device::{Error, MouseButton, Value};

    fn dial(options: impl IntoIterator<Item = u16>, value: u16) -> Option<Dial> {
        Some(Dial {
            options: options.into_iter().collect(),
            value,
        })
    }

    fn mouse() -> Reading {
        let profile = Stored {
            on: true,
            rate: 1000,
            dpi: [400, 800, 1600, 0, 0],
            usual: 1,
            shift: 2,
            snapping: Some(false),
            light: Some(as_stored(Light::default())),
            buttons: vec![
                Press::Mouse(1),
                Press::Mouse(2),
                Press::Special(5),
                Press::Other([0, 1, 0, 0]),
            ],
            ..Default::default()
        };
        let off = Stored {
            on: false,
            ..profile.clone()
        };
        Reading {
            gadget: Gadget {
                kind: Kind::Mouse,
                battery: Some(Battery {
                    percent: Some(64),
                    ..Default::default()
                }),
                dpi: dial((100..=25600).step_by(50), 800),
                rate: dial([125, 250, 500, 1000], 1000),
                effects: Effect::ALL.to_vec(),
                onboard: Some(Onboard {
                    profiles: vec![profile.clone(), off, profile],
                    active: 2,
                    ..Default::default()
                }),
                ..Default::default()
            },
            settings: GadgetSettings::default(),
        }
    }

    fn change(reading: &Reading, changes: &[(Setting, Value)]) -> Plan {
        let before = describe(reading);
        let mut after = before.clone();
        for (setting, value) in changes {
            assert!(after.set(*setting, *value), "{setting:?}");
        }
        plan(reading, &before, &after).unwrap()
    }

    fn saved(plan: &Plan) -> &Stored {
        match &plan.device {
            Some(OnboardOrder::Save(2, stored)) => stored,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_mouse_shows_its_active_profile_as_stored_in_the_device() {
        let settings = describe(&mouse());
        assert_eq!(settings.storage, Storage::Device);
        assert!(settings.maybe_forgotten.is_empty() && !settings.unsaved);
        assert_eq!(settings.battery_percent, Some(64));
        // Wyłączony profil środkowy nie ma numeru.
        let profiles = Profiles {
            active: 2,
            count: 2,
        };
        assert_eq!(settings.profiles, Some(profiles));
        assert_eq!(profile_place(&mouse().gadget, 2), Some(2));
        assert_eq!(profile_place(&mouse().gadget, 3), None);
        assert_eq!(settings.number(Setting::DpiStage(2)), Some(800));
        assert_eq!(settings.number(Setting::DpiStage(4)), None);
        assert_eq!(settings.number(Setting::ActiveDpiStage), Some(2));
        assert_eq!(settings.number(Setting::DpiStageCount), Some(3));
        assert_eq!(settings.is_on(Setting::AngleSnapping), Some(false));
        let button = |number| Setting::Button(MouseButton::Extra(number));
        assert_eq!(settings.number(button(1)), None);
        assert_eq!(settings.number(button(3)), Some(0x9005_ff00));
    }

    #[test]
    fn only_edited_fields_reach_the_profile() {
        let reading = mouse();
        assert_eq!(change(&reading, &[]).device, None);
        let button = Setting::Button(MouseButton::Extra(2));
        let plan = change(
            &reading,
            &[
                (Setting::DpiStage(2), Value::Number(1200)),
                (Setting::PollingRate, Value::Number(500)),
                (button, Value::Number(Press::Media(0xe2).code())),
                (Setting::Colour(1), Value::Colour(Rgb(1, 2, 3))),
            ],
        );
        let before = reading.gadget.onboard.as_ref().unwrap().profiles[2].clone();
        let mut expected = Stored {
            dpi: [400, 1200, 1600, 0, 0],
            rate: 500,
            ..before
        };
        expected.buttons[1] = Press::Media(0xe2);
        expected.light.as_mut().unwrap().color = Rgb(1, 2, 3);
        assert_eq!(*saved(&plan), expected);
        assert_eq!(plan.program, reading.settings);
        assert!(!plan.confirmed_by(&reading));
        let mut after = reading;
        after.gadget.onboard.as_mut().unwrap().profiles[2] = expected;
        assert!(plan.confirmed_by(&after));
    }

    #[test]
    fn changing_the_number_of_levels_keeps_every_button_on_a_working_one() {
        let plan = change(&mouse(), &[(Setting::DpiStageCount, Value::Number(1))]);
        let stored = saved(&plan);
        assert_eq!(
            (stored.dpi, stored.usual, stored.shift),
            ([400, 0, 0, 0, 0], 0, 0)
        );
        let plan = change(
            &mouse(),
            &[
                (Setting::DpiStageCount, Value::Number(5)),
                (Setting::DpiStage(3), Value::Number(3200)),
            ],
        );
        assert_eq!(saved(&plan).dpi, [400, 800, 3200, 1600, 1600]);
    }

    #[test]
    fn values_forced_by_the_program_can_move_to_the_device() {
        let mut reading = mouse();
        reading.settings = GadgetSettings {
            managed: true,
            dpi: Some(1200),
            light: Some(Light {
                color: Rgb(9, 8, 7),
                ..Default::default()
            }),
            ..Default::default()
        };
        let shown = describe(&reading);
        assert!(shown.unsaved);
        assert_eq!(shown.number(Setting::DpiStage(2)), Some(1200));
        let plan = change(&reading, &[]);
        assert_eq!(saved(&plan).dpi[1], 1200);
        assert_eq!(saved(&plan).light.unwrap().color, Rgb(9, 8, 7));
        assert_eq!((plan.program.dpi, plan.program.light), (None, None));
        // Palety z programu pamięć myszy nie zna, więc zostaje w programie.
        reading.settings.dpi = None;
        reading.settings.tint = Tint::Gradient;
        assert!(!describe(&reading).unsaved);
    }

    #[test]
    fn a_profile_switched_in_the_meantime_is_not_overwritten() {
        let mut reading = mouse();
        let before = describe(&reading);
        reading.gadget.onboard.as_mut().unwrap().active = 0;
        assert_eq!(
            plan(&reading, &before, &before),
            Err(Error::ChangedMeanwhile)
        );
    }

    fn keyboard() -> Reading {
        Reading {
            gadget: Gadget {
                kind: Kind::Keyboard,
                effects: vec![Effect::Solid, Effect::Breathe],
                brightness: Some(Span {
                    low: 0,
                    high: 100,
                    value: 60,
                }),
                stores_light: true,
                ..Default::default()
            },
            settings: GadgetSettings::default(),
        }
    }

    #[test]
    fn a_device_without_profiles_can_still_keep_its_light() {
        let reading = keyboard();
        let settings = describe(&reading);
        assert_eq!(settings.storage, Storage::Device);
        assert_eq!(settings.maybe_forgotten, [Setting::Brightness]);
        assert_eq!(settings.number(Setting::Effect), Some(UNKNOWN));
        let plan = change(
            &reading,
            &[(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)))],
        );
        let light = Light {
            color: Rgb(1, 2, 3),
            ..Default::default()
        };
        assert_eq!(plan.device, Some(OnboardOrder::Light(light)));
        assert_eq!(plan.program.stored_light, Some(light));
        assert!(!plan.program.managed);
        // Efektu, którego urządzenie nie oddaje, uczymy się z ostatniego zapisu.
        let after = Reading {
            settings: plan.program.clone(),
            ..reading
        };
        assert!(plan.confirmed_by(&after));
        assert_eq!(
            describe(&after).colour(Setting::Colour(1)),
            Some(light.color)
        );
        assert_eq!(change(&after, &[]).device, None);
    }

    #[test]
    fn program_values_replace_ones_disabled_earlier_but_keep_bindings() {
        let mut reading = keyboard();
        reading.gadget.stores_light = false;
        reading.gadget.sidetone = Some(20);
        reading.gadget.sleep = Some(7);
        let key = Binding {
            button: 0,
            shifted: false,
            action: Action::Shift,
        };
        reading.settings = GadgetSettings {
            brightness: Some(5),
            keys: vec![key],
            ..Default::default()
        };
        let settings = describe(&reading);
        assert_eq!(settings.storage, Storage::UntilReconnected);
        assert_eq!(settings.number(Setting::Brightness), Some(60));
        assert_eq!(settings.number(Setting::Effect), Some(FROM_DEVICE));
        assert_eq!(settings.number(Setting::SleepTime), Some(7));
        let plan = change(&reading, &[(Setting::Sidetone, Value::Number(70))]);
        let expected = GadgetSettings {
            managed: true,
            sidetone: Some(70),
            keys: reading.settings.keys.clone(),
            ..Default::default()
        };
        assert_eq!((&plan.device, &plan.program), (&None, &expected));
    }

    #[test]
    fn equaliser_steps_are_whole_decibels() {
        let mut reading = keyboard();
        reading.gadget.equalizer = Some(Equalizer {
            bands: vec![80, 240, 240],
            low: -12,
            high: 12,
            gains: vec![0, -2, 1],
        });
        let settings = describe(&reading);
        assert_eq!(settings.number(Setting::EqualiserBand(80)), Some(24));
        assert_eq!(settings.number(Setting::EqualiserBand(240)), Some(20));
        let plan = change(&reading, &[(Setting::EqualiserBand(80), Value::Number(30))]);
        assert_eq!(plan.program.equalizer, Some(vec![3, -2, 1]));
    }

    #[test]
    fn speed_grows_when_the_cycle_gets_shorter() {
        assert_eq!((speed(1000), speed(20_000), speed(0)), (20, 1, 20));
        for step in 1..=20 {
            assert_eq!(speed(period(step)), step);
        }
    }
}
