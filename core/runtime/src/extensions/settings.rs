//! Ustawienia urządzenia z paczki SDK. Zewnętrzny program opisuje je tak samo
//! jak wbudowana marka, a strona urządzenia nie widzi różnicy.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock, Mutex},
};

use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::contract::label;
use crate::{
    config::Rgb,
    device::Value,
    device::{
        Battery, Choice, Error, Identity, Input, Origin, Profiles, Setting, Settings, Storage, Unit,
    },
};

const MAX_SETTINGS: usize = 256;
const MAX_CHOICES: usize = 512;

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    storage: Place,
    #[serde(default)]
    origin: Source,
    battery: Option<Charge>,
    profiles: Option<Slots>,
    #[serde(default)]
    factory_reset: bool,
    notice: Option<String>,
    model: Option<String>,
    /// Listy wyboru wspólne dla wielu ustawień, np. klawisze.
    #[serde(default)]
    lists: BTreeMap<String, Vec<Item>>,
    settings: Vec<Row>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    #[default]
    Device,
    UntilReconnected,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    #[default]
    Device,
    Remembered,
    Assumed,
}

#[derive(Deserialize)]
struct Charge {
    percent: u8,
    charging: Option<bool>,
}

impl Charge {
    fn check(self) -> Option<Battery> {
        (self.percent <= 100).then_some(Battery {
            percent: self.percent,
            charging: self.charging,
        })
    }
}

#[derive(Deserialize)]
struct Slots {
    active: u8,
    count: u8,
}

#[derive(Deserialize)]
struct Item {
    value: u32,
    label: String,
}

#[derive(Deserialize)]
struct Row {
    setting: String,
    #[serde(flatten)]
    input: Field,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Field {
    Toggle {
        value: bool,
    },
    Range {
        value: u32,
        min: u32,
        max: u32,
        #[serde(default = "one")]
        step: u32,
        #[serde(default)]
        unit: Measure,
        /// Krok, który oznacza 0 dB.
        #[serde(default)]
        zero: u32,
    },
    Choice {
        value: u32,
        options: Options,
    },
    Colour {
        value: Rgb,
    },
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Options {
    Shared(String),
    Own(Vec<Item>),
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Measure {
    #[default]
    Level,
    Dpi,
    Percent,
    Milliseconds,
    SecondsOrOff,
    MinutesOrOff,
    HalfDecibels,
    HundredthsOfMillimetre,
}

/// Odrzuca całość, gdy choć jeden wpis jest niepoprawny. Połowa ustawień
/// wyglądałaby jak urządzenie, które ich nie ma.
pub(super) fn parse(reply: Json) -> Result<Settings, Error> {
    build(reply).ok_or(Error::UnexpectedReply)
}

pub(super) fn battery(mut reply: Json) -> Result<Option<Battery>, Error> {
    let charge: Option<Charge> =
        serde_json::from_value(reply["battery"].take()).map_err(|_| Error::UnexpectedReply)?;
    let Some(charge) = charge else {
        return Ok(None);
    };
    charge.check().map(Some).ok_or(Error::UnexpectedReply)
}

fn build(reply: Json) -> Option<Settings> {
    let reply: Reply = serde_json::from_value(reply).ok()?;
    let choices = |items: &[Item]| -> Option<Arc<[Choice]>> {
        let mut values = BTreeSet::new();
        if items.is_empty() || items.len() > MAX_CHOICES {
            return None;
        }
        let items = items.iter().map(|item| {
            Some(Choice {
                value: values.insert(item.value).then_some(item.value)?,
                label: keep(&item.label)?,
            })
        });
        items.collect()
    };
    let mut lists = BTreeMap::new();
    for (name, items) in &reply.lists {
        lists.insert(name.as_str(), choices(items)?);
    }
    let storage = match reply.storage {
        Place::Device => Storage::Device,
        Place::UntilReconnected => Storage::UntilReconnected,
    };
    let origin = match reply.origin {
        Source::Device => Origin::Device,
        Source::Remembered => Origin::Remembered,
        Source::Assumed => Origin::Assumed,
    };
    let mut settings = Settings::new(storage, origin);
    if let Some(charge) = reply.battery {
        let battery = charge.check()?;
        settings.battery_percent = Some(battery.percent);
        settings.charging = battery.charging;
    }
    if let Some(Slots { active, count }) = reply.profiles {
        if !(1..=count).contains(&active) {
            return None;
        }
        settings.profiles = Some(Profiles { active, count });
    }
    settings.can_restore_factory = reply.factory_reset;
    settings.notice = reply
        .notice
        .as_deref()
        .map(keep)
        .map_or(Some(None), |t| t.map(Some))?;
    settings.own_name = reply
        .model
        .as_deref()
        .map(keep)
        .map_or(Some(None), |t| t.map(Some))?;
    if let Some(name) = settings.own_name {
        settings.identity = Identity::Own(name.into());
    }
    if reply.settings.len() > MAX_SETTINGS {
        return None;
    }
    let mut seen = BTreeSet::new();
    for row in reply.settings {
        let setting = Setting::from_name(&row.setting)?;
        if !seen.insert(setting) {
            return None;
        }
        settings = settings.with(setting, input(row.input, &lists, choices)?);
    }
    Some(settings)
}

fn input(
    field: Field,
    lists: &BTreeMap<&str, Arc<[Choice]>>,
    choices: impl Fn(&[Item]) -> Option<Arc<[Choice]>>,
) -> Option<Input> {
    Some(match field {
        Field::Toggle { value } => Input::Toggle(value),
        Field::Colour { value } => Input::Colour(value),
        Field::Choice { value, options } => {
            let options = match options {
                Options::Shared(name) => lists.get(name.as_str())?.clone(),
                Options::Own(items) => choices(&items)?,
            };
            Input::choice(value, &options)
        }
        Field::Range {
            value,
            min,
            max,
            step,
            unit,
            zero,
        } => {
            if min >= max || max > 1_000_000 || step == 0 || !(min..=max).contains(&value) {
                return None;
            }
            let unit = match unit {
                Measure::Level => Unit::Level,
                Measure::Dpi => Unit::Dpi,
                Measure::Percent => Unit::Percent,
                Measure::Milliseconds => Unit::Milliseconds,
                Measure::SecondsOrOff => Unit::SecondsOrOff,
                Measure::MinutesOrOff => Unit::MinutesOrOff,
                Measure::HalfDecibels => Unit::HalfDecibels { zero },
                Measure::HundredthsOfMillimetre => Unit::Travel,
            };
            Input::range(value, min..=max, step, unit)
        }
    })
}

/// Tylko to, co użytkownik zmienił.
pub(super) fn changes(before: &Settings, after: &Settings) -> Json {
    let changed = after.changed_from(before).into_iter();
    changed
        .filter_map(|setting| {
            let value = match after.value(setting)? {
                Value::Toggle(on) => json!(on),
                Value::Number(number) => json!(number),
                Value::Colour(colour) => json!(colour),
            };
            Some(json!({"setting": setting.name(), "value": value}))
        })
        .collect()
}

pub(super) fn error(reply: &Json) -> Error {
    match reply["error"].as_str() {
        Some("asleep") => Error::Asleep,
        Some("not_confirmed") => Error::NotConfirmed,
        Some("changed_meanwhile") => Error::ChangedMeanwhile,
        Some("empty_profile") => Error::EmptyProfile,
        Some("other_model") => Error::OtherModel,
        Some("not_paired") => Error::NotPaired,
        Some("unexpected_reply") => Error::UnexpectedReply,
        _ => Error::Unavailable,
    }
}

/// Wspólny opis ustawień trzyma napisy znane z kompilacji. Napisy paczek
/// zostają w pamięci do końca programu, każdy raz i z limitem na całość.
pub(crate) fn keep(text: &str) -> Option<&'static str> {
    static KEPT: LazyLock<Mutex<(BTreeSet<&'static str>, usize)>> = LazyLock::new(Mutex::default);
    const ROOM: usize = 1024 * 1024;
    if !label(text) {
        return None;
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = kept.0.get(text) {
        return Some(known);
    }
    if kept.1 + text.len() > ROOM {
        return None;
    }
    let text: &'static str = Box::leak(text.into());
    kept.1 += text.len();
    kept.0.insert(text);
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Topic;

    fn reply() -> Json {
        json!({
            "ok": true,
            "battery": {"percent": 64, "charging": true},
            "profiles": {"active": 2, "count": 3},
            "lists": {"keys": [{"value": 4, "label": "A"}, {"value": 5, "label": "B"}]},
            "settings": [
                {"setting": "key:4", "type": "choice", "value": 4, "options": "keys"},
                {"setting": "dpi_stage:1", "type": "range", "value": 800,
                 "min": 100, "max": 26000, "step": 100, "unit": "dpi"},
                {"setting": "polling_rate", "type": "choice", "value": 1000,
                 "options": [{"value": 1000, "label": "1000 Hz"}]},
                {"setting": "zone_colour:logo", "type": "colour", "value": [1, 2, 3]},
                {"setting": "game_mode", "type": "toggle", "value": false}
            ]
        })
    }

    #[test]
    fn a_package_gets_the_same_cards_in_the_same_order_as_a_built_in_brand() {
        let settings = parse(reply()).unwrap();
        let topics: Vec<_> = settings.topics().iter().map(|(topic, _)| *topic).collect();
        let expected = [
            Topic::Sensitivity,
            Topic::Response,
            Topic::Lighting,
            Topic::GameMode,
            Topic::Keys,
        ];
        assert_eq!(topics, expected);
        assert_eq!(settings.battery_percent, Some(64));
        assert_eq!(settings.number(Setting::Key(4)), Some(4));
        assert_eq!(
            settings.profiles,
            Some(Profiles {
                active: 2,
                count: 3
            })
        );
    }

    #[test]
    fn only_changed_settings_are_sent() {
        let before = parse(reply()).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::DpiStage(1), Value::Number(1600)));
        assert!(after.set(
            Setting::ZoneColour(crate::device::LightZone::Logo),
            Value::Colour(Rgb(9, 8, 7))
        ));
        assert_eq!(
            changes(&before, &after),
            json!([
                {"setting": "dpi_stage:1", "value": 1600},
                {"setting": "zone_colour:logo", "value": [9, 8, 7]}
            ])
        );
    }

    #[test]
    fn one_bad_entry_rejects_the_whole_answer() {
        let bad = [
            ("/battery/percent", json!(101)),
            ("/profiles/active", json!(4)),
            ("/profiles/active", json!(0)),
            ("/settings/0/options", json!("missing")),
            ("/settings/0/setting", json!("Key")),
            ("/settings/1/step", json!(0)),
            ("/settings/1/max", json!(100)),
            ("/settings/1/value", json!(50)),
            ("/settings/2/options", json!([])),
            ("/settings/2/options/0/label", json!("a\u{202e}b")),
            ("/settings/4/setting", json!("polling_rate")),
        ];
        for (place, value) in bad {
            let mut reply = reply();
            *reply.pointer_mut(place).unwrap() = value;
            assert!(parse(reply).is_err(), "{place}");
        }
        assert!(parse(json!({"ok": true})).is_err());
    }

    #[test]
    fn a_wired_device_may_have_no_battery() {
        assert_eq!(battery(json!({"ok": true})), Ok(None));
        let full = battery(json!({"battery": {"percent": 100}})).unwrap();
        assert_eq!(full.unwrap().charging, None);
        assert!(battery(json!({"battery": 5})).is_err());
        assert_eq!(error(&json!({"error": "asleep"})), Error::Asleep);
        assert_eq!(error(&json!({"error": "?"})), Error::Unavailable);
    }
}
