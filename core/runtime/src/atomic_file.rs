//! Replace a closed temporary file in the same directory. Briefly overlapping
//! Windows readers may lack FILE_SHARE_DELETE even when the writer has closed.
#[cfg(any(not(windows), test))]
use std::fs;
use std::{io, path::Path};

pub fn replace(temp: impl AsRef<Path>, path: impl AsRef<Path>) -> io::Result<()> {
    #[cfg(not(windows))]
    {
        retry_rename(|| fs::rename(temp.as_ref(), path.as_ref()))
    }
    #[cfg(windows)]
    {
        use windows::{
            Win32::Storage::FileSystem::{
                MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
            },
            core::HSTRING,
        };
        let from = HSTRING::from(temp.as_ref().as_os_str());
        let to = HSTRING::from(path.as_ref().as_os_str());
        if from.contains(&0) || to.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: null-terminated paths stay alive across all retries.
        retry_rename(|| {
            unsafe {
                MoveFileExW(
                    &from,
                    &to,
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            }
            .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
        })
    }
}

fn retry_rename(mut rename: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    #[cfg(windows)]
    for ms in [1, 2, 4, 8, 16, 32] {
        match rename() {
            Err(err) if matches!(err.raw_os_error(), Some(5 | 32)) => {
                std::thread::sleep(std::time::Duration::from_millis(ms))
            }
            outcome => return outcome,
        }
    }
    rename()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn overlapping_reader_on_destination() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("old");
        let src = dir.path().join("new");
        fs::write(&dst, "before").unwrap();
        fs::write(&src, "after").unwrap();
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&dst)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            drop(reader);
        });
        replace(&src, &dst).unwrap();
        release.join().unwrap();
        assert_eq!(fs::read_to_string(dst).unwrap(), "after");
    }
    #[test]
    fn only_a_transient_sharing_violation_gets_another_try() {
        let mut calls = 0;
        retry_rename(|| {
            calls += 1;
            if calls == 1 {
                Err(io::Error::from_raw_os_error(32))
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(calls, 2);
        for (error, limit) in [(5, 7), (32, 7), (3, 1)] {
            calls = 0;
            let err = retry_rename(|| {
                calls += 1;
                Err(io::Error::from_raw_os_error(error))
            })
            .unwrap_err();
            assert_eq!(err.raw_os_error(), Some(error));
            assert_eq!(calls, limit);
        }
    }
}
