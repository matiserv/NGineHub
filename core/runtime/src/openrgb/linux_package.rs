//! The portable Linux archive contains the extracted usr/ tree of the pinned
//! AppImage. No FUSE, elevated privileges or search for a system installation.
use super::release::PIN;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

fn root() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("OpenRGB"))
}

pub(super) fn contains(path: &Path) -> bool {
    root().is_ok_and(|dir| path == dir.join("bin/OpenRGB"))
}

pub fn package_ready() -> bool {
    executable().is_ok()
}

pub(super) fn install() -> Result<(), String> {
    executable().map(drop)
}

pub(super) fn executable() -> Result<PathBuf, String> {
    let dir = root().map_err(|e| e.to_string())?;
    if verified(&dir) {
        Ok(dir.join("bin/OpenRGB"))
    } else {
        Err(format!("OpenRGB {}: SHA-256", PIN.version))
    }
}

fn collect(root: &Path, dir: &Path, files: &mut Vec<String>) -> io::Result<()> {
    let invalid = || io::Error::other("OpenRGB tree");
    if !dir.symlink_metadata()?.is_dir() {
        return Err(invalid());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(root, &path, files)?;
        } else if kind.is_file() {
            let name = path
                .strip_prefix(root)
                .map_err(|_| invalid())?
                .to_str()
                .ok_or_else(invalid)?;
            if name.contains(['\n', '\r', '\\']) {
                return Err(invalid());
            }
            files.push(name.to_owned());
        } else {
            return Err(invalid());
        }
    }
    Ok(())
}

// Equivalent to the sorted, relative sha256sum listing in scripts/openrgb.py.
fn tree_hash(dir: &Path) -> io::Result<String> {
    let mut files = Vec::new();
    collect(dir, dir, &mut files)?;
    files.sort_unstable();
    let mut tree = Sha256::new();
    let mut buf = vec![0; 65536];
    for name in files {
        let mut file = fs::File::open(dir.join(&name))?;
        let mut hash = Sha256::new();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        tree.update(format!("{}  ./{}\n", digest(hash), name).as_bytes());
    }
    Ok(digest(tree))
}

fn digest(hash: Sha256) -> String {
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn verified(dir: &Path) -> bool {
    tree_hash(dir).is_ok_and(|hash| hash == PIN.platform.tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_changed_files_and_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("OpenRGB");
        fs::write(&file, b"exe").unwrap();
        let before = tree_hash(root.path()).unwrap();
        fs::write(&file, b"mod").unwrap();
        assert_ne!(before, tree_hash(root.path()).unwrap());
        assert!(!verified(root.path()));
        std::os::unix::fs::symlink(&file, root.path().join("lib")).unwrap();
        assert!(tree_hash(root.path()).is_err());
    }
}
