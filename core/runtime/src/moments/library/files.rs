//! Windows may reuse paths while the recorder is down. Match the volume and
//! file ID and, for finished files, the indexed SHA-256. Delete using the
//! verified handle itself, never by reopening a previously checked filename.
use super::*;
use std::os::windows::io::AsRawHandle;
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE},
        Storage::FileSystem::*,
    },
    core::HSTRING,
};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
struct Identity {
    volume: u32,
    number: u64,
}

fn identity(file: &File) -> Result<Identity> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file outlives the synchronous query and owns the handle.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|_| Failure::Storage)?;
    if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT).0 != 0 {
        return Err(Failure::Library);
    }
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        number: u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
    })
}

fn open(path: &Path) -> Result<Option<File>> {
    match File::options()
        .access_mode(GENERIC_READ.0 | DELETE.0)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
    {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) if e.raw_os_error() == Some(32) => Err(Failure::Busy),
        Err(_) => Err(Failure::Storage),
    }
}

fn remove(file: &File) -> Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: file has DELETE access. The disposition value remains valid
    // through this call. Closing the handle finishes deletion.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            std::ptr::from_ref(&disposition).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .map_err(|_| Failure::Storage)
}

pub(super) fn paths(dir: &Path, id: &str, staging: bool) -> [PathBuf; 2] {
    let prefix = if staging { ".moments-" } else { "NGine-" };
    ["mp4", "jpg"].map(|ext| dir.join(format!("{prefix}{id}.{ext}")))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub id: String,
    dir: PathBuf,
    keys: [Option<Identity>; 2],
    hashes: Option<[[u8; 32]; 2]>,
}

/// Until the job record is durable, Windows owns cleanup even if the
/// process is terminated between creating the two files.
pub(super) struct Reservation([File; 2]);

impl Reservation {
    pub fn persist(self) -> Result<()> {
        let keep = FILE_DISPOSITION_INFO_EX {
            Flags: FILE_DISPOSITION_FLAG_ON_CLOSE,
        };
        for file in &self.0 {
            // SAFETY: this exclusive handle has DELETE access. ON_CLOSE
            // without DELETE clears its initial delete-on-close disposition.
            unsafe {
                SetFileInformationByHandle(
                    HANDLE(file.as_raw_handle()),
                    FileDispositionInfoEx,
                    std::ptr::from_ref(&keep).cast(),
                    size_of_val(&keep) as u32,
                )
            }
            .map_err(|_| Failure::Storage)?;
            #[cfg(test)]
            super::tests::interrupt("persist");
        }
        Ok(())
    }
}

impl Pair {
    pub fn reserve(dir: &Path, id: &str) -> Result<(Self, Reservation)> {
        let create = |path| {
            File::options()
                .access_mode(GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0)
                .share_mode(0)
                .create_new(true)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
                .open(path)
                .map_err(|_| Failure::Storage)
        };
        let [movie, poster] = paths(dir, id, true);
        let files = [create(movie)?, create(poster)?];
        let pair = Self {
            id: id.into(),
            dir: dir.into(),
            keys: [Some(identity(&files[0])?), Some(identity(&files[1])?)],
            hashes: None,
        };
        Ok((pair, Reservation(files)))
    }

    /// Check all files before removing a single index entry. A running
    /// export denies DELETE sharing and leaves the entire transaction intact.
    pub fn retire(entry: &Entry) -> Result<Self> {
        let mut pair = Self {
            id: entry.clip.id.clone(),
            dir: entry.clip.movie.parent().ok_or(Failure::Library)?.into(),
            keys: [None; 2],
            hashes: Some([entry.movie_hash, entry.poster_hash]),
        };
        for (i, path) in paths(&pair.dir, &pair.id, false).iter().enumerate() {
            if let Some(mut file) = open(path)? {
                pair.keys[i] = Some(identity(&file)?);
                if hash_file(&mut file)? != pair.hashes.unwrap()[i] {
                    return Err(Failure::Library);
                }
            }
        }
        Ok(pair)
    }

    pub fn ready(&mut self, entry: &Entry) {
        self.hashes = Some([entry.movie_hash, entry.poster_hash]);
    }

    pub fn valid(&self, retired: bool) -> bool {
        valid_id(&self.id)
            && self.dir.is_absolute()
            && !self
                .dir
                .components()
                .any(|c| c == std::path::Component::ParentDir)
            && if retired {
                self.hashes.is_some()
            } else {
                self.keys.iter().all(Option::is_some)
            }
    }

    pub fn install(&self) -> Result<()> {
        let dest = paths(&self.dir, &self.id, false);
        for (i, path) in paths(&self.dir, &self.id, true).iter().enumerate() {
            let file = open(path)?.ok_or(Failure::Storage)?;
            if Some(identity(&file)?) != self.keys[i] {
                return Err(Failure::Library);
            }
            drop(file);
            // SAFETY: both paths are local names generated from the same
            // validated directory. MoveFileW never replaces a colliding file.
            unsafe {
                MoveFileW(
                    &HSTRING::from(path.as_os_str()),
                    &HSTRING::from(dest[i].as_os_str()),
                )
            }
            .map_err(|_| Failure::Storage)?;
            #[cfg(test)]
            super::tests::interrupt(if i == 0 { "movie" } else { "poster" });
        }
        Ok(())
    }

    pub fn erase(&self, staging: bool) -> Result<()> {
        if !staging && self.hashes.is_none() {
            return Ok(());
        }
        for (i, path) in paths(&self.dir, &self.id, staging).iter().enumerate() {
            let Some(key) = self.keys[i] else {
                continue;
            };
            let Some(mut file) = open(path)? else {
                continue;
            };
            if identity(&file)? != key {
                continue;
            }
            if let Some(hashes) = self.hashes
                && hash_file(&mut file)? != hashes[i]
            {
                continue;
            }
            remove(&file)?;
            #[cfg(test)]
            if !staging && i == 0 {
                super::tests::interrupt("erase");
            }
        }
        Ok(())
    }
}
