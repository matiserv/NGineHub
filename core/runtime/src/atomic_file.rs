//! Replace a closed temporary file in the same directory. Briefly overlapping
//! Windows readers may lack FILE_SHARE_DELETE even when the writer has closed.
use std::{fs, io, path::Path};

pub fn replace(temp: impl AsRef<Path>, path: impl AsRef<Path>) -> io::Result<()> {
    retry_rename(|| fs::rename(temp.as_ref(), path.as_ref()))
}

fn retry_rename(mut rename: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    #[cfg(windows)]
    for ms in [1, 2, 4, 8, 16, 32] {
        match rename() {
            Err(err) if err.raw_os_error() == Some(32) => {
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
        for (error, limit) in [(5, 1), (32, 7)] {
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
