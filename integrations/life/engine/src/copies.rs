//! Kopie pamięci myszy sprzed pierwszego zapisu, w folderze obok ustawień.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use lifengine_core::config::Config;
use lifengine_device::gadget::Sector;

pub fn folder(gadget: &str) -> PathBuf {
    Config::path().with_file_name("kopie").join(gadget)
}

/// Zapisuje dawną zawartość sektora. Istniejącej kopii nie rusza, bo to ona
/// pokazuje pamięć sprzed zmian.
pub fn keep(folder: &Path, sector: u16, bytes: &[u8]) -> Result<()> {
    let path = folder.join(format!("{sector:04X}.bin"));
    if path.exists() {
        return Ok(());
    }
    fs::create_dir_all(folder)?;
    let temp = path.with_extension("tmp");
    fs::write(&temp, bytes)?;
    fs::rename(&temp, &path)?;
    Ok(())
}

/// Wszystkie kopie. Bez folderu nie ma żadnej.
pub fn read(folder: &Path) -> Result<Vec<Sector>> {
    let files = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        files => files?,
    };
    let mut list = Vec::new();
    for file in files {
        let path = file?.path();
        if path.extension().is_some_and(|e| e == "bin") {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let sector =
                u16::from_str_radix(&name, 16).context(ngine_core::t!("life.error.backup_file"))?;
            list.push((sector, fs::read(&path)?));
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_copy_stays() {
        let folder = std::env::temp_dir().join(format!("lifengine-kopie-{}", std::process::id()));
        assert!(read(&folder).unwrap().is_empty());
        keep(&folder, 2, &[1, 2, 3]).unwrap();
        keep(&folder, 2, &[9]).unwrap();
        keep(&folder, 0, &[4]).unwrap();
        let mut list = read(&folder).unwrap();
        list.sort();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(list, [(0, vec![4]), (2, vec![1, 2, 3])]);
    }
}
