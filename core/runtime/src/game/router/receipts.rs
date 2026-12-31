//! Crash recovery for keyed actions only. No raw game, match, player or topic
//! is written. One atomic replacement acknowledges the entire input batch.
use super::Action;
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 8192;
const RECORD: usize = 32 + 8 + 8;
const MAGIC: &[u8] = b"NGE1";
type Fingerprint = [u8; 32];

pub(super) struct Receipts {
    path: PathBuf,
    records: HashMap<Fingerprint, (u64, u64)>,
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn fingerprint(game: &str, action: &Action) -> Fingerprint {
    let mut hash = Sha256::new();
    for field in [game, &action.match_id, &action.topic] {
        hash.update(field.as_bytes());
        hash.update([0]);
    }
    hash.update(action.id.to_le_bytes());
    hash.finalize().into()
}

impl Receipts {
    pub fn open(path: PathBuf) -> Result<(Self, u64)> {
        let mut book = Self {
            path,
            records: HashMap::new(),
        };
        let mut next = 1;
        let file = match fs::File::open(&book.path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((book, next)),
            Err(e) => return Err(e.into()),
        };
        let mut data = Vec::new();
        let limit = MAGIC.len() + RECORD * LIMIT;
        file.take(limit as u64 + 1).read_to_end(&mut data)?;
        ensure!(
            data.starts_with(MAGIC)
                && data.len() <= limit
                && (data.len() - MAGIC.len()).is_multiple_of(RECORD),
            "invalid event receipts"
        );
        let now = timestamp();
        for row in data[MAGIC.len()..].as_chunks::<RECORD>().0 {
            let key: Fingerprint = row[..32].try_into()?;
            let at = u64::from_le_bytes(row[32..40].try_into()?);
            let id = u64::from_le_bytes(row[40..48].try_into()?);
            ensure!((1..(1 << 53)).contains(&id), "invalid event receipt ID");
            if now.saturating_sub(at) < 600 {
                book.records.insert(key, (at, id));
                next = next.max(id + 1);
            }
        }
        Ok((book, next))
    }

    pub fn lookup(&self, game: &str, action: &Action) -> Option<u64> {
        let &(at, id) = self.records.get(&fingerprint(game, action))?;
        (timestamp().saturating_sub(at) < 600).then_some(id)
    }

    pub fn persist(&mut self, game: &str, batch: &HashMap<Action, u64>) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let now = timestamp();
        self.records
            .retain(|_, (at, _)| now.saturating_sub(*at) < 600);
        ensure!(
            self.records.len() + batch.len() <= LIMIT,
            "event recovery history full"
        );
        let dir = self
            .path
            .parent()
            .ok_or_else(|| std::io::Error::from(ErrorKind::InvalidInput))?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        let mut data =
            Vec::with_capacity(MAGIC.len() + RECORD * (self.records.len() + batch.len()));
        data.extend_from_slice(MAGIC);
        let fresh = batch
            .iter()
            .map(|(key, &id)| (fingerprint(game, key), (now, id)))
            .collect::<Vec<_>>();
        for (key, (at, id)) in self
            .records
            .iter()
            .map(|(k, v)| (*k, *v))
            .chain(fresh.iter().copied())
        {
            data.extend_from_slice(&key);
            data.extend_from_slice(&at.to_le_bytes());
            data.extend_from_slice(&id.to_le_bytes());
        }
        file.write_all(&data)?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        self.records.extend(fresh);
        Ok(())
    }
}
