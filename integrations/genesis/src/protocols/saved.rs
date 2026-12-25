//! Ostatnio zapisane wartości urządzeń, które nie pozwalają ich odczytać.
//! Każdy egzemplarz ma własny plik w `%LOCALAPPDATA%\NGineHub\genesis`.

use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use ngine_core::device::{Setting, Settings, Value};

/// Kolejność kontrolek: efekt jest przed ustawieniami, które od niego zależą.
pub fn values(settings: &Settings) -> Vec<(Setting, Value)> {
    settings
        .topics()
        .into_iter()
        .flat_map(|(_, controls)| controls)
        .map(|(setting, input)| (setting, input.value()))
        .collect()
}

/// Brak pliku lub uszkodzona treść oznacza wartości początkowe.
pub fn load(instance: &str) -> Vec<(Setting, Value)> {
    path(instance)
        .and_then(|path| read(&path))
        .unwrap_or_default()
}

pub fn store(instance: &str, values: &[(Setting, Value)]) -> io::Result<()> {
    write(&path(instance)?, values)
}

fn read(path: &Path) -> io::Result<Vec<(Setting, Value)>> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn write(path: &Path, values: &[(Setting, Value)]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, serde_json::to_vec(values)?)
}

/// Nazwa pliku pochodzi z identyfikatora, więc nie może wskazać innego folderu.
fn path(instance: &str) -> io::Result<PathBuf> {
    if instance.len() != 32 || !instance.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .ok_or(ErrorKind::NotFound)?;
    Ok(local
        .join("NGineHub")
        .join("genesis")
        .join(format!("{instance}.json")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::config::Rgb;

    #[test]
    fn values_survive_a_restart_and_a_damaged_file_is_ignored() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new").join("mouse.json");
        let values = [
            (Setting::Effect, Value::Number(3)),
            (Setting::GameMode, Value::Toggle(true)),
            (Setting::DpiStageColour(2), Value::Colour(Rgb(1, 2, 3))),
        ];
        write(&path, &values).unwrap();
        assert_eq!(read(&path).unwrap(), values);
        fs::write(&path, "[[").unwrap();
        assert!(read(&path).is_err());
    }

    #[test]
    fn an_instance_cannot_leave_its_folder() {
        assert!(path("..\\..\\config").is_err());
        assert!(path(&"/".repeat(32)).is_err());
    }
}
