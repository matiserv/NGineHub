//! Etykiety interfejsu są niezależne od wyglądu i indeksów LED przesyłanych
//! do sprzętu. Kluczem urządzenia jest ten sam identyfikator co w lights.json.
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

pub type Names = BTreeMap<String, String>;
pub const LIMIT: usize = 40;

pub fn valid(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= LIMIT
        && !name.contains(char::is_control)
        && !name.contains(['\u{2028}', '\u{2029}'])
}

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("rgb-zone-names.json"))
}

fn names(all: &super::Entries, device: &str) -> io::Result<Names> {
    let Some(value) = all.get(device) else {
        return Ok(Names::default());
    };
    let names: Names = serde_json::from_value(value.clone())?;
    if names.values().any(|name| !valid(name)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(names)
}

pub fn load(device: &str) -> io::Result<Names> {
    names(&super::entries(&file()?)?, device)
}

pub fn rename(device: &str, zone: &str, name: Option<&str>) -> io::Result<Names> {
    change(&file()?, device, zone, name)
}

fn change(path: &Path, device: &str, zone: &str, name: Option<&str>) -> io::Result<Names> {
    if device.trim().is_empty() || zone.trim().is_empty() || name.is_some_and(|s| !valid(s)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = super::lock(path)?;
    // Drugi panel mógł zapisać inny kanał od chwili otwarcia strony.
    let mut all = super::entries(path)?;
    let mut current = names(&all, device)?;
    if let Some(name) = name {
        current.insert(zone.to_owned(), name.trim().to_owned());
    } else {
        current.remove(zone);
    }
    if current.is_empty() {
        all.remove(device);
    } else {
        all.insert(device.to_owned(), serde_json::to_value(&current)?);
    }
    if serde_json::to_vec_pretty(&all)?.len() as u64 > super::MAX_FILE_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    super::write(path, &all)?;
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_devices_and_reset_one_output_only() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("names.json");
        change(&path, "board/a", "D_LED1", Some("  Wentylatory ")).unwrap();
        change(&path, "board/a", "D_LED2", Some("Pasek")).unwrap();
        change(&path, "board/b", "D_LED1", Some("Obudowa")).unwrap();
        let all = super::super::entries(&path).unwrap();
        assert_eq!(names(&all, "board/a").unwrap()["D_LED1"], "Wentylatory");
        assert_eq!(names(&all, "board/b").unwrap()["D_LED1"], "Obudowa");
        assert_eq!(
            change(&path, "board/a", "D_LED1", None).unwrap(),
            Names::from([("D_LED2".into(), "Pasek".into())])
        );
        assert!(change(&path, "board/a", "D_LED2", None).unwrap().is_empty());
        let all = super::super::entries(&path).unwrap();
        assert!(!all.contains_key("board/a"));
        assert_eq!(names(&all, "board/b").unwrap()["D_LED1"], "Obudowa");
    }
    #[test]
    fn aliases_reject_invalid_names_and_preserve_broken_files() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("names.json");
        assert!(valid(&"ż".repeat(LIMIT)));
        for bad in [
            "",
            "  ",
            "a\nb",
            "a\0b",
            "a\u{2028}b",
            &"ż".repeat(LIMIT + 1),
        ] {
            assert!(change(&path, "board/a", "D_LED1", Some(bad)).is_err());
        }
        assert!(!path.exists());
        std::fs::write(&path, "broken").unwrap();
        assert!(change(&path, "board/a", "D_LED1", Some("Wentylatory")).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
    }
}
