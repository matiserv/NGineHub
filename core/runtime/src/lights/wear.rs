//! Zgoda użytkownika na obraz w urządzeniu, które zapisuje każdy kolor na
//! stałe. Częste zapisy zużywają pamięć, więc bez zgody takie urządzenie nie
//! dostaje klatek. Obok zgody leży kopia świateł sprzed pierwszej klatki. Bez
//! niej nie byłoby do czego wrócić, także po awarii programu.
use super::{Canvas, Path, PathBuf, entries, io, lock, write};
use crate::device::{Identity, Settings, history::Point};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Światła użytkownika z jednego profilu urządzenia.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Kept {
    pub lights: Point,
    /// Kolory efektu, którym malujemy. Widać je dopiero po jego włączeniu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Point>,
}

/// Wpis jednego egzemplarza. Pola z nowszej wersji zostają w pliku.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    #[serde(default)]
    pub allowed: bool,
    /// Brak, gdy kolory wysyła sterownik marki, a zgoda tylko go odblokowuje.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Canvas>,
    /// Za tym samym odbiornikiem może stanąć inny model.
    #[serde(default)]
    pub(super) model: Identity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) own: Vec<Kept>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Row {
    /// W urządzeniu mogły zostać nasze kolory.
    pub fn is_owed(&self) -> bool {
        !self.own.is_empty()
    }

    fn is_empty(&self) -> bool {
        !self.allowed && self.own.is_empty() && self.rest.is_empty()
    }
}

#[cfg(not(test))]
pub(super) fn folder() -> io::Result<PathBuf> {
    ngine_platform::data_dir()
}

/// Każdy test ma własny plik zgód i blokady. Kolejne otwarcia urządzenia
/// w tym samym teście nadal odczytują tę samą kopię świateł.
#[cfg(test)]
pub(super) fn folder() -> io::Result<PathBuf> {
    thread_local! {
        static ROOT: tempfile::TempDir = tempfile::tempdir().expect("RGB test directory");
    }
    Ok(ROOT.with(|dir| dir.path().to_owned()))
}

fn file() -> io::Result<PathBuf> {
    Ok(folder()?.join("rgb-wear.json"))
}

fn read(path: &Path) -> io::Result<BTreeMap<String, Row>> {
    let rows = entries(path)?.into_iter();
    Ok(rows
        .filter_map(|(key, row)| Some((key, serde_json::from_value(row).ok()?)))
        .collect())
}

/// Wpisu, którego nie rozumiemy, nie zastępujemy. Może w nim być kopia świateł.
fn change(path: &Path, key: &str, change: impl FnOnce(&mut Row)) -> io::Result<()> {
    if key.trim().is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lock(path)?;
    let mut all = entries(path)?;
    let mut row: Row = match all.remove(key) {
        Some(row) => serde_json::from_value(row)?,
        None => Row::default(),
    };
    change(&mut row);
    if !row.is_empty() {
        all.insert(key.to_owned(), serde_json::to_value(row)?);
    }
    write(path, &all)
}

/// Wpisy według `lights::key`.
pub fn all() -> io::Result<BTreeMap<String, Row>> {
    read(&file()?)
}

pub(super) fn row(key: &str) -> io::Result<Option<Row>> {
    Ok(all()?.remove(key))
}

/// Tylko po wyraźnej zgodzie użytkownika, który widział ostrzeżenie.
/// `settings` to odczyt, który miał wtedy przed sobą.
pub fn allow(key: &str, canvas: Option<Canvas>, settings: &Settings) -> io::Result<()> {
    change(&file()?, key, |row| {
        row.allowed = true;
        row.canvas = canvas;
        row.model = settings.identity.clone();
    })
}

/// Kopia świateł zostaje, dopóki nie wrócą do urządzenia.
pub fn refuse(key: &str) -> io::Result<()> {
    change(&file()?, key, |row| row.allowed = false)
}

pub(super) fn keep(key: &str, kept: Kept) -> io::Result<()> {
    change(&file()?, key, |row| {
        row.own.retain(|old| !old.lights.same_lights(&kept.lights));
        row.own.push(kept);
    })
}

pub(super) fn forget(key: &str, lights: &Point) -> io::Result<()> {
    change(&file()?, key, |row| {
        row.own.retain(|old| !old.lights.same_lights(lights));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Rgb,
        device::{Input, Origin, Profiles, Setting, Storage},
    };

    #[test]
    fn parallel_fixtures_do_not_contend_for_the_same_file() {
        let path = file().unwrap();
        let _guard = lock(&path).unwrap();
        std::thread::spawn(|| {
            change(&file().unwrap(), "board", |row| row.allowed = true).unwrap();
            assert!(row("board").unwrap().unwrap().allowed);
        })
        .join()
        .unwrap();
        assert_eq!(file().unwrap(), path);
        assert!(row("board").unwrap().is_none());
    }

    fn lights(profile: u8, colour: Rgb) -> Kept {
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::Colour(1), Input::Colour(colour));
        settings.profiles = Some(Profiles {
            active: profile,
            count: 3,
        });
        Kept {
            lights: Point::lights_of(&settings).unwrap(),
            canvas: None,
        }
    }

    #[test]
    fn nothing_is_allowed_until_the_user_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("NGineHub").join("rgb-wear.json");
        assert!(read(&path).unwrap().is_empty());
        change(&path, "mouse/a", |row| row.allowed = true).unwrap();
        let rows = read(&path).unwrap();
        assert!(rows["mouse/a"].allowed && !rows["mouse/a"].is_owed());
        assert!(!rows.contains_key("mouse/b"));
        change(&path, "mouse/a", |row| row.allowed = false).unwrap();
        assert!(read(&path).unwrap().is_empty());
    }

    #[test]
    fn a_refusal_keeps_the_copy_until_the_lights_are_back() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("rgb-wear.json");
        let (first, second) = (lights(1, Rgb(1, 2, 3)), lights(2, Rgb(4, 5, 6)));
        change(&path, "a", |row| {
            row.allowed = true;
            row.own = vec![first.clone(), second.clone()];
        })
        .unwrap();
        change(&path, "a", |row| row.allowed = false).unwrap();
        let rows = read(&path).unwrap();
        assert!(!rows["a"].allowed);
        assert_eq!(rows["a"].own, [first.clone(), second]);
        // Kopie różnych profili nie zastępują się nawzajem.
        assert!(!rows["a"].own[1].lights.same_lights(&first.lights));
    }

    #[test]
    fn unknown_fields_survive_and_a_broken_file_is_never_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("rgb-wear.json");
        std::fs::write(
            &path,
            r#"{"a":{"allowed":true,"limit":9},"b":{"allowed":"later"}}"#,
        )
        .unwrap();
        let rows = read(&path).unwrap();
        assert!(rows["a"].allowed && !rows.contains_key("b"));
        change(&path, "a", |row| row.allowed = false).unwrap();
        assert!(change(&path, "b", |row| row.allowed = true).is_err());
        let left = entries(&path).unwrap();
        assert_eq!(left["a"]["limit"], 9);
        assert_eq!(left["b"], serde_json::json!({"allowed": "later"}));
        std::fs::write(&path, "{").unwrap();
        assert!(change(&path, "a", |row| row.allowed = true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
    }
}
