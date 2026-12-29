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
    #[serde(default)]
    seen: u64,
    base: f32,
    applied: f32,
    /// Zapisywane przed SetMasterVolume. W razie przerwania procesu
    /// wiemy, jaki poziom mógł nadal być ustawiony przez AudioNGine.
    #[serde(skip_serializing_if = "Option::is_none")]
    previous: Option<f32>,
}

// Exact silence stays distinct from the quietest nonzero sample.
pub(super) fn close(a: f32, b: f32) -> bool {
    a == b || (a > 0. && b > 0. && a.to_bits().abs_diff(b.to_bits()) <= 1)
}
impl Entry {
    fn matches(&self, now: f32) -> bool {
        close(self.applied, now) || self.previous.is_some_and(|p| close(p, now))
    }
}
fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
const EXPIRY: u64 = 30 * 24 * 3600;
/// Około milionowej części poziomu, czyli dużo poniżej jednego kroku suwaka.
const ROUNDING: u32 = 16;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    #[serde(default)]
    version: u8,
    #[serde(default)]
    generation: u64,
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
                version: 0,
                generation: 0,
                sessions: Vec::new(),
                legacy: serde_json::from_slice(data)?,
            },
        };
        let valid = |v: f32| (0.0..=1.0).contains(&v);
        ensure!(
            journal.version <= 1
                && journal.legacy.values().copied().all(valid)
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
    bases: Vec<(Key, f32)>,
    steps: usize,
    #[cfg(test)]
    checkpoints: usize,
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

    fn lock(path: &Path) -> Result<File> {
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
        Ok(lock)
    }

    pub fn review(path: &Path) -> Result<ngine_core::audio_tools::VolumeReview> {
        let data = match fs::read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Default::default()),
            Err(error) => return Err(error.into()),
        };
        match Journal::parse(&data) {
            Ok(journal) => Ok(ngine_core::audio_tools::VolumeReview {
                legacy: journal.legacy,
                ..Default::default()
            }),
            // Never offer to discard a valid future format.
            Err(_) if serde_json::from_slice::<serde_json::Value>(&data).is_err() => {
                Ok(ngine_core::audio_tools::VolumeReview {
                    broken: true,
                    ..Default::default()
                })
            }
            Err(error) => Err(error),
        }
    }

    pub fn archive(path: &Path) -> Result<()> {
        let _lock = Self::lock(path)?;
        ensure!(Self::review(path)?.broken, "journal is readable");
        let archive = path.with_extension(format!("json.{}.broken", now_seconds()));
        let mut copy = File::create_new(&archive)?;
        copy.write_all(&fs::read(path)?)?;
        copy.sync_all()?;
        fs::remove_file(path)?;
        Ok(())
    }

    pub fn pending(&self) -> bool {
        !self.journal.sessions.is_empty() || !self.journal.legacy.is_empty()
    }

    pub fn resolve(
        &mut self,
        name: &str,
        base: f32,
        action: impl FnOnce(f32) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            self.journal.legacy.get(name) == Some(&base),
            "unknown legacy entry"
        );
        action(base)?;
        self.journal.legacy.remove(name);
        self.dirty = true;
        self.save()
    }

    pub fn open(path: PathBuf) -> Result<Self> {
        let lock = Self::lock(&path)?;
        // Exclusive lock held. Clean only our interrupted, numbered temp files.
        if let (Some(dir), Some(stem)) = (path.parent(), path.file_name().and_then(|v| v.to_str()))
            && let Ok(files) = fs::read_dir(dir)
        {
            for entry in files.flatten() {
                let name = entry.file_name();
                if let Some(tail) = name
                    .to_str()
                    .and_then(|s| s.strip_prefix(stem))
                    .and_then(|s| s.strip_prefix('.'))
                    .and_then(|s| s.strip_suffix(".tmp"))
                    && let Some((pid, n)) = tail.split_once('.')
                    && pid.parse::<u32>().is_ok()
                    && n.parse::<u64>().is_ok()
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let mut journal = match fs::read(&path) {
            Ok(data) => Journal::parse(&data).context("nieczytelny dziennik głośności")?,
            Err(e) if e.kind() == ErrorKind::NotFound => Journal::default(),
            Err(e) => return Err(e.into()),
        };
        let replayed = Self::replay(&path, &mut journal)?;
        let mut dirty = replayed;
        for e in &mut journal.sessions {
            if e.seen == 0 {
                e.seen = now_seconds();
                dirty = true;
            }
        }
        Ok(Self {
            _lock: lock,
            path,
            journal,
            dirty,
            steps: 0,
            bases: Vec::new(),
            #[cfg(test)]
            checkpoints: 0,
        })
    }

    pub fn tracks(&self, key: &Key) -> bool {
        self.journal
            .sessions
            .iter()
            .any(|entry| entry.key.same_session(key))
    }

    pub fn endpoints(&self) -> BTreeSet<String> {
        self.journal
            .sessions
            .iter()
            .map(|e| e.key.endpoint.clone())
            .collect()
    }

    pub fn disconnected(&mut self, live: &[&Key]) -> BTreeMap<String, usize> {
        let now = now_seconds();
        let mut pending = BTreeMap::new();
        let count = self.journal.sessions.len();
        self.journal.sessions.retain(|entry| {
            if live.contains(&&entry.key) {
                return true;
            }
            if now.saturating_sub(entry.seen) >= EXPIRY {
                return false;
            }
            *pending.entry(entry.key.endpoint.clone()).or_default() += 1;
            true
        });
        self.dirty |= count != self.journal.sessions.len();
        pending
    }

    pub fn retire_missing(&mut self, time: u64) {
        let size = self.journal.sessions.len();
        self.journal
            .sessions
            .retain(|e| time.saturating_sub(e.seen) < EXPIRY);
        self.dirty |= size != self.journal.sessions.len();
    }

    // Only the latest complete record of the matching checkpoint can apply.
    // The per-step file never supplies session identity or base volumes.
    fn replay(path: &Path, journal: &mut Journal) -> Result<bool> {
        if journal.generation == 0 {
            return Ok(false);
        }
        let data = match fs::read(path.with_extension("json.steps")) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let Some(end) = data.iter().rposition(|b| *b == b'\n') else {
            return Ok(false);
        };
        let line = data[..end]
            .rsplit(|b| *b == b'\n')
            .next()
            .unwrap_or_default();
        let Ok((generation, values)) =
            serde_json::from_slice::<(u64, Vec<(f32, Option<f32>)>)>(line)
        else {
            return Ok(false);
        };
        let valid = |f: f32| (0.0..=1.0).contains(&f);
        if journal.generation != generation
            || values.len() != journal.sessions.len()
            || !values.iter().all(|&(a, p)| valid(a) && p.is_none_or(valid))
        {
            return Ok(false);
        }
        for (entry, (a, p)) in journal.sessions.iter_mut().zip(values) {
            entry.applied = a;
            entry.previous = p;
        }
        Ok(true)
    }

    // The base and key set must already be durable. During a ramp append
    // exact proposed/confirmed values to the OS cache, without synchronous
    // flushes on the mixer thread. Compact on the first steady-state pass.
    pub fn step(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let unchanged = self.steps < 512
            && !self.bases.is_empty()
            && self
                .journal
                .sessions
                .iter()
                .map(|e| (&e.key, e.base))
                .eq(self.bases.iter().map(|(k, b)| (k, *b)));
        if !unchanged {
            return self.save();
        }
        let values = self
            .journal
            .sessions
            .iter()
            .map(|e| (e.applied, e.previous))
            .collect::<Vec<_>>();
        let mut record = serde_json::to_vec(&(self.journal.generation, values))?;
        record.push(b'\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path.with_extension("json.steps"))?;
        if let Err(e) = file.write_all(&record) {
            self.bases.clear();
            return Err(e.into());
        }
        self.steps += 1;
        self.dirty = false;
        Ok(())
    }

    pub fn save(&mut self) -> Result<()> {
        if self.dirty || self.steps > 0 {
            self.journal.version = 1;
            let tick = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64;
            let previous = self.journal.generation;
            self.journal.generation = tick.max(previous.saturating_add(1));
            self.bases.clear();
            if self.journal.sessions.is_empty() && self.journal.legacy.is_empty() {
                match fs::remove_file(&self.path) {
                    Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            } else {
                atomic_replace(&self.path, &serde_json::to_vec(&self.journal)?)?;
            }
            self.dirty = false;
            self.steps = 0;
            let _ = fs::remove_file(self.path.with_extension("json.steps"));
            self.bases = self
                .journal
                .sessions
                .iter()
                .map(|e| (e.key.clone(), e.base))
                .collect();
            #[cfg(test)]
            {
                self.checkpoints += 1;
            }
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

    /// Windows can initialise another instance from an already attenuated
    /// persisted level. Never move a live sibling's record or choose between
    /// different bases. A new endpoint or a different observed level is unrelated.
    fn inherited(&self, key: &Key, now: f32) -> Option<f32> {
        let mut matches = self
            .journal
            .sessions
            .iter()
            .filter(|e| e.key.same_session(key) && e.matches(now));
        let base = matches.next()?.base;
        matches.all(|e| e.base == base).then_some(base)
    }

    /// Mikser zna wzmocnienie i sam policzył bazę dla przestawionego suwaka.
    /// `now` już gra, więc wpis od razu jest potwierdzony.
    pub fn rebase(&mut self, key: &Key, unique: bool, base: f32, now: f32) {
        let index = self.locate(key, unique);
        if close(base, now) {
            // Poziom bez naszego udziału nie wymaga odzyskiwania.
            if let Some(i) = index {
                self.journal.sessions.swap_remove(i);
                self.dirty = true;
            }
            return;
        }
        let entry = Entry {
            key: key.clone(),
            seen: now_seconds(),
            base,
            applied: now,
            previous: None,
        };
        match index {
            Some(i) => self.journal.sessions[i] = entry,
            None => self.journal.sessions.push(entry),
        }
        self.dirty = true;
    }

    /// The system slider is the effective volume. Invert the previous gain
    /// on a live change, then apply the new one exactly once.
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
        if index.is_none()
            && !manual
            && let Some(inherited) = self.inherited(key, now)
        {
            base = inherited;
        }
        if let Some(i) = index {
            let entry = &mut self.journal.sessions[i];
            if now_seconds().saturating_sub(entry.seen) >= 3600 {
                entry.seen = now_seconds();
                self.dirty = true;
            }
            if manual || !entry.matches(now) {
                // During recovery/unassignment the actual user level wins.
                // At zero gain no inverse exists, so take the new base directly.
                if let Some(current) = gain
                    && entry.base > 0.0
                {
                    let measured = entry.applied / entry.base;
                    // Reuse the exact slider gain when the last write was
                    // rounded. Reconstruct only if the dial also moved.
                    let old_gain = if current.to_bits().abs_diff(measured.to_bits()) <= 1 {
                        current
                    } else {
                        measured
                    };
                    if old_gain >= 0.001 {
                        base = (now / old_gain).clamp(0.0, 1.0);
                    }
                }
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
        let desired = base * gain.unwrap_or(1.0).clamp(0.0, 1.0);
        // Inverting a slider step rounds by a few ULPs. Never generate an
        // extra callback for that, or round to mute.
        let target = if gain.is_some()
            && now > 0.0
            && desired > 0.0
            && now.to_bits().abs_diff(desired.to_bits()) <= ROUNDING
        {
            now
        } else {
            desired
        };
        // A newly inferred base must be durable even if Windows already
        // has the right output value and no SetMasterVolume is needed.
        if target != base && (now != target || index.is_none()) {
            let entry = Entry {
                key: key.clone(),
                seen: now_seconds(),
                base,
                applied: target,
                previous: (now != target && (index.is_some() || now != base)).then_some(now),
            };
            match index {
                Some(i) => self.journal.sessions[i] = entry,
                None => self.journal.sessions.push(entry),
            }
            self.dirty = true;
        }
        (now != target).then_some(Change {
            observed: now,
            target,
        })
    }

    /// Nothing reached the mixer. Undo the speculative target before the
    /// next scan inverts the gain used for the last *actual* volume.
    pub fn cancel_write(&mut self, key: &Key, change: Change) {
        let Some(i) = self.locate(key, false) else {
            return;
        };
        let entry = &mut self.journal.sessions[i];
        if entry.applied != change.target {
            // A restore keeps its old record until confirmed.
            return;
        }
        if let Some(previous) = entry.previous.take() {
            entry.applied = previous;
        } else {
            self.journal.sessions.swap_remove(i);
        }
        self.dirty = true;
    }

    /// Zapamiętaj wynik odczytu po zmianie. Jeśli wyjście zniknęło
    /// pomiędzy zapisem a odczytem, pozostaw wpis do odzyskania.
    pub fn confirm(&mut self, key: &Key, now: f32) {
        let Some(i) = self.locate(key, false) else {
            return;
        };
        let entry = &mut self.journal.sessions[i];
        if close(now, entry.base) || !entry.matches(now) {
            self.journal.sessions.swap_remove(i);
            self.dirty = true;
        } else if entry.previous.take().is_some() || entry.applied != now {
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
