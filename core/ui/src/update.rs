//! Ręczne aktualizacje Windows x64. Obie operacje wykonujemy poza wątkiem GUI.

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/matiserv/NGineHub/releases/latest";
const DOWNLOAD: &str = "https://github.com/matiserv/NGineHub/releases/download";
const SETUP: &str = "NGineHub-Setup-x64.exe";
const MAX_METADATA: u64 = 2 * 1024 * 1024;
const MAX_INSTALLER: u64 = 512 * 1024 * 1024;
const TEMP_PREFIX: &str = "setup-";
const RANDOM_CHARS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Current,
    Empty,
    Available(Release),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    size: u64,
    sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Verification,
    Other,
}

impl From<io::Error> for Error {
    fn from(_: io::Error) -> Self {
        Self::Other
    }
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo wymaga poprawnej wersji SemVer")
}

fn setup_url(version: &Version) -> String {
    format!("{DOWNLOAD}/v{version}/{SETUP}")
}

fn stable(version: &Version) -> bool {
    version.pre.is_empty() && version.build.is_empty()
}

/// Sprawdzanie pobiera tylko opis wydania. Nie uruchamia instalatora.
pub fn check() -> Result<Status, Error> {
    if let Ok(cache) = cache_dir() {
        clean_old_setups(&cache, Duration::from_secs(600));
    }
    let mut body = Vec::new();
    let code = download(LATEST, MAX_METADATA, &mut body)?;
    parse_response(code, &body, &current_version())
}

fn parse_response(code: u16, body: &[u8], current: &Version) -> Result<Status, Error> {
    match code {
        404 => return Ok(Status::Empty),
        200 => {}
        _ => return Err(Error::Other),
    }

    let release: GitHubRelease = serde_json::from_slice(body).map_err(|_| Error::Verification)?;
    let version = release
        .tag_name
        .strip_prefix('v')
        .and_then(|tag| Version::parse(tag).ok())
        .ok_or(Error::Verification)?;
    if release.draft || release.prerelease || !stable(&version) {
        return Err(Error::Verification);
    }
    if !version.cmp_precedence(current).is_gt() {
        return Ok(Status::Current);
    }

    let mut installers = release.assets.iter().filter(|a| a.name == SETUP);
    let installer = installers.next().ok_or(Error::Verification)?;
    if installers.next().is_some()
        || installer.state != "uploaded"
        || !(1..=MAX_INSTALLER).contains(&installer.size)
        || installer.browser_download_url != setup_url(&version)
    {
        return Err(Error::Verification);
    }

    let hex = installer
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(Error::Verification)?;
    let mut sha256 = [0; 32];
    for (i, byte) in sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| Error::Verification)?;
    }
    Ok(Status::Available(Release {
        version,
        size: installer.size,
        sha256,
    }))
}

/// Wywoływać po potwierdzeniu użytkownika. Sukces oznacza start kreatora,
/// który musi mieć możliwość zastąpienia plików po zamknięciu huba.
pub fn install(release: &Release) -> Result<(), Error> {
    if !stable(&release.version) || !release.version.cmp_precedence(&current_version()).is_gt() {
        return Err(Error::Verification);
    }
    let cache = cache_dir()?;
    fs::create_dir_all(&cache)?;
    let dir = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .rand_bytes(RANDOM_CHARS)
        .tempdir_in(cache)?;
    let path = dir.path().join(SETUP);
    {
        let mut file = File::create_new(&path)?;
        if download(&setup_url(&release.version), release.size, &mut file)? != 200 {
            return Err(Error::Other);
        }
        file.sync_all()?;
    }

    // Blokada zapisu i usunięcia od początku weryfikacji aż do CreateProcess.
    let verified = verify(&path, release)?;
    Command::new(&path).current_dir(dir.path()).spawn()?;
    drop(verified);
    // Uruchomiony instalator blokuje własny obraz. Błędy powyżej sprząta
    // TempDir, a ten jeden katalog usuniemy przy kolejnym sprawdzeniu.
    let _ = dir.keep();
    Ok(())
}

fn verify(path: &Path, release: &Release) -> Result<File, Error> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    let mut file = options.open(path)?;
    if file.metadata()?.len() != release.size {
        return Err(Error::Verification);
    }
    let mut sha = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    if sha.finalize()[..] != release.sha256 {
        return Err(Error::Verification);
    }
    Ok(file)
}

#[cfg(windows)]
fn system_curl() -> Result<Command, Error> {
    use std::ffi::OsString;
    use std::os::windows::{ffi::OsStringExt, process::CommandExt};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut path = [0u16; 32768];
    // SAFETY: funkcja dostaje mutowalny bufor razem z jego pojemnością.
    let len = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
    if len == 0 || len >= path.len() {
        return Err(Error::Other);
    }
    let system = PathBuf::from(OsString::from_wide(&path[..len]));
    let mut curl = Command::new(system.join("curl.exe"));
    curl.creation_flags(CREATE_NO_WINDOW).current_dir(system);
    Ok(curl)
}

#[cfg(not(windows))]
fn system_curl() -> Result<Command, Error> {
    Err(Error::Other)
}

fn download(url: &str, limit: u64, out: &mut impl Write) -> Result<u16, Error> {
    let mut curl = system_curl()?;
    // -q musi być pierwszym argumentem. Nie wczytujemy ustawień z .curlrc.
    curl.args([
        "-q",
        "--silent",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--user-agent",
        concat!("NGineHub/", env!("CARGO_PKG_VERSION")),
        "--write-out",
        "%{stderr}%{http_code}",
    ]);
    if url == LATEST {
        // Nie podążamy za przekierowaniem do innego repozytorium.
        curl.args([
            "--header",
            "Accept: application/vnd.github+json",
            "--max-time",
            "20",
        ]);
    } else {
        // GitHub przekierowuje pobrania plików na swój CDN.
        curl.args(["--location", "--max-redirs", "3", "--max-time", "300"]);
    }
    let mut child = curl
        .arg("--max-filesize")
        .arg(limit.to_string())
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // Także starsze wydania curl, które bez Content-Length nie stosowały
    // --max-filesize, mogą przekazać najwyżej limit + 1 bajt do aplikacji.
    let stdout = child
        .stdout
        .take()
        .expect("stdout skonfigurowano jako potok");
    let copied = io::copy(&mut stdout.take(limit + 1), out);
    if !matches!(copied, Ok(count) if count <= limit) {
        let _ = child.kill();
        let _ = child.wait();
        copied?;
        return Err(Error::Verification);
    }
    let result = child.wait_with_output()?;
    match result.status.code() {
        Some(0) => std::str::from_utf8(&result.stderr)
            .ok()
            .and_then(|code| code.parse().ok())
            .ok_or(Error::Other),
        Some(63) => Err(Error::Verification), // CURLE_FILESIZE_EXCEEDED
        _ => Err(Error::Other),
    }
}

fn cache_dir() -> Result<PathBuf, Error> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("Temp").join("NGineHub"))
        .ok_or(Error::Other)
}

/// Called by the uninstaller after the user confirms removal.
pub fn clean_cached_installers() {
    if let Ok(cache) = cache_dir() {
        clean_old_setups(&cache, Duration::ZERO);
    }
}

fn plain_directory(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

// Usuwamy tylko plik o znanej nazwie. Nigdy nie kasujemy drzewa katalogów.
fn clean_old_setups(cache: &Path, min_age: Duration) {
    if !fs::symlink_metadata(cache).is_ok_and(|m| plain_directory(&m)) {
        return;
    }
    let Ok(items) = fs::read_dir(cache) else {
        return;
    };
    for entry in items.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_prefix(TEMP_PREFIX)) else {
            continue;
        };
        if id.len() != RANDOM_CHARS || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !plain_directory(&metadata) {
            continue;
        }
        let age = metadata
            .modified()
            .ok()
            .and_then(|time| time.elapsed().ok());
        if min_age.is_zero() || age.is_some_and(|age| age >= min_age) {
            let _ = fs::remove_file(entry.path().join(SETUP));
            let _ = fs::remove_dir(entry.path());
        }
    }
    if min_age.is_zero() {
        let _ = fs::remove_dir(cache);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn metadata() -> Value {
        json!({
            "tag_name": "v1.10.0",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": "NGineHub-Setup-x64.exe",
                "state": "uploaded",
                "size": 3,
                "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                "browser_download_url": "https://github.com/matiserv/NGineHub/releases/download/v1.10.0/NGineHub-Setup-x64.exe"
            }]
        })
    }

    fn parse(value: &Value) -> Result<Status, Error> {
        parse_response(200, value.to_string().as_bytes(), &Version::new(1, 9, 0))
    }

    #[test]
    fn only_a_missing_release_means_empty() {
        let version = Version::new(1, 0, 0);
        assert_eq!(
            parse_response(404, b"Not Found", &version),
            Ok(Status::Empty)
        );
        for code in [301, 403, 429, 500] {
            assert_eq!(parse_response(code, b"", &version), Err(Error::Other));
        }
        assert_eq!(
            parse_response(200, b"<html>", &version),
            Err(Error::Verification)
        );
    }

    #[test]
    fn semver_prevents_reinstall_and_downgrade() {
        let body = metadata().to_string();
        for current in [Version::new(1, 10, 0), Version::new(2, 0, 0)] {
            assert_eq!(
                parse_response(200, body.as_bytes(), &current),
                Ok(Status::Current)
            );
        }
        let Status::Available(release) = parse(&metadata()).unwrap() else {
            panic!()
        };
        assert_eq!(release.version, Version::new(1, 10, 0));
    }

    #[test]
    fn drafts_prereleases_and_nonstandard_tags_are_rejected() {
        for field in ["draft", "prerelease"] {
            let mut value = metadata();
            value[field] = json!(true);
            assert_eq!(parse(&value), Err(Error::Verification));
        }
        for tag in [
            "1.10.0",
            "v01.10.0",
            "v1.10.0-beta",
            "v1.10.0+build",
            "v1.10.0/..",
        ] {
            let mut value = metadata();
            value["tag_name"] = json!(tag);
            value["assets"][0]["browser_download_url"] = json!(format!("{DOWNLOAD}/{tag}/{SETUP}"));
            assert_eq!(parse(&value), Err(Error::Verification));
        }
    }

    #[test]
    fn only_the_canonical_installer_url_is_accepted() {
        let mut value = metadata();
        let url = setup_url(&Version::new(1, 10, 0));
        for invalid in [
            url.replace("https:", "http:"),
            url.replace("github.com", "github.com.example.org"),
            url.replace("matiserv", "elsewhere"),
            url.replace("v1.10.0", "v1.11.0"),
            url.replace("x64.exe", "x86.exe"),
            format!("{url}?redirect=true"),
        ] {
            value["assets"][0]["browser_download_url"] = json!(invalid);
            assert_eq!(parse(&value), Err(Error::Verification));
        }
    }

    #[test]
    fn ambiguous_and_incomplete_installers_are_rejected() {
        let mut value = metadata();
        let asset = value["assets"][0].clone();
        value["assets"] = json!([asset, asset]);
        assert_eq!(parse(&value), Err(Error::Verification));

        for (field, invalid) in [
            ("name", json!("NGineHub-portable-x64.zip")),
            ("state", json!("starter")),
            ("size", json!(0)),
            ("size", json!(MAX_INSTALLER + 1)),
            ("digest", Value::Null),
            ("digest", json!("sha256:00")),
            ("digest", json!(format!("sha512:{}", "a".repeat(64)))),
            ("digest", json!(format!("sha256:{}", "z".repeat(64)))),
        ] {
            let mut value = metadata();
            value["assets"][0][field] = invalid;
            assert_eq!(parse(&value), Err(Error::Verification));
        }
    }

    #[test]
    fn checks_installer_bytes_and_length_before_launch() {
        let Status::Available(release) = parse(&metadata()).unwrap() else {
            panic!()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.bin");
        fs::write(&path, b"abc").unwrap();
        let verified = verify(&path, &release).unwrap();
        #[cfg(windows)]
        {
            assert!(File::create(&path).is_err());
            assert!(fs::remove_file(&path).is_err());
        }
        drop(verified);
        for contents in ["ab", "abd", "abcd"] {
            fs::write(&path, contents).unwrap();
            assert_eq!(verify(&path, &release).unwrap_err(), Error::Verification);
        }
    }

    #[test]
    fn uninstall_cleans_recent_download_and_only_empty_directories() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("NGineHub");
        let download = cache.join("setup-0123456789abcdef");
        fs::create_dir_all(&download).unwrap();
        fs::write(download.join(SETUP), b"download").unwrap();
        clean_old_setups(&cache, Duration::ZERO);
        assert!(!cache.exists());
        let unrelated = cache.join("setup-user");
        fs::create_dir_all(&unrelated).unwrap();
        fs::write(unrelated.join(SETUP), b"keep").unwrap();
        clean_old_setups(&cache, Duration::ZERO);
        assert_eq!(fs::read(unrelated.join(SETUP)).unwrap(), b"keep");
    }

    #[test]
    fn cleanup_preserves_other_files_and_recent_downloads() {
        let cache = tempfile::tempdir().unwrap();
        let dir = cache.path().join("setup-0123456789abcdef");
        fs::create_dir(&dir).unwrap();
        let setup = dir.join(SETUP);
        let other = dir.join("other.txt");
        let outside = cache.path().join(SETUP);
        for file in [&setup, &other, &outside] {
            fs::write(file, b"test").unwrap();
        }
        clean_old_setups(cache.path(), Duration::from_secs(600));
        assert!(setup.exists());
        clean_old_setups(cache.path(), Duration::ZERO);
        assert!(!setup.exists());
        assert!(other.exists());
        assert!(outside.exists());
    }
}
