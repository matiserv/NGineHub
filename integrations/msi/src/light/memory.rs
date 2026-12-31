//! Ostatni efekt zapisany w urządzeniu przez program. Mysz nie potrafi go
//! podać, a stacja podaje kolory niedokładnie.

use std::{
    collections::HashMap,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
};

use super::Data;

static KNOWN: LazyLock<Mutex<HashMap<String, Option<Data>>>> = LazyLock::new(Mutex::default);

pub fn load(id: &str) -> Option<Data> {
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    *known
        .entry(id.to_owned())
        .or_insert_with(|| read(&path(id).ok()?))
}

/// Efekt jest już w urządzeniu. Bez pliku panel po ponownym uruchomieniu
/// pokaże wartości początkowe, o czym sam uprzedza.
pub fn store(id: &str, data: &Data) {
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    known.insert(id.to_owned(), Some(*data));
    if let Err(error) = path(id).and_then(|path| write(&path, data)) {
        ngine_core::trace::note("msi", format_args!("light memory: {error}"));
    }
}

/// Brak pliku lub uszkodzona treść oznacza, że nic nie pamiętamy.
fn read(path: &Path) -> Option<Data> {
    let text = fs::read_to_string(path).ok()?;
    let bytes: Option<Vec<u8>> = text
        .split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).ok())
        .collect();
    bytes?.try_into().ok()
}

fn write(path: &Path, data: &Data) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, data.map(|byte| format!("{byte:02x}")).join(" "))
}

/// Nazwa pliku pochodzi z identyfikatora, więc nie może wskazać innego folderu.
fn path(id: &str) -> io::Result<PathBuf> {
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(ngine_platform::data_dir()?
        .join("msi")
        .join(format!("{id}.light")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_effect_survives_a_restart_and_a_damaged_file_is_ignored() {
        let folder = std::env::temp_dir().join(format!("ngine-msi-{}", std::process::id()));
        let path = folder.join("new").join("mouse.light");
        let data = [5, 2, 3, 1, 2, 2, 0, 0, 255, 255, 255, 0, 255];
        write(&path, &data).unwrap();
        assert_eq!(read(&path), Some(data));
        for damaged in [
            "",
            "05 02",
            "05 zz",
            "05 02 03 01 02 02 00 00 ff ff ff 00 ff 00",
        ] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(read(&path), None, "{damaged}");
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_instance_cannot_leave_its_folder() {
        assert!(path("..\\..\\config").is_err());
        assert!(path(&"/".repeat(32)).is_err());
    }
}
