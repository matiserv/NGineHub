//! Kontrakt v1. Tekst i zakresy z procesu sprawdzamy przed utworzeniem kontrolek.
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::{self, ErrorKind::InvalidData};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub api: u8,
    pub id: String,
    pub name: String,
    pub vendor: String,
}

pub(super) fn identifier(id: &str) -> bool {
    id.len() <= 48
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn label(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= 180
        && !text.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

impl Manifest {
    pub(super) fn parse(bytes: &[u8], dir: &str) -> io::Result<Self> {
        let data: Self =
            serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))?;
        if data.api != 1
            || data.id != dir
            || !identifier(dir)
            || !label(&data.name)
            || !label(&data.vendor)
        {
            return Err(InvalidData.into());
        }
        Ok(data)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Device {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub leds: usize,
    #[serde(default)]
    pub controls: Vec<Control>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Control {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub widget: Widget,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Widget {
    Toggle { value: bool },
    Slider { min: i32, max: i32, value: i32 },
    Text { value: String },
    Button,
}

impl Widget {
    pub(super) fn accepts(&self, input: &Value) -> bool {
        match self {
            Self::Toggle { .. } => input.is_boolean(),
            Self::Slider { min, max, .. } => input
                .as_i64()
                .is_some_and(|x| (i64::from(*min)..=i64::from(*max)).contains(&x)),
            Self::Text { .. } => false,
            Self::Button => input.is_null(),
        }
    }

    fn valid(&self) -> bool {
        match self {
            Self::Slider { min, max, value } => {
                *min >= -100_000 && *max <= 100_000 && min < max && min <= value && value <= max
            }
            Self::Text { value } => label(value),
            _ => true,
        }
    }
}

pub(super) fn devices(mut reply: Value) -> io::Result<Vec<Device>> {
    let list: Vec<Device> = serde_json::from_value(reply["devices"].take())?;
    let mut ids = BTreeSet::new();
    if list.len() > 32 {
        return Err(InvalidData.into());
    }
    for device in &list {
        let mut controls = BTreeSet::new();
        if !identifier(&device.id)
            || !ids.insert(&device.id)
            || !label(&device.name)
            || !identifier(&device.kind)
            || device.leds > 512
            || device.controls.len() > 32
            || device.controls.iter().any(|c| {
                !identifier(&c.id)
                    || !controls.insert(&c.id)
                    || !label(&c.label)
                    || !c.widget.valid()
            })
        {
            return Err(InvalidData.into());
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_named_v1_directory_without_commands_is_a_manifest() {
        let mut file = json!({"api":1, "id":"pad-1", "name":"Test", "vendor":"Example"});
        let valid = serde_json::to_vec(&file).unwrap();
        assert!(Manifest::parse(&valid, "pad-1").is_ok());
        assert!(Manifest::parse(&valid, "pad-2").is_err());
        file["exe"] = json!("anything");
        assert!(Manifest::parse(&serde_json::to_vec(&file).unwrap(), "pad-1").is_err());
        for id in ["", "..", "a/b", "b.c", "S", "test:4", "foo\\bar"] {
            assert!(!identifier(id));
        }
    }

    #[test]
    fn validate_device_identity_range_and_read_only_controls() {
        let mut pad = json!({"id":"one","name":"One","kind":"mousepad","leds":512,
            "controls":[{"id":"level","label":"Brightness","type":"slider","value":70,"min":10,"max":100}]});
        let list = devices(json!({"devices":[pad]})).unwrap();
        let slider = &list[0].controls[0].widget;
        assert!(slider.accepts(&json!(100)));
        assert!(!slider.accepts(&json!(0)));
        assert!(!slider.accepts(&json!(true)));
        assert!(!Widget::Text { value: "hi".into() }.accepts(&json!("no")));
        assert!(devices(json!({"devices":[pad,pad]})).is_err());
        pad["leds"] = json!(513);
        assert!(devices(json!({"devices":[pad]})).is_err());
        pad["leds"] = json!(2);
        pad["controls"][0]["max"] = json!(10);
        assert!(devices(json!({"devices":[pad]})).is_err());
    }
}
