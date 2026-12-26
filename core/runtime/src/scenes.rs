//! Zapisane wyglądy wspólnego RGB. Użytkownik, reguła albo inny program
//! przełącza je jednym poleceniem, na stałe lub na chwilę.

use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::desk::{SyncProfile, media::remove_unused};

pub(crate) const FILE: &str = "scenes.json";
const MAX_SCENES: usize = 64;
const MAX_BYTES: u64 = 512 * 1024;
const MAX_NAME: usize = 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: u32,
    pub name: String,
    pub profile: SyncProfile,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenes {
    pub list: Vec<Scene>,
    /// Wygląd sprzed zmiany na chwilę. Zostaje w pliku, więc zamknięcie
    /// programu w tym czasie nie zgubi ustawień użytkownika.
    pub waiting: Option<SyncProfile>,
}

impl Scenes {
    fn path() -> io::Result<PathBuf> {
        let folder = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())
            .ok_or(io::ErrorKind::NotFound)?;
        Ok(folder.join("NGineHub").join(FILE))
    }

    pub fn load() -> io::Result<Self> {
        Self::read(&Self::path()?)
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(&Self::path()?)
    }

    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(MAX_BYTES).read_to_string(&mut text)?;
        serde_json::from_str(&text).map_err(io::Error::other)
    }

    /// Kasuje też obrazy i skrypty, których nie używa już żaden wygląd ani
    /// bieżące światła.
    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        let before = Self::read(path);
        let mut temp = tempfile::NamedTempFile::new_in(folder)?;
        temp.write_all(&serde_json::to_vec_pretty(self)?)?;
        temp.persist(path).map_err(|error| error.error)?;
        if let (Ok(before), Ok(current)) = (before, SyncProfile::read(&folder.join("desk.json"))) {
            let mut kept = self.files(folder);
            kept.extend(current.files(folder));
            remove_unused(before.files(folder), &kept);
        }
        Ok(())
    }

    pub(crate) fn files(&self, folder: &Path) -> Vec<PathBuf> {
        let profiles = self.list.iter().map(|scene| &scene.profile);
        let all = profiles.chain(&self.waiting);
        all.flat_map(|profile| profile.files(folder)).collect()
    }

    /// Numer nowego wyglądu. `None`, gdy nazwa jest pusta albo lista pełna.
    /// Ta sama nazwa zastępuje poprzedni wygląd.
    pub fn keep(&mut self, name: &str, profile: SyncProfile) -> Option<u32> {
        let name: String = name.trim().chars().take(MAX_NAME).collect();
        if name.is_empty() {
            return None;
        }
        if let Some(old) = self.list.iter_mut().find(|scene| scene.name == name) {
            old.profile = profile;
            return Some(old.id);
        }
        if self.list.len() >= MAX_SCENES {
            return None;
        }
        let id = self.list.iter().map(|scene| scene.id).max().unwrap_or(0) + 1;
        self.list.push(Scene { id, name, profile });
        Some(id)
    }

    pub fn find(&self, id: u32) -> Option<&Scene> {
        self.list.iter().find(|scene| scene.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_under_the_same_name_keeps_the_number_used_by_rules() {
        let mut scenes = Scenes::default();
        let work = scenes.keep(" Praca ", SyncProfile::default()).unwrap();
        let game = scenes.keep("Gra", SyncProfile::default()).unwrap();
        assert_ne!(work, game);
        let brighter = SyncProfile {
            brightness: 1.,
            ..Default::default()
        };
        assert_eq!(scenes.keep("Praca", brighter), Some(work));
        assert_eq!(scenes.find(work).unwrap().profile.brightness, 1.);
        assert_eq!(scenes.keep("  ", brighter), None);
        for n in 0..MAX_SCENES {
            scenes.keep(&n.to_string(), brighter);
        }
        assert_eq!(scenes.list.len(), MAX_SCENES);
        assert_eq!(scenes.keep("za dużo", brighter), None);
    }

    #[test]
    fn a_file_survives_and_a_broken_one_is_reported() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("scenes.json");
        assert_eq!(Scenes::read(&path).unwrap(), Scenes::default());
        let mut scenes = Scenes::default();
        scenes.keep("Gra", SyncProfile::default());
        scenes.waiting = Some(SyncProfile::default());
        scenes.write(&path).unwrap();
        assert_eq!(Scenes::read(&path).unwrap(), scenes);
        std::fs::write(&path, "{").unwrap();
        assert!(Scenes::read(&path).is_err());
    }
}
