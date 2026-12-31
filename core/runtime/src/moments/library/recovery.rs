//! The atomic index replacement is the commit point. Before it a recovery
//! rolls back only this job's own files. Afterwards it completes retirement.
//! All transitions run under library.lock except the actual encoding, where
//! an exclusive lock on the job record identifies a live encoder.
use super::*;
use files::Pair;

const FOLDER: &str = "pending-v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    new: Option<Pair>,
    retire: Vec<Pair>,
}

impl Record {
    fn clean(&self, entries: &[Entry]) -> Result<()> {
        let indexed = |id: &str| entries.iter().any(|e| e.clip.id == id);
        if let Some(new) = &self.new {
            new.erase(true)?;
            if !indexed(&new.id) {
                new.erase(false)?;
                return Ok(());
            }
        }
        for old in &self.retire {
            if !indexed(&old.id) {
                old.erase(false)?;
            }
        }
        Ok(())
    }
}

pub(super) struct Job {
    record: Record,
    path: PathBuf,
    lease: Option<File>,
}

impl Job {
    fn create(root: &Path, id: &str) -> Result<Self> {
        let path = root.join(FOLDER).join(format!("{id}.json"));
        if path.try_exists().map_err(|_| Failure::Storage)? {
            return Err(Failure::Busy);
        }
        Ok(Self {
            path,
            record: Record {
                new: None,
                retire: Vec::new(),
            },
            lease: None,
        })
    }

    pub fn reserve(root: &Path, dir: &Path, id: &str) -> Result<Self> {
        let _guard = lock(root)?;
        let mut job = Self::create(root, id)?;
        let (pair, reservation) = Pair::reserve(dir, id)?;
        job.record.new = Some(pair);
        #[cfg(test)]
        super::tests::interrupt("reserve");
        write(&job.path, &job.record).map_err(|_| Failure::Storage)?;
        reservation.persist()?;
        let lease = File::options()
            .read(true)
            .write(true)
            .open(&job.path)
            .map_err(|_| Failure::Storage)?;
        lease.try_lock().map_err(|_| Failure::Busy)?;
        job.lease = Some(lease);
        Ok(job)
    }

    pub fn deletion(root: &Path, entry: &Entry) -> Result<Self> {
        let mut job = Self::create(root, &entry.clip.id)?;
        job.retire(entry)?;
        Ok(job)
    }

    pub fn retire(&mut self, entry: &Entry) -> Result<()> {
        self.record.retire.push(Pair::retire(entry)?);
        Ok(())
    }

    /// The caller holds library.lock until this returns. A cleanup error
    /// leaves the durable record for retry without masking a completed save.
    pub fn commit(mut self, root: &Path, items: &[Entry]) -> Result<()> {
        self.lease.take();
        if let Some(output) = &mut self.record.new {
            output.ready(&items[0]);
        }
        write(&self.path, &self.record).map_err(|_| Failure::Storage)?;
        if let Some(output) = &self.record.new {
            output.install()?;
        }
        commit(root, items)?;
        #[cfg(test)]
        super::tests::interrupt("committed");
        if self.record.clean(items).is_ok() {
            let _ = fs::remove_file(&self.path);
        }
        Ok(())
    }
}

fn clean_one(path: &Path, id: &str, entries: &[Entry]) -> Result<()> {
    let file = File::options()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| Failure::Storage)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => return Ok(()),
        Err(_) => return Err(Failure::Busy),
    }
    if file.metadata().map_err(|_| Failure::Storage)?.len() > 32 << 20 {
        return Err(Failure::Library);
    }
    let record: Record =
        serde_json::from_reader(io::BufReader::new(&file)).map_err(|_| Failure::Library)?;
    if record
        .new
        .as_ref()
        .is_some_and(|p| p.id != id || !p.valid(false))
        || record.retire.iter().any(|p| !p.valid(true))
        || record.new.is_none() && !(record.retire.len() == 1 && record.retire[0].id == id)
    {
        return Err(Failure::Library);
    }
    record.clean(entries)?;
    drop(file);
    fs::remove_file(path).map_err(|_| Failure::Storage)
}

/// Scan only our private journal. Never enumerate a user's clip folders or
/// infer ownership from a name, age, or missing index entry alone.
pub(super) fn scan(root: &Path) -> Result<()> {
    let dir = root.join(FOLDER);
    let records = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(Failure::Storage),
    };
    let mut result = Ok(());
    let mut entries = None;
    for file in records {
        let file = file.map_err(|_| Failure::Storage)?;
        let path = file.path();
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
            .filter(|id| valid_id(id))
        else {
            continue;
        };
        if !file.file_type().map_err(|_| Failure::Storage)?.is_file() {
            continue;
        }
        if entries.is_none() {
            entries = Some(index(root)?);
        }
        if let Err(e) = clean_one(&path, id, entries.as_ref().unwrap()) {
            result = Err(e);
        }
    }
    result
}
