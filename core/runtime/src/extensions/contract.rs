//! Kontrakt v1 i v2. Tekst i zakresy z procesu sprawdzamy przed utworzeniem kontrolek.
use super::drawing::Drawing;
use super::hardware::{self, Entry};
use crate::device::LightZone;
use crate::lights::{Board, Shape, Spot};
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
    /// Od wersji 2.
    #[serde(default)]
    pub artwork: Vec<Drawing>,
    /// Od wersji 2: urządzenia na znanym protokole, bez `provider.exe`.
    #[serde(default)]
    pub hardware: Vec<Entry>,
}

pub(super) fn identifier(id: &str) -> bool {
    id.len() <= 48
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(super) fn label(text: &str) -> bool {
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
        if !(1..=2).contains(&data.api)
            || (data.api == 1 && !(data.artwork.is_empty() && data.hardware.is_empty()))
            || !hardware::valid(&data.hardware)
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
    /// Miejsca diod w kolejności `leds`. Bez nich diody stoją w jednej linii.
    #[serde(default)]
    pub lights: Vec<Light>,
    /// Klawiatura: miejsca diod liczą się na siatce klawiszy.
    pub board: Option<Grid>,
    #[serde(default)]
    pub single_colour: bool,
    /// Każda klatka trafia do trwałej pamięci, więc bez ruchomych efektów.
    #[serde(default)]
    pub still: bool,
    /// Urządzenie odpowiada na `read` i `write`.
    #[serde(default)]
    pub settings: bool,
    /// Urządzenie odpowiada na `battery`.
    #[serde(default)]
    pub battery: bool,
    /// Krótki opis pod nazwą.
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    x: f32,
    y: f32,
    zone: Option<String>,
    /// Kod HID klawisza nad diodą.
    key: Option<u8>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    columns: f32,
    #[serde(default)]
    first_row: u8,
}

impl Device {
    /// Rozmieszczenie diod, a bez niego linia wzdłuż urządzenia.
    pub fn shape(&self, element: crate::layout::Element) -> Option<Shape> {
        if self.leds == 0 {
            return None;
        }
        if self.lights.is_empty() {
            return Some(Shape::line(element, self.leds));
        }
        let spots = self.lights.iter().map(|light| Spot {
            x: light.x,
            y: light.y,
            name: light.zone.as_deref().and_then(LightZone::from_name),
            key: light.key,
        });
        Some(match self.board {
            Some(Grid { columns, first_row }) => Shape::board(Board { columns, first_row }, spots),
            None => Shape::zones(spots),
        })
    }

    fn has_valid_lights(&self) -> bool {
        let inside = |value: f32| (0.0..=1.0).contains(&value);
        self.leds <= 512
            && (self.lights.is_empty() || self.lights.len() == self.leds)
            && self.lights.iter().all(|light| {
                let zone = light.zone.as_deref();
                inside(light.x)
                    && inside(light.y)
                    && zone.is_none_or(|zone| LightZone::from_name(zone).is_some())
            })
            && self
                .board
                .is_none_or(|grid| (3.0..=30.0).contains(&grid.columns) && grid.first_row <= 1)
    }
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
            || !device.has_valid_lights()
            || !(device.note.is_empty() || label(&device.note))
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
        file["artwork"] =
            json!([{"kind":"mouse","models":["a"],"file":"a.svg","width":1,"height":1}]);
        let with_artwork = serde_json::to_vec(&file).unwrap();
        assert!(Manifest::parse(&with_artwork, "pad-1").is_err());
        file["api"] = json!(2);
        let second = serde_json::to_vec(&file).unwrap();
        assert_eq!(Manifest::parse(&second, "pad-1").unwrap().artwork.len(), 1);
        file["api"] = json!(3);
        assert!(Manifest::parse(&serde_json::to_vec(&file).unwrap(), "pad-1").is_err());
        file["api"] = json!(1);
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

    #[test]
    fn lights_have_places_or_stand_in_a_line() {
        use crate::layout::Element;
        let mut mouse = json!({"id":"one","name":"One","kind":"mouse","leds":2,
            "lights":[{"x":0.5,"y":0.3,"zone":"wheel"},{"x":0.5,"y":0.8,"key":4}]});
        let list = devices(json!({"devices":[mouse]})).unwrap();
        let shape = list[0].shape(Element::Mouse).unwrap();
        assert_eq!(shape.spots()[0].name, Some(LightZone::Wheel));
        assert_eq!(shape.spots()[1].key, Some(4));
        for (field, value) in [
            ("leds", json!(3)),
            ("note", json!("a\nb")),
            ("board", json!({"columns": 0.0})),
            ("lights", json!([{"x":0.5,"y":2.0},{"x":0.5,"y":0.5}])),
            (
                "lights",
                json!([{"x":0.5,"y":0.1,"zone":"Logo"},{"x":0.5,"y":0.5}]),
            ),
        ] {
            let mut bad = mouse.clone();
            bad[field] = value;
            assert!(devices(json!({"devices":[bad]})).is_err(), "{field}");
        }
        mouse["lights"] = json!([]);
        let list = devices(json!({"devices":[mouse]})).unwrap();
        assert_eq!(
            list[0].shape(Element::Mouse),
            Some(Shape::line(Element::Mouse, 2))
        );
    }
}
