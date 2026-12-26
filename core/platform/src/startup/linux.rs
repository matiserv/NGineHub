//! Plik pulpitu XDG tylko dla uruchomionej instalacji huba.
use super::Startup;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

impl Startup {
    fn entry(&self) -> io::Result<(PathBuf, String)> {
        let exe = std::env::current_exe()?;
        let file = self.file.strip_suffix(".exe").unwrap_or(self.file);
        if file != "nginehub" || exe.file_name() != Some(file.as_ref()) || !exe.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let path = crate::config_home()?.join("autostart/nginehub.desktop");
        Ok((path, desktop_entry(&exe)?))
    }

    pub fn available(&self) -> bool {
        self.entry().is_ok()
    }

    pub fn enabled(&self) -> bool {
        self.entry()
            .is_ok_and(|(path, entry)| matches(&path, &entry))
    }

    pub fn set(&self, on: bool) -> io::Result<()> {
        let (path, entry) = self.entry()?;
        update(&path, &entry, on)
    }
}

fn desktop_entry(exe: &Path) -> io::Result<String> {
    let path = exe
        .to_str()
        .filter(|p| !p.chars().any(char::is_control))
        .ok_or(io::ErrorKind::InvalidInput)?;
    // Exec jest najpierw dekodowany jako ciąg pliku desktop, dopiero potem
    // dzielony na argumenty. Nie uruchamiamy polecenia przez powłokę.
    let mut quoted = String::new();
    for ch in path.chars() {
        match ch {
            '"' | '$' | '`' => quoted.push_str("\\\\"),
            '\\' => quoted.push_str("\\\\\\"),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(ch);
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=NGineHub\nExec=\"{quoted}\"\nTerminal=false\n"
    ))
}

fn matches(path: &Path, entry: &str) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == entry.len() as u64)
        && fs::read_to_string(path).is_ok_and(|saved| saved == entry)
}

fn update(path: &Path, entry: &str, on: bool) -> io::Result<()> {
    // Nigdy nie usuwamy ani nie nadpisujemy wpisu innej instalacji.
    if matches(path, entry) {
        return if on { Ok(()) } else { fs::remove_file(path) };
    }
    if !on {
        return Ok(());
    }
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(entry.as_bytes())?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_quotes_exec_and_rejects_control_chars() {
        let entry = desktop_entry(Path::new("/a b/%f/$x/\"q\"/nginehub")).unwrap();
        assert!(entry.contains(r#"Exec="/a b/%%f/\\$x/\\"q\\"/nginehub""#));
        assert!(desktop_entry(Path::new("/a\nExec=x")).is_err());
    }

    #[test]
    fn preserves_entries_for_other_installations() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("autostart/nginehub.desktop");
        update(&file, "one", true).unwrap();
        update(&file, "one", true).unwrap();
        assert!(matches(&file, "one"));
        update(&file, "two", false).unwrap();
        assert!(update(&file, "two", true).is_err());
        assert!(matches(&file, "one"));
        update(&file, "one", false).unwrap();
        assert!(!file.exists());
    }
}
