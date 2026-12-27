//! Pin the packaged audio helper and effect to the exact build.
//! Keep the input handle open through the operation, denying writes/deletes.
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
pub fn verified(path: &Path, expected: Option<&str>) -> io::Result<File> {
    let Some(expected) =
        expected.filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    else {
        return Err(io::ErrorKind::PermissionDenied.into());
    };
    let mut source = File::options().read(true).share_mode(1).open(path)?;
    if !source.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0; 16384];
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    if !hex(&digest.finalize()).eq_ignore_ascii_case(expected) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    source.rewind()?;
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unpinned_or_replaced_payload_and_holds_the_verified_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("effect.bin");
        std::fs::write(&path, b"expected").unwrap();
        let pin = hex(&Sha256::digest(b"expected"));
        assert!(verified(&path, None).is_err());
        let file = verified(&path, Some(&pin)).unwrap();
        assert!(std::fs::write(&path, b"other").is_err());
        drop(file);
        std::fs::write(&path, b"other").unwrap();
        assert!(verified(&path, Some(&pin)).is_err());
    }
}
