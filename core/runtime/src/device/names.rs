//! Stałe nazwy ustawień dla programów z zewnątrz, np. `dpi_stage:1` albo
//! `button:side:12:3`. Powstają z nazw w kodzie, więc zmiana nazwy wariantu
//! zmienia też SDK. Pilnuje tego test na końcu pliku.

use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};

use super::{LightZone, MouseButton, Setting};

impl Setting {
    pub fn name(self) -> String {
        name(&serde_json::to_value(self).unwrap_or_default())
    }

    pub fn from_name(name: &str) -> Option<Self> {
        parse(name).filter(|setting: &Self| setting.name() == name)
    }
}

impl LightZone {
    pub fn name(self) -> String {
        name(&serde_json::to_value(self).unwrap_or_default())
    }

    pub fn from_name(name: &str) -> Option<Self> {
        parse(name).filter(|zone: &Self| zone.name() == name)
    }
}

impl MouseButton {
    pub fn name(self) -> String {
        name(&serde_json::to_value(self).unwrap_or_default())
    }

    pub fn from_name(name: &str) -> Option<Self> {
        parse(name).filter(|button: &Self| button.name() == name)
    }
}

fn name(value: &Json) -> String {
    match value {
        Json::String(text) => snake(text),
        Json::Object(fields) if fields.contains_key("panel") => {
            format!("{}:{}", fields["panel"], fields["number"])
        }
        Json::Object(fields) => {
            let parts = fields
                .iter()
                .map(|(variant, inside)| format!("{}:{}", snake(variant), name(inside)));
            parts.collect()
        }
        other => other.to_string(),
    }
}

fn parse<T: DeserializeOwned>(name: &str) -> Option<T> {
    if name.len() > 48 {
        return None;
    }
    let parts: Vec<_> = name.split(':').collect();
    serde_json::from_value(value(&parts)?).ok()
}

fn value(parts: &[&str]) -> Option<Json> {
    let (first, rest) = parts.split_first()?;
    if let ("side", [panel, number]) = (*first, rest) {
        let (panel, number) = (panel.parse::<u8>().ok()?, number.parse::<u8>().ok()?);
        return Some(json!({"Side": {"panel": panel, "number": number}}));
    }
    if rest.is_empty() {
        return Some(match first.parse::<u16>() {
            Ok(number) => json!(number),
            Err(_) => json!(pascal(first)),
        });
    }
    Some(json!({ pascal(first): value(rest)? }))
}

fn snake(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

fn pascal(text: &str) -> String {
    let mut out = String::new();
    for part in text.split('_') {
        let mut letters = part.chars();
        out.extend(letters.next().map(|c| c.to_ascii_uppercase()));
        out.push_str(letters.as_str());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{SnapPair, StreamSource};
    use super::*;

    #[test]
    fn published_names_never_change() {
        let names = [
            (Setting::PollingRate, "polling_rate"),
            (Setting::RadioPollingRate, "radio_polling_rate"),
            (Setting::DpiStage(2), "dpi_stage:2"),
            (Setting::LockAltF4, "lock_alt_f4"),
            (Setting::SnapTap(SnapPair::LeftRight), "snap_tap:left_right"),
            (
                Setting::SnapTapMode(SnapPair::LeftRight),
                "snap_tap_mode:left_right",
            ),
            (Setting::Button(MouseButton::WheelUp), "button:wheel_up"),
            (Setting::Button(MouseButton::Extra(4)), "button:extra:4"),
            (
                Setting::Button(MouseButton::Side {
                    panel: 12,
                    number: 3,
                }),
                "button:side:12:3",
            ),
            (Setting::ZoneColour(LightZone::Logo), "zone_colour:logo"),
            (
                Setting::StreamLevel(StreamSource::LineInput),
                "stream_level:line_input",
            ),
            (Setting::EqualiserBand(16_000), "equaliser_band:16000"),
            (Setting::Key(4), "key:4"),
        ];
        for (setting, name) in names {
            assert_eq!(setting.name(), name);
            assert_eq!(Setting::from_name(name), Some(setting), "{name}");
        }
        assert_eq!(LightZone::from_name("extra:3"), Some(LightZone::Extra(3)));
        assert_eq!(MouseButton::from_name("dpi"), Some(MouseButton::Dpi));
    }

    #[test]
    fn only_the_exact_spelling_is_accepted() {
        for name in [
            "",
            "PollingRate",
            "polling-rate",
            "polling__rate",
            "dpi_stage",
            "dpi_stage:0x1",
            "dpi_stage:300",
            "dpi_stage:01",
            "button:side:12",
            "button:side:12:3:4",
            "polling_rate:1",
            "key:-1",
        ] {
            assert_eq!(Setting::from_name(name), None, "{name}");
        }
    }
}
