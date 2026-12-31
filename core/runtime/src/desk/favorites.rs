//! Ulubione efekty z galerii. Osobny plik, bo nie zależą od profilu ani mapy.
use super::SyncMode;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

const FILE: &str = "rgb-favorites.json";
const MAX: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Favorites(Vec<SyncMode>);

#[derive(Serialize, Deserialize)]
struct Saved {
    effects: Vec<serde_json::Value>,
}

impl Favorites {
    /// Brak pliku albo nieczytelna treść to pusta lista. Ulubione są tylko
    /// skrótem, więc nie zatrzymują otwarcia studia.
    pub fn load() -> Self {
        ngine_platform::data_dir().map_or_else(|_| Self::default(), |dir| Self::read(&dir))
    }

    fn read(dir: &Path) -> Self {
        let saved = fs::read(dir.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok());
        let mut list = Self::default();
        // Efekt z nowszej wersji programu nie kasuje pozostałych.
        for mode in saved
            .into_iter()
            .flat_map(|saved| saved.effects)
            .filter_map(|value| serde_json::from_value(value).ok())
            .take(MAX)
        {
            if !list.contains(mode) {
                list.0.push(mode);
            }
        }
        list
    }

    pub fn contains(&self, mode: SyncMode) -> bool {
        self.0.contains(&mode)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Dodaje na koniec albo usuwa. Zwraca błąd, gdy zapis się nie udał,
    /// a lista zostaje wtedy bez zmian.
    pub fn toggle(&mut self, mode: SyncMode) -> io::Result<()> {
        self.toggle_in(mode, &ngine_platform::data_dir()?)
    }

    /// Update one gallery without discarding favorites exclusive to other targets.
    pub fn set_visible(&mut self, visible: &[SyncMode], selected: &[SyncMode]) -> io::Result<()> {
        let mut next = self.clone();
        next.0
            .retain(|mode| !visible.contains(mode) || selected.contains(mode));
        for mode in selected {
            if !visible.contains(mode) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if !next.contains(*mode) {
                next.0.push(*mode)
            }
        }
        if next.0.len() > MAX {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        next.write(&ngine_platform::data_dir()?)?;
        *self = next;
        Ok(())
    }

    fn toggle_in(&mut self, mode: SyncMode, dir: &Path) -> io::Result<()> {
        let mut next = self.clone();
        if let Some(at) = next.0.iter().position(|known| *known == mode) {
            next.0.remove(at);
        } else if next.0.len() < MAX {
            next.0.push(mode);
        }
        next.write(dir)?;
        *self = next;
        Ok(())
    }

    /// Zmieniony plik skryptu ma nowy skrót, ale to nadal ten sam ulubiony.
    pub fn follow(&mut self, old: SyncMode, new: SyncMode) {
        if let Some(at) = self.0.iter().position(|known| *known == old)
            && !self.contains(new)
        {
            self.0[at] = new;
            let _ = ngine_platform::data_dir().and_then(|dir| self.write(&dir));
        }
    }

    fn write(&self, dir: &Path) -> io::Result<()> {
        let saved = Saved {
            effects: self
                .0
                .iter()
                .map(serde_json::to_value)
                .collect::<Result<_, _>>()?,
        };
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&serde_json::to_vec_pretty(&saved)?)?;
        temp.as_file().sync_all()?;
        crate::atomic_file::replace(temp.into_temp_path(), dir.join(FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::Ambient;

    #[test]
    fn favorites_survive_a_restart_and_unknown_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = Favorites::read(dir.path());
        assert!(list.is_empty());
        let (mist, rainbow) = (SyncMode::Ambient(Ambient::Mist), SyncMode::Rainbow);
        list.toggle_in(mist, dir.path()).unwrap();
        list.toggle_in(rainbow, dir.path()).unwrap();
        assert_eq!(Favorites::read(dir.path()), list);
        list.toggle_in(mist, dir.path()).unwrap();
        assert!(!list.contains(mist) && list.contains(rainbow));

        let path = dir.path().join(FILE);
        let text =
            r#"{"effects":["rainbow",{"ambient":"from_the_future"},{"ambient":"mist"},"rainbow"]}"#;
        fs::write(&path, text).unwrap();
        assert_eq!(Favorites::read(dir.path()).0, [rainbow, mist]);
        fs::write(&path, "{").unwrap();
        assert!(Favorites::read(dir.path()).is_empty());
    }
}
