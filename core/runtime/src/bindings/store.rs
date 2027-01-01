use super::{Deck, Profile};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_DECK_BYTES: usize = 6 * 1024 * 1024;
const MAX_PROFILE_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device {
    pub provider: String,
    pub instance: String,
    pub mouse: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Export {
    version: u8,
    mouse: bool,
    profile: Profile,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u8,
    deck: Deck,
}

pub(super) fn folder() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("bindings"))
}

pub(super) fn read<T: serde::de::DeserializeOwned>(path: &Path, max: usize) -> io::Result<T> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn write(path: &Path, data: impl Serialize, max: usize) -> io::Result<()> {
    let bytes = serde_json::to_vec(&data)?;
    if bytes.len() > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    temp.write_all(&bytes)?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

impl Device {
    fn path(&self) -> io::Result<PathBuf> {
        use sha2::{Digest, Sha256};
        // Identyfikator USB może zawierać ukośniki i numer seryjny.
        let key = format!("{}\0{}\0{}", self.provider, self.mouse, self.instance);
        let id: String = Sha256::digest(key.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(folder()?.join(format!("{id}.json")))
    }

    pub fn load(&self) -> io::Result<Deck> {
        self.load_from(&self.path()?)
    }

    /// Podsumowanie profili pomija początkowy szkic, dopóki użytkownik go nie zapisze.
    pub fn load_saved(&self) -> io::Result<Option<Deck>> {
        self.saved_from(&self.path()?)
    }

    fn load_from(&self, path: &Path) -> io::Result<Deck> {
        Ok(self.saved_from(path)?.unwrap_or_default())
    }

    fn saved_from(&self, path: &Path) -> io::Result<Option<Deck>> {
        let saved: Saved = match read(path, MAX_DECK_BYTES) {
            Ok(saved) => saved,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if saved.version != 1 || saved.deck.validate(self.mouse).is_err() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(saved.deck))
    }

    pub fn save(&self, original: &Deck, deck: &Deck) -> io::Result<()> {
        self.save_to(&self.path()?, original, deck)
    }

    fn save_to(&self, path: &Path, original: &Deck, deck: &Deck) -> io::Result<()> {
        deck.validate(self.mouse)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        lock.try_lock()?;
        // Przed pierwszym zapisem język interfejsu mógł się zmienić.
        // Lokalna nazwa pustego profilu nie jest zmianą pliku na dysku.
        let current = if path.try_exists()? {
            self.load_from(path)?
        } else {
            let mut initial = Deck::default();
            if let Some(first) = original.profiles.first() {
                initial.profiles[0].name.clone_from(&first.name);
            }
            initial
        };
        if current != *original {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        write(
            path,
            Saved {
                version: 1,
                deck: deck.clone(),
            },
            MAX_DECK_BYTES,
        )
    }

    pub fn export(&self, path: &Path, profile: &Profile) -> io::Result<()> {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        profile
            .validate_portable(self.mouse)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let mut portable = profile.clone();
        portable.app.clear();
        write(
            path,
            Export {
                version: 1,
                mouse: self.mouse,
                profile: portable,
            },
            MAX_PROFILE_BYTES,
        )
    }

    pub fn import(&self, path: &Path) -> io::Result<Profile> {
        let file: Export = read(path, MAX_PROFILE_BYTES)?;
        if file.version != 1
            || file.mouse != self.mouse
            || file.profile.validate_portable(self.mouse).is_err()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut profile = file.profile;
        profile.app.clear();
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mouse() -> Device {
        Device {
            instance: "test-unit".into(),
            provider: "test-vendor".into(),
            mouse: true,
        }
    }

    #[test]
    fn overview_only_includes_written_decks() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("profiles.json");
        let initial = Deck::default();
        assert_eq!(mouse().saved_from(&path).unwrap(), None);
        assert_eq!(mouse().load_from(&path).unwrap(), initial);
        mouse().save_to(&path, &initial, &initial).unwrap();
        assert_eq!(mouse().saved_from(&path).unwrap(), Some(initial));
        fs::write(&path, "broken").unwrap();
        assert!(mouse().saved_from(&path).is_err());
    }

    #[test]
    fn import_is_data_only_and_rejects_another_device_class() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("share.json");
        let p = Deck::default().profiles.remove(0);
        mouse().export(&path, &p).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("test-unit") && !text.contains("enabled"));
        assert_eq!(mouse().import(&path).unwrap(), p);
        assert!(
            Device {
                mouse: false,
                ..mouse()
            }
            .import(&path)
            .is_err()
        );
        assert!(mouse().export(&path.with_extension("exe"), &p).is_err());
        fs::write(&path, vec![b' '; MAX_PROFILE_BYTES + 1]).unwrap();
        assert!(mouse().import(&path).is_err());
    }

    #[test]
    fn initial_label_can_change_language_before_first_save_and_export_keeps_apps_private() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("mouse.json");
        let mut original = Deck::default();
        original.profiles[0].name = "Another language".into();
        let mut draft = original.clone();
        draft.profiles[0].app = "my-game.exe".into();
        mouse().save_to(&path, &original, &draft).unwrap();
        assert_eq!(mouse().load_from(&path).unwrap(), draft);
        let export = tmp.path().join("export.json");
        mouse().export(&export, &draft.profiles[0]).unwrap();
        assert!(!fs::read_to_string(&export).unwrap().contains("my-game.exe"));
        assert_eq!(mouse().import(&export).unwrap(), original.profiles[0]);
    }

    #[test]
    fn stale_editor_cannot_replace_newer_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("device.json");
        let original = Deck::default();
        let next = Deck {
            enabled: true,
            ..original.clone()
        };
        mouse().save_to(&path, &original, &next).unwrap();
        assert_eq!(
            mouse()
                .save_to(&path, &original, &original)
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(mouse().load_from(&path).unwrap(), next);
        fs::write(&path, "broken").unwrap();
        assert!(mouse().load_from(&path).is_err());
    }
}
