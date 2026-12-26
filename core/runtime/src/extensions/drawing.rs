//! Własny rysunek urządzenia z paczki. Plik pochodzi od kogoś z zewnątrz, więc
//! nie może sięgać po inne pliki ani po sieć.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, ErrorKind::InvalidData, Read},
    path::Path,
    sync::Arc,
};

use serde::Deserialize;

use super::contract::label;
use crate::device::{LightZone, MouseButton};

const MAX_FILE: u64 = 512 * 1024;
const MAX_DRAWINGS: usize = 16;
const MAX_MARKS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Inside,
}

/// Miejsce na rysunku od 0.0 do 1.0 i strona, po której stoi podpis.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub side: Side,
}

/// Blok klawiszy na obudowie. `columns` to jego szerokość w klawiszach.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyBlock {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub columns: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    pub kind: String,
    /// Nazwy modeli, do których pasuje rysunek.
    pub models: Vec<String>,
    file: String,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    buttons: BTreeMap<String, Mark>,
    #[serde(default)]
    zones: BTreeMap<String, Mark>,
    #[serde(default)]
    pub parts: BTreeMap<String, Mark>,
    #[serde(default)]
    pub keys: Option<KeyBlock>,
    #[serde(skip)]
    pub picture: Picture,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    Svg(Arc<str>),
    Png(Arc<[u8]>),
}

impl Default for Picture {
    fn default() -> Self {
        Self::Svg("".into())
    }
}

impl Drawing {
    pub fn buttons(&self) -> impl Iterator<Item = (MouseButton, Mark)> {
        let named = self.buttons.iter();
        named.filter_map(|(name, mark)| Some((MouseButton::from_name(name)?, *mark)))
    }

    pub fn zones(&self) -> impl Iterator<Item = (LightZone, Mark)> {
        let named = self.zones.iter();
        named.filter_map(|(name, mark)| Some((LightZone::from_name(name)?, *mark)))
    }

    fn valid(&self) -> bool {
        let size = 1.0..=10_000.0;
        let ratio = self.width / self.height;
        let part = 0.0..=1.0;
        let mut marks = self.buttons.values().chain(self.zones.values());
        let count = self.buttons.len() + self.zones.len() + self.parts.len();
        size.contains(&self.width)
            && size.contains(&self.height)
            && (0.1..=10.).contains(&ratio)
            && (1..=16).contains(&self.models.len())
            && self.models.iter().all(|model| label(model))
            && count <= MAX_MARKS
            && self.buttons().count() == self.buttons.len()
            && self.zones().count() == self.zones.len()
            && marks.all(|mark| part.contains(&mark.x) && part.contains(&mark.y))
            && self
                .parts
                .values()
                .all(|mark| part.contains(&mark.x) && part.contains(&mark.y))
            && self.keys.is_none_or(|keys| {
                part.contains(&keys.x)
                    && part.contains(&keys.y)
                    && (0.05..=1.0).contains(&keys.width)
                    && (1.0..=30.0).contains(&keys.columns)
            })
    }
}

/// Czyta pliki rysunków z katalogu paczki. Ich treść dokłada do skrótu, żeby
/// zgoda użytkownika obejmowała także wygląd.
pub(super) fn load(
    folder: &Path,
    drawings: &mut [Drawing],
    mut hash: impl FnMut(&[u8]),
) -> io::Result<()> {
    if drawings.len() > MAX_DRAWINGS {
        return Err(InvalidData.into());
    }
    let mut files = BTreeMap::new();
    let names: BTreeSet<_> = drawings
        .iter()
        .map(|drawing| drawing.file.clone())
        .collect();
    for name in names {
        let picture = read(folder, &name, &mut hash)?;
        files.insert(name, picture);
    }
    for drawing in drawings {
        if !drawing.valid() {
            return Err(InvalidData.into());
        }
        drawing.picture = files[&drawing.file].clone();
    }
    Ok(())
}

fn read(folder: &Path, name: &str, hash: &mut impl FnMut(&[u8])) -> io::Result<Picture> {
    let (stem, kind) = name.rsplit_once('.').ok_or(InvalidData)?;
    if !super::contract::identifier(stem) {
        return Err(InvalidData.into());
    }
    let path = folder.join(name);
    super::ordinary(&path, false)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(InvalidData.into());
    }
    hash(&(bytes.len() as u64).to_le_bytes());
    hash(&bytes);
    match kind {
        "svg" => {
            let text = String::from_utf8(bytes).map_err(|_| InvalidData)?;
            if !is_self_contained(&text) {
                return Err(InvalidData.into());
            }
            Ok(Picture::Svg(text.into()))
        }
        "png" if fits(&bytes) => Ok(Picture::Png(bytes.into())),
        _ => Err(InvalidData.into()),
    }
}

/// Odnośniki tylko do wnętrza tego samego pliku. Ścieżka sieciowa w obrazie
/// zdradziłaby dane logowania użytkownika obcemu serwerowi.
fn is_self_contained(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    let is_inside = |after: &str| {
        let value = after.trim_start_matches(|c: char| c.is_whitespace() || "='\"(".contains(c));
        value.starts_with('#')
            || value.starts_with("data:image/png;base64,")
            || value.starts_with("data:image/jpeg;base64,")
    };
    lower.contains("<svg")
        && lower.contains("viewbox=")
        && !lower.contains("<!doctype")
        && !lower.contains("<!entity")
        && !lower.contains("@import")
        && ["href", "url("].iter().all(|word| {
            lower
                .match_indices(word)
                .all(|(at, _)| is_inside(&lower[at + word.len()..]))
        })
}

/// Mały plik PNG może opisywać obraz, który nie zmieści się w pamięci.
fn fits(png: &[u8]) -> bool {
    let side = |at: usize| {
        let bytes = png.get(at..at + 4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    png.starts_with(b"\x89PNG\r\n\x1a\n")
        && [16, 20]
            .iter()
            .all(|at| side(*at).is_some_and(|side| (1..=4096).contains(&side)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_cannot_reach_outside_its_file() {
        let svg = |inside: &str| format!("<svg viewBox='0 0 1 1'>{inside}</svg>");
        for fine in [
            "<path fill='url(#a)'/>",
            "<use href='#a'/><use xlink:href = \"#b\"/>",
            "<image href='data:image/png;base64,AA=='/>",
        ] {
            assert!(is_self_contained(&svg(fine)), "{fine}");
        }
        for bad in [
            r"<image href='\\server\share\a.png'/>",
            "<image href='&#x5c;&#x5c;server/a.png'/>",
            "<image HREF='https://example.com/a.png'/>",
            "<image xlink:href='file:///C:/a.png'/>",
            "<path fill='url(http://example.com)'/>",
            "<image href='data:image/svg+xml;base64,AA=='/>",
            "<style>@import 'a.css'</style>",
        ] {
            assert!(!is_self_contained(&svg(bad)), "{bad}");
        }
        assert!(!is_self_contained("<!DOCTYPE a><svg viewBox='0 0 1 1'/>"));
        assert!(!is_self_contained("<svg width='1'/>"));
    }

    #[test]
    fn a_picture_that_would_fill_the_memory_is_refused() {
        let png = |side: u32| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend(side.to_be_bytes());
            bytes.extend(side.to_be_bytes());
            bytes
        };
        assert!(fits(&png(512)));
        assert!(!fits(&png(100_000)));
        assert!(!fits(&png(0)));
        assert!(!fits(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn files_stay_in_the_package_and_change_its_digest() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("pad.svg"), "<svg viewBox='0 0 1 1'/>").unwrap();
        let drawing = |file: &str, zone: &str| -> Drawing {
            serde_json::from_value(serde_json::json!({
                "kind": "mousepad", "models": ["Pad"], "file": file, "width": 300, "height": 200,
                "zones": {zone: {"x": 0.5, "y": 0.5, "side": "left"}}
            }))
            .unwrap()
        };
        let mut seen = Vec::new();
        let mut good = [drawing("pad.svg", "logo")];
        load(folder.path(), &mut good, |part| {
            seen.extend_from_slice(part)
        })
        .unwrap();
        assert!(matches!(&good[0].picture, Picture::Svg(text) if text.starts_with("<svg")));
        assert!(seen.ends_with(b"/>"));
        assert_eq!(good[0].zones().next().unwrap().0, LightZone::Logo);
        for (file, zone) in [
            ("../pad.svg", "logo"),
            ("pad.exe", "logo"),
            ("pad.svg", "Logo"),
        ] {
            assert!(load(folder.path(), &mut [drawing(file, zone)], |_| ()).is_err());
        }
    }
}
