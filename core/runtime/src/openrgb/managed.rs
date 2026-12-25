//! OpenRGB działa bez GUI, w odrębnym katalogu, z nasłuchem tylko na pętli
//! zwrotnej. Nie wczytuje profili użytkownika z jego instalacji OpenRGB.
use std::{
    fs, io,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use tempfile::TempDir;
use windows::Win32::{
    Foundation::HANDLE,
    System::{JobObjects::*, Threading::CREATE_NO_WINDOW},
};

use super::{Client, Family};

pub(super) struct Server {
    process: Child,
    _job: OwnedHandle,
    _profile: TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        // Nie wywołujemy polecenia zamknięcia przez SDK. Nigdy nie chcemy
        // ubić cudzej sesji, nawet jeśli w międzyczasie przejęła port.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn job() -> windows::core::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // System zamknie również proces pomocniczy po awarii aplikacji.
    unsafe {
        let handle = CreateJobObjectW(None, None)?;
        let owner = OwnedHandle::from_raw_handle(handle.0);
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )?;
        Ok(owner)
    }
}

fn enabled(family: Family, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match family {
        Family::Gigabyte => {
            name.starts_with("gigabyte rgb fusion")
                || (name.starts_with("gigabyte ")
                    && ["geforce ", "gtx ", "radeon ", " rx "]
                        .iter()
                        .any(|word| name.contains(word)))
        }
        Family::Gainward => {
            name.starts_with("palit geforce rtx ")
                || name.starts_with("gainward geforce rtx ")
                || name == "gainward geforce gtx 1660 super ghost"
        }
    }
}

fn settings(family: Option<Family>, address: SocketAddr) -> serde_json::Value {
    // OpenRGB domyślnie uruchamia każdy brakujący detektor. Lista pochodzi
    // z tej samej wersji co archiwum pobierane przez package.rs.
    let detectors: std::collections::BTreeMap<_, _> = include_str!("detectors.txt")
        .lines()
        .map(|name| {
            (
                name.replace("\\x20", " "),
                family.is_some_and(|f| enabled(f, name)),
            )
        })
        .collect();
    serde_json::json!({
        "Server": { "default_host": address.ip().to_string(), "default_port": address.port(), "all_controllers": false },
        "Client": { "clients": [] },
        "QMKOpenRGBDevices": { "devices": [] },
        "QMKVialRGBDevices": { "devices": [] },
        "Detectors": { "detectors": detectors, "initial_detection_delay_ms": 0, "hid_safe_mode": false }
    })
}

/// Brak rodziny służy wyłącznie do testów protokołu bez skanowania sprzętu.
pub(super) fn start(exe: &Path, family: Option<Family>) -> io::Result<(SocketAddr, Server)> {
    let root = tempfile::Builder::new().prefix("nginehub-rgb-").tempdir()?;
    let profile = root.path().join("OpenRGB");
    fs::create_dir(&profile)?;
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let endpoint = socket.local_addr()?;
    fs::write(
        profile.join("OpenRGB.json"),
        settings(family, endpoint).to_string(),
    )?;
    let mut command = Command::new(exe);
    command
        .current_dir(exe.parent().ok_or(io::ErrorKind::InvalidInput)?)
        .env("APPDATA", root.path())
        .env_remove("QT_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM_PLUGIN_PATH")
        .env_remove("QT_QPA_PLATFORM")
        .arg("--config")
        .arg(&profile)
        .args([
            "--noautoconnect",
            "--server",
            "--server-host",
            "127.0.0.1",
            "--server-port",
        ])
        .arg(endpoint.port().to_string())
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if family.is_none() {
        command.arg("--nodetect");
    }
    let job = job()?;
    drop(socket);
    let mut server = Server {
        process: command.spawn()?,
        _job: job,
        _profile: root,
    };
    unsafe {
        AssignProcessToJobObject(
            HANDLE(server._job.as_raw_handle()),
            HANDLE(server.process.as_raw_handle()),
        )?;
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait()? {
            return Err(io::Error::other(format!("OpenRGB {status}")));
        }
        if Client::connect(endpoint).is_ok() {
            return Ok((endpoint, server));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(io::ErrorKind::TimedOut.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_the_private_server() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let cfg = settings(Some(Family::Gigabyte), address);
        assert_eq!(cfg["Server"]["default_host"], "127.0.0.1");
        assert_eq!(cfg["Server"]["default_port"], 16424);
        assert_eq!(cfg["Client"]["clients"], serde_json::json!([]));
        let flags = cfg["Detectors"]["detectors"].as_object().unwrap();
        assert!(flags.len() > 200);
        assert!(flags.values().any(|flag| flag == true));
        assert!(
            flags
                .iter()
                .any(|(name, flag)| enabled(Family::Gainward, name) && flag == false)
        );
        assert!(!enabled(Family::Gigabyte, "SteelSeries Apex 7"));
        assert!(!enabled(Family::Gainward, "HyperX Pulsefire"));
    }

    #[test]
    #[ignore = "Wymaga wypakowanej oficjalnej wersji OpenRGB 1.1, bez detekcji sprzętu"]
    fn real_server_without_hardware() {
        use sha2::{Digest, Sha256};
        let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/openrgb-package/OpenRGB Windows 64-bit/OpenRGB.exe")
            .canonicalize()
            .unwrap();
        let hash = Sha256::digest(fs::read(&exe).unwrap());
        assert_eq!(
            hash.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "e26ae71162795a8abcfb90c05c1572a00ba06ca63b886aca57392a0138963b1e"
        );
        let (endpoint, server) = start(&exe, None).unwrap();
        assert!(
            Client::connect(endpoint)
                .unwrap()
                .discover()
                .unwrap()
                .is_empty()
        );
        drop(server);
        assert!(Client::connect(endpoint).is_err());
    }
}
