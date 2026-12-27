//! Dziennik zmian głośności. Jedna transakcja obejmuje wszystkie suwaki w danym kroku.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

#[cfg(test)]
mod tests;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    endpoint: String,
    stable: String,
    instance: String,
}

impl Key {
    pub fn new(endpoint: &str, stable: &str, instance: &str) -> Self {
        // Identyfikatory Windows mogą zawierać pełną ścieżkę programu.
        use ngine_core::adapters::interface_key;
        Self {
            endpoint: endpoint.to_owned(),
            stable: interface_key(stable),
            instance: interface_key(instance),
        }
    }

    pub fn same_session(&self, other: &Self) -> bool {
        self.endpoint == other.endpoint && self.stable == other.stable
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    key: Key,
    base: f32,
    applied: f32,
    /// Zapisywane przed SetMasterVolume. W razie przerwania procesu
    /// wiemy, jaki poziom mógł nadal być ustawiony przez AudioNGine.
    #[serde(skip_serializing_if = "Option::is_none")]
    previous: Option<f32>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    sessions: Vec<Entry>,
    /// Stary plik nie podawał urządzenia ani ostatnio nadanej wartości.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    legacy: BTreeMap<String, f32>,
}

impl Journal {
    fn parse(data: &[u8]) -> Result<Self> {
        let journal = match serde_json::from_slice::<Self>(data) {
            Ok(journal) => journal,
            Err(_) => Self {
                sessions: Vec::new(),
                legacy: serde_json::from_slice(data)?,
            },
        };
        let valid = |v: f32| (0.0..=1.0).contains(&v);
        ensure!(
            journal.legacy.values().copied().all(valid)
                && journal.sessions.iter().all(|e| {
                    valid(e.base)
                        && valid(e.applied)
                        && e.previous.is_none_or(valid)
                        && !e.key.endpoint.is_empty()
                        && !e.key.stable.is_empty()
                        && !e.key.instance.is_empty()
                }),
            "uszkodzony dziennik głośności"
        );
        Ok(journal)
    }
}

pub(super) struct Ledger {
    _lock: File,
    path: PathBuf,
    journal: Journal,
    dirty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Change {
    pub observed: f32,
    pub target: f32,
}

impl Ledger {
    pub fn path() -> Result<PathBuf> {
        Ok(std::env::current_exe()?.with_file_name("glosnosci.json"))
    }

    pub fn open(path: PathBuf) -> Result<Self> {
        // Drugi proces (także odzyskujący) nie może jednocześnie zmieniać
        // suwaków. Windows zwolni blokadę także po zabiciu procesu.
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(path.with_extension("json.lock"))
            .context("dziennik głośności jest zajęty lub niedostępny")?;
        let journal = match fs::read(&path) {
            Ok(data) => Journal::parse(&data).context("nieczytelny dziennik głośności")?,
            Err(e) if e.kind() == ErrorKind::NotFound => Journal::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            _lock: lock,
            path,
            journal,
            dirty: false,
        })
    }

    pub fn endpoints(&self) -> BTreeSet<String> {
        self.journal
            .sessions
            .iter()
            .map(|e| e.key.endpoint.clone())
            .collect()
    }

    pub fn save(&mut self) -> Result<()> {
        if self.dirty {
            if self.journal.sessions.is_empty() && self.journal.legacy.is_empty() {
                match fs::remove_file(&self.path) {
                    Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            } else {
                atomic_replace(&self.path, &serde_json::to_vec(&self.journal)?)?;
            }
            self.dirty = false;
        }
        Ok(())
    }

    /// Zmiana instancji po ponownym uruchomieniu programu jest dozwolona
    /// tylko przy jednoznacznym przypisaniu wpisu do aktywnej sesji.
    fn locate(&mut self, key: &Key, unique: bool) -> Option<usize> {
        let entries = &mut self.journal.sessions;
        if let Some(index) = entries.iter().position(|e| e.key == *key) {
            return Some(index);
        }
        if unique {
            let mut candidates = entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.key.same_session(key));
            let (index, _) = candidates.next()?;
            if candidates.next().is_none() {
                entries[index].key = key.clone();
                self.dirty = true;
                return Some(index);
            }
        }
        None
    }

    /// Ręczny suwak określa bazę bezpośrednio, nawet przy G=0.
    /// Zawsze liczymy V = baza * G, nigdy V = ostatnie V * G.
    pub fn plan(
        &mut self,
        key: &Key,
        unique: bool,
        now: f32,
        manual: bool,
        gain: Option<f32>,
    ) -> Option<Change> {
        if !(0.0..=1.0).contains(&now) || gain.is_some_and(|g| !g.is_finite()) {
            return None;
        }
        let mut base = now;
        let mut index = self.locate(key, unique);
        if let Some(i) = index {
            let entry = &mut self.journal.sessions[i];
            if manual || (entry.applied != now && entry.previous != Some(now)) {
                // Inny klient zmienił głośność, np. tuż przed zatrzymaniem
                // wątku lub po awarii. Nie przywracamy starszego poziomu.
                self.journal.sessions.swap_remove(i);
                self.dirty = true;
                index = None;
            } else {
                base = entry.base;
                if entry.previous.take().is_some() {
                    entry.applied = now;
                    self.dirty = true;
                }
            }
        }
        let target = base * gain.unwrap_or(1.0).clamp(0.0, 1.0);
        if now == target {
            return None;
        }
        if target != base {
            let entry = Entry {
                key: key.clone(),
                base,
                applied: target,
                previous: index.map(|_| now),
            };
            match index {
                Some(i) => self.journal.sessions[i] = entry,
                None => self.journal.sessions.push(entry),
            }
            self.dirty = true;
        }
        Some(Change {
            observed: now,
            target,
        })
    }

    /// Zapamiętaj wynik odczytu po zmianie. Jeśli wyjście zniknęło
    /// pomiędzy zapisem a odczytem, pozostaw wpis do odzyskania.
    pub fn confirm(&mut self, key: &Key, now: f32) {
        let Some(i) = self.locate(key, false) else {
            return;
        };
        let entry = &mut self.journal.sessions[i];
        if now == entry.base || (now != entry.applied && entry.previous != Some(now)) {
            self.journal.sessions.swap_remove(i);
            self.dirty = true;
        } else if entry.previous.take().is_some() {
            entry.applied = now;
            self.dirty = true;
        }
    }
}

fn atomic_replace(path: &Path, data: &[u8]) -> Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let (temp, mut file) = loop {
        let temp = path.with_extension(format!(
            "json.{}.{}.tmp",
            std::process::id(),
            SERIAL.fetch_add(1, Relaxed)
        ));
        match File::create_new(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let written = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|_| ngine_core::atomic_file::replace(&temp, path)) {
        let _ = fs::remove_file(&temp);
        return Err(e.into());
    }
    Ok(())
}
