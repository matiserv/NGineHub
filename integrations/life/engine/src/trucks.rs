//! Dodatek z obrotami dla Euro Truck Simulator 2 i American Truck Simulator.
//! Leży w folderze gry, a gra sama pyta o zgodę na jego użycie.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use lifengine_core::Truck;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;

const GAMES: [&str; 2] = ["Euro Truck Simulator 2", "American Truck Simulator"];
const PLUGIN: &str = "lifengine_ets2.dll";

/// Zainstalowane gry i czy mają nasz dodatek.
pub fn list() -> Vec<Truck> {
    let games = folders().into_iter();
    games
        .map(|(name, folder)| Truck {
            name,
            plugin: plugin(&folder).exists(),
        })
        .collect()
}

fn plugin(game: &Path) -> PathBuf {
    game.join(r"bin\win_x64\plugins").join(PLUGIN)
}

/// Dodaje dodatek do wszystkich znalezionych gier albo usuwa go z nich.
pub fn set(on: bool) -> Result<()> {
    let source = std::env::current_exe()?.with_file_name(PLUGIN);
    for (name, folder) in folders() {
        let target = plugin(&folder);
        if on {
            let parent = target
                .parent()
                .context(ngine_core::t!("life.error.game_path"))?;
            fs::create_dir_all(parent)?;
            fs::copy(&source, &target).with_context(|| ngine_core::t!("life.error.plugin_copy"))?;
        } else if target.exists() {
            fs::remove_file(&target).with_context(|| ngine_core::t!("life.error.plugin_remove"))?;
        }
    }
    Ok(())
}

fn folders() -> Vec<(String, PathBuf)> {
    let Some(steam) = steam() else {
        return Vec::new();
    };
    let list = fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf"));
    let mut libraries = libraries(&list.unwrap_or_default());
    if !libraries.contains(&steam) {
        libraries.push(steam);
    }
    let mut found = Vec::new();
    for library in libraries {
        for name in GAMES {
            let folder = library.join(r"steamapps\common").join(name);
            if folder.join(r"bin\win_x64").is_dir() {
                found.push((name.to_string(), folder));
            }
        }
    }
    found
}

fn steam() -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Valve\\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    result.ok().ok()?;
    let length = buffer.iter().position(|c| *c == 0)?;
    // Steam zapisuje ukośniki w drugą stronę.
    Some(PathBuf::from(
        String::from_utf16_lossy(&buffer[..length]).replace('/', "\\"),
    ))
}

/// Foldery bibliotek z pliku Steam: wiersze `"path"  "D:\\Gry"`.
fn libraries(text: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        let value = line.trim().strip_prefix("\"path\"")?.trim();
        let value = value.strip_prefix('"')?.strip_suffix('"')?;
        Some(PathBuf::from(value.replace(r"\\", r"\")))
    };
    text.lines().filter_map(path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_libraries_are_read() {
        let text = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\
                    \t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Gry\"\n\t}\n}\n";
        let expected = [r"C:\Program Files (x86)\Steam", r"D:\Gry"].map(PathBuf::from);
        assert_eq!(libraries(text), expected);
    }
}
