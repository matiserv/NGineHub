//! Zainstalowane efekty to zwykłe pliki tekstowe w folderze danych. Silniki
//! nigdy go nie czytają, dostają osobną kopię zastosowanego skryptu.
use super::{Error, Program, read};
use crate::desk::sync;
use crate::i18n::{Language, language};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const MAX_FILES: usize = 64;
pub(super) const FOLDER: &str = "effects";

/// Te same pliki, które opisuje SDK.
pub const EXAMPLES: [(&str, &str); 6] = [
    (
        "aurora.txt",
        include_str!("../../../../../sdk/rgb-effect/examples/aurora.txt"),
    ),
    (
        "embers.txt",
        include_str!("../../../../../sdk/rgb-effect/examples/embers.txt"),
    ),
    (
        "equalizer.txt",
        include_str!("../../../../../sdk/rgb-effect/examples/equalizer.txt"),
    ),
    (
        "fireworks.txt",
        include_str!("../../../../../sdk/rgb-effect/examples/fireworks.txt"),
    ),
    (
        "lighthouse.txt",
        include_str!("../../../../../sdk/rgb-effect/examples/lighthouse.txt"),
    ),
    (
        "rain.txt",
        include_str!("../../../../../sdk/rgb-effect/examples/rain.txt"),
    ),
];

fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let list = std::fs::read_dir(folder).into_iter().flatten().flatten();
    list.map(|file| file.path()).filter(|path| {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
    })
}

pub(super) fn find(folder: &Path, id: u64) -> Option<String> {
    files(folder)
        .take(MAX_FILES)
        .filter_map(|path| read(&path).ok())
        .find(|source| super::id(source) == id)
}

type Stamp = (SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let data = std::fs::metadata(path).ok().filter(|data| data.is_file())?;
    Some((data.modified().ok()?, data.len()))
}

pub struct Entry {
    pub path: PathBuf,
    stamp: Stamp,
    pub source: String,
    /// Galeria trzyma tę samą kopię, dopóki rysuje miniaturę.
    pub program: Result<Arc<Program>, Error>,
}

impl Entry {
    fn load(path: PathBuf, stamp: Stamp) -> Self {
        let (source, program) = match read(&path) {
            Ok(source) => {
                let program = Program::parse(&source).map(Arc::new);
                (source, program)
            }
            Err(error) => {
                let text = if error.kind() == io::ErrorKind::FileTooLarge {
                    crate::t!("scripts.error.too_long")
                } else {
                    crate::t!("scripts.error.read")
                };
                (String::new(), Err(Error::new(1, text)))
            }
        };
        Self {
            path,
            stamp,
            source,
            program,
        }
    }

    pub fn title(&self) -> String {
        let name = self
            .program
            .as_ref()
            .ok()
            .and_then(|program| program.name());
        name.map_or_else(|| stem(&self.path), str::to_owned)
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Plik wskazany przy imporcie. Do zamknięcia okna każdy jego zapis
/// odświeża zainstalowaną kopię, co ułatwia pisanie efektu.
struct Link {
    from: PathBuf,
    to: PathBuf,
    stamp: Option<Stamp>,
}

#[derive(Default)]
pub struct Library {
    pub entries: Vec<Entry>,
    links: Vec<Link>,
    /// Język opisów błędów na liście.
    language: Option<Language>,
}

impl Library {
    /// Folder do pokazania użytkownikowi, dlatego musi istnieć.
    pub fn folder() -> io::Result<PathBuf> {
        let folder = sync::path(FOLDER)?;
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    /// Czyta tylko nowe i zmienione pliki. Zwraca `true` po każdej zmianie.
    pub fn refresh(&mut self) -> bool {
        sync::path(FOLDER).is_ok_and(|folder| self.refresh_in(&folder))
    }

    fn refresh_in(&mut self, folder: &Path) -> bool {
        if self.language.replace(language()) != Some(language()) {
            self.entries.clear();
        }
        for link in &mut self.links {
            let now = stamp(&link.from);
            if now.is_some() && now != link.stamp {
                link.stamp = now;
                // Edytor mógł jeszcze nie skończyć zapisu, spróbujemy ponownie.
                if copy(&link.from, &link.to).is_err() {
                    link.stamp = None;
                }
            }
        }
        let mut found: Vec<_> = files(folder)
            .filter_map(|path| Some((stamp(&path)?, path)))
            .collect();
        found.sort_by_key(|(_, path)| stem(path).to_lowercase());
        found.truncate(MAX_FILES);
        let same =
            |entry: &Entry, stamp: &Stamp, path: &Path| entry.path == path && entry.stamp == *stamp;
        if found.len() == self.entries.len()
            && found
                .iter()
                .zip(&self.entries)
                .all(|((stamp, path), entry)| same(entry, stamp, path))
        {
            return false;
        }
        let mut old = std::mem::take(&mut self.entries);
        for (stamp, path) in found {
            let known = old.iter().position(|entry| same(entry, &stamp, &path));
            self.entries.push(match known {
                Some(index) => old.swap_remove(index),
                None => Entry::load(path, stamp),
            });
        }
        true
    }

    /// Plik o tej samej nazwie jest nową wersją efektu.
    pub fn import(&mut self, from: &Path) -> io::Result<PathBuf> {
        self.import_to(&sync::path(FOLDER)?, from)
    }

    fn import_to(&mut self, folder: &Path, from: &Path) -> io::Result<PathBuf> {
        let to = folder.join(stem(from)).with_extension("txt");
        // Wskazanie pliku z tego samego folderu nie wymaga kopii.
        if from.canonicalize()? != to.canonicalize().unwrap_or_default() {
            let stamp = stamp(from);
            copy(from, &to)?;
            self.links.retain(|link| link.to != to);
            self.links.push(Link {
                from: from.to_owned(),
                to: to.clone(),
                stamp,
            });
        }
        self.refresh_in(folder);
        Ok(to)
    }

    pub fn has_examples(&self) -> bool {
        EXAMPLES.iter().all(|(name, _)| {
            self.entries
                .iter()
                .any(|entry| entry.path.file_name().is_some_and(|file| file == *name))
        })
    }

    /// Dokłada brakujące przykłady, własne zmiany w plikach zostają.
    pub fn add_examples(&mut self) -> io::Result<()> {
        let folder = sync::path(FOLDER)?;
        for (name, source) in EXAMPLES {
            let path = folder.join(name);
            if !path.exists() {
                sync::replace(&path, source.as_bytes())?;
            }
        }
        self.refresh_in(&folder);
        Ok(())
    }

    pub fn remove(&mut self, path: &Path) -> io::Result<()> {
        self.links.retain(|link| link.to != path);
        std::fs::remove_file(path)?;
        self.entries.retain(|entry| entry.path != path);
        Ok(())
    }
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    sync::replace(to, read(from)?.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "color = hsv(x, 1, 1)";

    #[test]
    fn saving_the_original_file_updates_the_installed_copy() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("effects");
        std::fs::create_dir(&folder).unwrap();
        let original = temp.path().join("moj efekt.v2.rgb");
        std::fs::write(&original, SOURCE).unwrap();

        let mut library = Library::default();
        let copy = library.import_to(&folder, &original).unwrap();
        assert_eq!(library.entries.len(), 1);
        let first = library.entries[0].program.as_ref().unwrap().script();
        assert!(!library.refresh_in(&folder));

        std::fs::write(&original, "color = hsv(x, 1, y) +").unwrap();
        assert!(library.refresh_in(&folder));
        assert_eq!(library.entries[0].program.as_ref().unwrap_err().line, 1);
        std::fs::write(&original, "color = hsv(x, 1, y) // gotowe").unwrap();
        assert!(library.refresh_in(&folder));
        assert_ne!(library.entries[0].program.as_ref().unwrap().script(), first);

        library.remove(&copy).unwrap();
        assert!(library.entries.is_empty() && original.exists());
        assert!(!library.refresh_in(&folder));
    }

    #[test]
    fn unreadable_files_stay_on_the_list_with_an_explanation() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("a.txt"), [0xff, 0xfe, 0]).unwrap();
        std::fs::write(temp.path().join("b.txt"), "/".repeat(20_000)).unwrap();
        std::fs::write(temp.path().join("c.png"), SOURCE).unwrap();
        let mut library = Library::default();
        assert!(library.refresh_in(temp.path()));
        assert_eq!(library.entries.len(), 2);
        assert!(library.entries.iter().all(|entry| entry.program.is_err()));
        assert_eq!(library.entries[0].title(), "a");
    }
}
