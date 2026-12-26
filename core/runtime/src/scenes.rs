//! Zapisane wyglądy wspólnego RGB. Użytkownik, reguła albo inny program
//! przełącza je jednym poleceniem, na stałe lub na chwilę.

use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::desk::{
    SyncProfile,
    media::{desk_lock, remove_unused},
};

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
    /// Stan, który wolno cofnąć. Ręczna zmiana wygrywa również po restarcie.
    temporary: Option<SyncProfile>,
    /// Reguła może wciąż wskazywać usunięty wygląd.
    last_id: u32,
}

impl Scenes {
    fn path() -> io::Result<PathBuf> {
        Ok(ngine_platform::data_dir()?.join(FILE))
    }

    pub fn load() -> io::Result<Self> {
        Self::read(&Self::path()?)
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()?;
        let _lock = desk_lock(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        self.write(&path)
    }

    /// Zapis z reguły lub API. Najpierw zabezpieczamy wygląd do odtworzenia.
    /// Nie kasujemy jego plików, dopóki sam zapis profilu może się nie udać.
    pub fn change(
        &mut self,
        before: SyncProfile,
        next: SyncProfile,
        brief: bool,
    ) -> io::Result<()> {
        self.change_in(&ngine_platform::data_dir()?, before, next, brief)
    }

    fn change_in(
        &mut self,
        dir: &Path,
        before: SyncProfile,
        next: SyncProfile,
        brief: bool,
    ) -> io::Result<()> {
        let _lock = desk_lock(dir)?;
        if SyncProfile::read(&dir.join("desk.json"))? != before {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let mut pending = self.clone();
        pending.waiting = brief.then(|| {
            if self.temporary == Some(before) {
                self.waiting.unwrap_or(before)
            } else {
                before
            }
        });
        pending.temporary = brief.then_some(next);
        if pending == *self {
            return next.save_in(dir);
        }
        let path = dir.join(FILE);
        pending.persist(&path)?;
        if let Err(error) = next.save_in(dir) {
            self.persist(&path)?;
            return Err(error);
        }
        pending.cleanup(self, &next, dir);
        *self = pending;
        Ok(())
    }

    pub fn restore(&mut self) -> io::Result<bool> {
        self.restore_in(&ngine_platform::data_dir()?)
    }

    fn restore_in(&mut self, dir: &Path) -> io::Result<bool> {
        let Some(before) = self.waiting else {
            return Ok(false);
        };
        let _lock = desk_lock(dir)?;
        let current = SyncProfile::read(&dir.join("desk.json"))?;
        // Starsze pliki mają tylko waiting.
        let untouched = self.temporary.is_none_or(|expected| expected == current);
        if untouched {
            before.save_in(dir)?;
        }
        let mut done = self.clone();
        done.waiting = None;
        done.temporary = None;
        done.write(&dir.join(FILE))?;
        *self = done;
        Ok(untouched)
    }

    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(MAX_BYTES).read_to_string(&mut text)?;
        let mut scenes: Self = serde_json::from_str(&text).map_err(io::Error::other)?;
        // Starsze pliki nie zawierają licznika. Zapamiętaj go przed usunięciem.
        if let Some(max) = scenes.list.iter().map(|scene| scene.id).max() {
            scenes.last_id = scenes.last_id.max(max);
        }
        Ok(scenes)
    }

    /// Kasuje też obrazy i skrypty, których nie używa już żaden wygląd ani
    /// bieżące światła.
    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        let before = Self::read(path);
        self.persist(path)?;
        if let (Ok(before), Ok(current)) = (before, SyncProfile::read(&folder.join("desk.json"))) {
            self.cleanup(&before, &current, folder);
        }
        Ok(())
    }

    fn persist(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut temp = tempfile::NamedTempFile::new_in(folder)?;
        temp.write_all(&serde_json::to_vec_pretty(self)?)?;
        temp.persist(path).map_err(|error| error.error)?;
        Ok(())
    }

    fn cleanup(&self, before: &Self, current: &SyncProfile, folder: &Path) {
        let mut kept = self.files(folder);
        kept.extend(current.files(folder));
        remove_unused(before.files(folder), &kept);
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
        let highest = self.list.iter().map(|scene| scene.id).max().unwrap_or(0);
        let id = highest.max(self.last_id).checked_add(1)?;
        self.last_id = id;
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

    fn look(brightness: f32) -> SyncProfile {
        SyncProfile {
            brightness,
            enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn failed_change_keeps_the_pending_restore_on_disk_and_in_memory() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut scenes = Scenes::default();
        let original = SyncProfile::default();
        let first = look(0.2);
        scenes.change_in(dir, original, first, true).unwrap();
        let pending = scenes.clone();
        for brief in [true, false] {
            assert!(scenes.change_in(dir, first, look(1.5), brief).is_err());
            assert_eq!(scenes, pending);
            assert_eq!(Scenes::read(&dir.join(FILE)).unwrap(), pending);
        }
        scenes.change_in(dir, first, look(0.9), true).unwrap();
        assert!(scenes.restore_in(dir).unwrap());
        assert_eq!(SyncProfile::read(&dir.join("desk.json")).unwrap(), original);
        assert!(!scenes.restore_in(dir).unwrap());
    }

    #[test]
    fn restart_and_stale_requests_do_not_replace_a_new_manual_look() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut scenes = Scenes::default();
        scenes
            .change_in(dir, SyncProfile::default(), look(0.4), true)
            .unwrap();
        look(0.3).save_in(dir).unwrap();
        assert!(scenes.change_in(dir, look(0.4), look(0.2), true).is_err());
        let mut restarted = Scenes::read(&dir.join(FILE)).unwrap();
        assert!(!restarted.restore_in(dir).unwrap());
        assert_eq!(
            SyncProfile::read(&dir.join("desk.json")).unwrap(),
            look(0.3)
        );
        assert!(Scenes::read(&dir.join(FILE)).unwrap().waiting.is_none());
    }

    #[test]
    fn deleted_scene_ids_do_not_redirect_existing_rules_after_restart() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(FILE);
        let mut scenes = Scenes::default();
        let id = scenes.keep("First", look(0.5)).unwrap();
        scenes.list.clear();
        scenes.write(&path).unwrap();
        let mut scenes = Scenes::read(&path).unwrap();
        assert_ne!(scenes.keep("Second", look(0.9)).unwrap(), id);
        assert!(scenes.find(id).is_none());
    }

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
