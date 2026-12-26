//! Dawne kolory testowe z plików `*-rgb.json` przenosimy raz do wspólnego
//! zapisu wyglądu. Potem plik znika.
use super::{Hardware, brand, built_in_id, kind};
use ngine_core::{
    config::{Effect, Lighting, Rgb},
    lights::{self, Look},
    openrgb::Controller,
};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::PathBuf,
};

#[derive(Deserialize)]
struct Colors {
    test: Rgb,
    #[serde(default = "untouched")]
    secondary: Rgb,
    background: Rgb,
}

/// Drugi kolor, którego użytkownik nigdy nie zmienił.
fn untouched() -> Rgb {
    Rgb(60, 135, 255)
}

#[derive(Deserialize)]
struct Saved {
    vendor: String,
    name: String,
    location: String,
    #[serde(default)]
    instance: Option<String>,
    kind: u32,
    colors: Colors,
}

const LIMIT: u64 = 256 * 1024;

/// Czarny kolor oznaczał zgaszenie na próbę, więc nie gasimy nim urządzenia
/// przy każdym starcie.
fn look(colors: &Colors) -> Option<Look> {
    if colors.test == Rgb::default() {
        return None;
    }
    let gradient = colors.secondary != untouched();
    Some(Look {
        lighting: Lighting {
            effect: if gradient {
                Effect::Gradient
            } else {
                Effect::Solid
            },
            color: colors.test,
            accent: colors.secondary,
            background: colors.background,
            ..Default::default()
        },
        ..Default::default()
    })
}

fn convert(hardware: Hardware, bytes: &[u8]) -> io::Result<Vec<(String, Look)>> {
    let saved: Vec<Saved> = serde_json::from_slice(bytes)?;
    let looks = saved.into_iter().filter_map(|saved| {
        let look = look(&saved.colors)?;
        let device = Controller {
            vendor: saved.vendor,
            name: saved.name,
            location: saved.location,
            kind: saved.kind,
            leds: 1,
        };
        let part = kind((hardware.position)(&device)).art();
        let id = saved.instance;
        let id = id.unwrap_or_else(|| built_in_id(hardware.family, &device));
        Some((lights::key(part, &id), look))
    });
    Ok(looks.collect())
}

fn path(hardware: Hardware) -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let file = format!("{}-rgb.json", brand(hardware.family));
    local
        .is_absolute()
        .then(|| local.join("NGineHub").join(file))
}

/// Tylko w tle. `known` to klucze, które mają już nowy zapis.
pub(crate) fn run(hardware: Hardware, known: &HashSet<String>) {
    let Some(path) = path(hardware) else { return };
    let Ok(file) = File::open(&path) else { return };
    let mut bytes = Vec::new();
    if file.take(LIMIT).read_to_end(&mut bytes).is_err() {
        return;
    }
    // Uszkodzonego pliku nikt już nie przeczyta, ale nie nam go kasować.
    let Ok(looks) = convert(hardware, &bytes) else {
        return;
    };
    let mut new = looks.iter().filter(|(key, _)| !known.contains(key));
    if new.all(|(key, look)| lights::adopt(key, look).is_ok()) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{layout::Element, openrgb::Family};

    const HARDWARE: Hardware = Hardware {
        family: Family::Gigabyte,
        read: || Ok(Vec::new()),
        matches: |_| true,
        position: |device| match device.kind {
            1 => Element::Ram,
            6 => Element::Mouse,
            _ => Element::Motherboard,
        },
        instance: |_| None,
    };

    #[test]
    fn old_colours_become_a_solid_look_or_a_gradient_under_the_new_key() {
        let json = br#"[
            {"vendor":"Gigabyte","name":"B550","location":"HID: A#1","kind":0,
             "colors":{"test":[56,0,0],"secondary":[60,135,255],"background":[1,2,3]}},
            {"vendor":"Gigabyte","name":"DRAM","location":"I2C: 2","kind":1,
             "colors":{"test":[9,9,9],"secondary":[0,0,7],"background":[0,0,0]}},
            {"vendor":"Gigabyte","name":"M2","location":"","instance":"usb","kind":6,
             "colors":{"test":[1,1,1],"background":[0,0,0]}},
            {"vendor":"Gigabyte","name":"Dark","location":"x","kind":0,
             "colors":{"test":[0,0,0],"background":[0,0,0]}}
        ]"#;
        let looks = convert(HARDWARE, json).unwrap();
        let keys: Vec<_> = looks.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "motherboard/gigabyte:b550@hid: a#1",
                "motherboard/gigabyte:dram@i2c: 2",
                "mouse/usb"
            ]
        );
        let light = |index: usize| &looks[index].1.lighting;
        assert_eq!(light(0).effect, Effect::Solid);
        assert_eq!(light(0).color, Rgb(56, 0, 0));
        assert_eq!(light(0).background, Rgb(1, 2, 3));
        assert_eq!(light(1).effect, Effect::Gradient);
        assert_eq!(light(1).accent, Rgb(0, 0, 7));
        assert_eq!(light(2).effect, Effect::Solid);
        assert!(convert(HARDWARE, b"[{").is_err());
    }
}
