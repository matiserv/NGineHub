//! Oficjalna paczka portable z https://openrgb.org/releases.html.
//! Paczka jest dołączona do instalatora i portable. NGineHub nie pobiera jej w tle.
use super::release::PIN;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

const INSTALL_DIR: &str = "OpenRGB-1.1-x64";
const ZIP_DIR: &str = "OpenRGB Windows 64-bit";
const TREE_SIZE: u64 = 50_790_712;
const SUBDIRS: [&str; 3] = ["imageformats", "platforms", "styles"];

fn root() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("NGineHub"))
        .ok_or_else(|| "OpenRGB: LOCALAPPDATA".into())
}

fn archive() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("OpenRGB.zip"))
}

/// Only remove the unmodified manufacturer bundle on uninstall. Backups
/// may hold unrelated files, so they are retained unless verified as well.
pub fn remove_bundled_lighting() -> io::Result<()> {
    let root = root().map_err(io::Error::other)?;
    if !root.exists() {
        return Ok(());
    }
    let _guard = installation_lock(&root)?;
    let remove = |path: PathBuf| -> io::Result<()> {
        if verified(&path) {
            fs::remove_dir_all(path)?;
        }
        Ok(())
    };
    remove(root.join(INSTALL_DIR))?;
    for entry in fs::read_dir(&root)?.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(".openrgb-backup-")
            && entry
                .metadata()
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
        {
            remove(entry.path().join(INSTALL_DIR))?;
            let _ = fs::remove_dir(entry.path());
        }
    }
    Ok(())
}

pub fn package_ready() -> bool {
    root().is_ok_and(|root| verified(&root.join(INSTALL_DIR)))
        || archive().is_ok_and(|file| verify(&file, PIN.platform.size, PIN.platform.sha256).is_ok())
}

/// Rozpakuj wyłącznie archiwum dołączone do aplikacji. Gotowa kopia również
/// musi odpowiadać przypiętej wersji, łącznie z bibliotekami Qt.
pub(super) fn executable() -> Result<PathBuf, String> {
    let root = root()?;
    let installed = root.join(INSTALL_DIR);
    if verified(&installed) {
        return Ok(installed.join("OpenRGB.exe"));
    }
    prepare(&root, |zip| {
        let mut source = File::open(archive()?)?;
        if source.metadata()?.len() != PIN.platform.size {
            return Err(io::Error::other("OpenRGB.zip size"));
        }
        io::copy(
            &mut source.by_ref().take(PIN.platform.size),
            &mut File::create_new(zip)?,
        )?;
        Ok(())
    })
    .map_err(|error| format!("OpenRGB {}: {error}", PIN.version))
}

pub(super) fn install() -> Result<(), String> {
    executable().map(drop)
}

/// Czy ten plik pochodzi z naszego pakietu, a nie z instalacji użytkownika.
pub(super) fn contains(file: &Path) -> bool {
    let normal = |path: &Path| path.to_string_lossy().to_lowercase().replace('/', "\\");
    root().is_ok_and(|root| {
        let ours = normal(&root.join(INSTALL_DIR)) + "\\";
        normal(file).starts_with(&ours)
    })
}

#[cfg(test)]
pub(super) fn stage_test_copy(root: &Path, archive: &Path) -> io::Result<PathBuf> {
    prepare(root, |zip| fs::copy(archive, zip).map(drop))
}

fn prepare(root: &Path, fetch: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    // Hub i samodzielny panel mogą poprosić o tę samą paczkę równocześnie.
    let _guard = installation_lock(root)?;
    let installed = root.join(INSTALL_DIR);
    let exe = installed.join("OpenRGB.exe");
    if verified(&installed) {
        return Ok(exe);
    }

    let stage = tempfile::Builder::new()
        .prefix(".openrgb-")
        .tempdir_in(root)?;
    let archive = stage.path().join("openrgb.zip");
    fetch(&archive)?;
    // Nie pozwalamy zmienić archiwum między weryfikacją i odczytem przez tar.
    let zip = verify(&archive, PIN.platform.size, PIN.platform.sha256)?;
    let mut tar = system_tool("tar.exe")?;
    tar.current_dir(stage.path()).args(["-xf", "openrgb.zip"]);
    run(tar, "tar", 30)?;
    drop(zip);

    let unpacked = stage.path().join(ZIP_DIR);
    if !verified(&unpacked) {
        return Err(io::Error::other("OpenRGB.exe + DLL SHA-256"));
    }
    // Aktualny katalog mógł zawierać obce pliki. Zachowujemy go poza ścieżką
    // uruchamiania. Nowy katalog publikujemy w całości na tym samym woluminie.
    if installed.try_exists()? {
        let backup = tempfile::Builder::new()
            .prefix(".openrgb-backup-")
            .tempdir_in(root)?;
        fs::rename(&installed, backup.path().join(INSTALL_DIR))?;
        let _ = backup.keep();
    }
    fs::rename(unpacked, installed)?;
    Ok(exe)
}

fn installation_lock(root: &Path) -> io::Result<File> {
    let path = root.join(".openrgb.lock");
    let deadline = Instant::now() + Duration::from_secs(165);
    loop {
        match OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(&path)
        {
            Err(error) if error.raw_os_error() == Some(32) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

// Nie szukamy narzędzi po PATH ani w katalogu bieżącym aplikacji.
pub(super) fn system_tool(name: &str) -> io::Result<Command> {
    let mut buffer = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(io::Error::other("GetSystemDirectoryW"));
    }
    let directory = PathBuf::from(OsString::from_wide(&buffer[..len]));
    let mut command = Command::new(directory.join(name));
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(command)
}

pub(super) fn download(url: &str, destination: &Path, expected_size: u64) -> io::Result<()> {
    let mut curl = system_tool("curl.exe")?;
    // -q jako pierwszy argument wyłącza wczytywanie konfiguracji użytkownika.
    curl.args([
        "-q",
        "--fail",
        "--silent",
        "--location",
        "--max-redirs",
        "5",
    ])
    .args(["--proto", "=https", "--proto-redir", "=https"])
    .args([
        "--connect-timeout",
        "12",
        "--max-time",
        "120",
        "--max-filesize",
    ])
    .arg(expected_size.to_string())
    .arg("--url")
    .arg(url)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .stdin(Stdio::null());
    let mut file = File::create_new(destination)?;
    let mut child = curl.spawn()?;
    // Starszy curl nie wymusza limitu przy braku nagłówka Content-Length.
    let stream = child.stdout.take().unwrap();
    let bytes = io::copy(&mut stream.take(expected_size + 1), &mut file);
    if !matches!(bytes, Ok(n) if n == expected_size) {
        let _ = child.kill();
        let status = child.wait()?;
        bytes?;
        return Err(io::Error::other(format!("curl: {status} / Content-Length")));
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("curl: {status}")));
    }
    Ok(())
}

/// Otwarty uchwyt z FILE_SHARE_READ blokuje podmianę aż do użycia pliku.
pub(super) fn verify(path: &Path, expected_size: u64, sha256_lowercase: &str) -> io::Result<File> {
    let mut file = OpenOptions::new().read(true).share_mode(1).open(path)?;
    let mut hash = Sha256::new();
    if file.metadata()?.len() != expected_size
        || hash_file(&mut hash, &mut file, expected_size)? != expected_size
        || digest(hash) != sha256_lowercase
    {
        return Err(io::Error::other("SHA-256"));
    }
    Ok(file)
}

fn run(mut command: Command, name: &str, seconds: u64) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("{name}: {status}")))
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, name.to_owned()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(super) fn verified(directory: &Path) -> bool {
    tree_hash(directory).is_ok_and(|hash| hash == PIN.platform.tree)
}

// Sprawdzamy także ścieżki i biblioteki ładowane przez Qt. Odrzucamy nieznane
// podkatalogi i punkty ponownej analizy, zanim zaczniemy odczyt zawartości.
fn tree_hash(directory: &Path) -> io::Result<String> {
    const REPARSE_POINT: u32 = 0x400;
    let invalid = || io::Error::other("OpenRGB package");
    let mut files = Vec::new();
    let mut remaining = TREE_SIZE;
    for subdir in std::iter::once("").chain(SUBDIRS) {
        let path = directory.join(subdir);
        let metadata = path.symlink_metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(invalid());
        }
        for item in fs::read_dir(path)? {
            let item = item?;
            let metadata = item.metadata()?;
            let name = item.file_name().into_string().map_err(|_| invalid())?;
            if metadata.file_attributes() & REPARSE_POINT != 0 {
                return Err(invalid());
            }
            if metadata.is_dir() && subdir.is_empty() && SUBDIRS.contains(&name.as_str()) {
                continue;
            }
            if !metadata.is_file() || files.len() == 22 {
                return Err(invalid());
            }
            remaining = remaining.checked_sub(metadata.len()).ok_or_else(invalid)?;
            let relative = if subdir.is_empty() {
                name
            } else {
                format!("{subdir}/{name}")
            };
            files.push((relative, metadata.len()));
        }
    }
    if remaining != 0 || files.len() != 22 {
        return Err(invalid());
    }
    // W kolejności bajtowej: ścieżka UTF-8 z '/', NUL, długość u64 LE, treść.
    files.sort_unstable();
    let mut hash = Sha256::new();
    for (name, len) in files {
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(len.to_le_bytes());
        let mut file = File::open(directory.join(name))?;
        if hash_file(&mut hash, &mut file, len)? != len {
            return Err(invalid());
        }
    }
    Ok(digest(hash))
}

fn hash_file(hash: &mut Sha256, file: &mut File, limit: u64) -> io::Result<u64> {
    let mut buffer = [0u8; 32 * 1024];
    let mut total = 0;
    loop {
        let len = file.read(&mut buffer)?;
        if len == 0 {
            return Ok(total);
        }
        total += len as u64;
        if total > limit {
            return Err(io::Error::other("Content-Length"));
        }
        hash.update(&buffer[..len]);
    }
}

fn digest(hash: Sha256) -> String {
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an existing NGineHub copy of OpenRGB"]
    fn existing_package_is_ready_without_a_download_or_a_server() {
        assert!(package_ready());
    }

    #[test]
    fn verification_checks_size_hash_and_blocks_replacement() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("package.bin");
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        fs::write(&file, b"abc").unwrap();
        assert!(verify(&file, 2, sha).is_err());
        let guard = verify(&file, 3, sha).unwrap();
        assert!(fs::write(&file, b"xyz").is_err());
        drop(guard);
        fs::write(&file, b"xyz").unwrap();
        assert!(verify(&file, 3, sha).is_err());
    }

    #[test]
    fn invalid_download_does_not_replace_an_existing_directory() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(INSTALL_DIR);
        fs::create_dir(&directory).unwrap();
        let exe = directory.join("OpenRGB.exe");
        fs::write(&exe, b"old").unwrap();
        assert!(prepare(root.path(), |zip| fs::write(zip, b"broken")).is_err());
        assert_eq!(fs::read(exe).unwrap(), b"old");
        assert!(!verified(&directory));
    }

    #[test]
    #[ignore = "requires the official OpenRGB 1.1 ZIP in target/openrgb-package"]
    fn official_archive_roundtrip() {
        let root = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/openrgb-package")
            .join(PIN.platform.file);
        let fetch = |zip: &Path| fs::copy(&source, zip).map(|_| ());
        let exe = prepare(root.path(), fetch).unwrap();
        assert!(exe.is_file());
        assert_eq!(prepare(root.path(), |_| panic!("offline")).unwrap(), exe);
        let directory = exe.parent().unwrap();
        fs::write(directory.join("untrusted.dll"), b"").unwrap();
        assert!(!verified(directory));
        assert_eq!(prepare(root.path(), fetch).unwrap(), exe);
        assert!(!directory.join("untrusted.dll").exists());
        fs::write(directory.join("PawnIOLib.dll"), [0; 4096]).unwrap();
        assert!(!verified(directory));
    }
}
