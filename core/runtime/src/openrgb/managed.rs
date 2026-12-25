//! OpenRGB działa bez GUI, w odrębnym katalogu, z nasłuchem tylko na pętli
//! zwrotnej. Nie wczytuje profili użytkownika z jego instalacji OpenRGB.
use std::{
    fs, io,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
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

use super::{COUNT, Client, DEFAULT_PORT, Endpoint, Family, MAX_CONTROLLERS, razer_strip};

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

// Zwalniamy rezerwację tuż przed uruchomieniem OpenRGB. W tym krótkim oknie
// inny proces mógłby przejąć port, więc sprawdzamy PID konkretnego połączenia
// po zestawieniu TCP, jeszcze przed wysłaniem pierwszego bajtu protokołu.
pub(super) fn verify_peer(socket: &TcpStream, expected_pid: u32) -> io::Result<()> {
    use windows::Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER,
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_CONNECTIONS,
        },
        Networking::WinSock::AF_INET,
    };

    let server = socket.peer_addr()?;
    let client = socket.local_addr()?;
    let localhost = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
    // MIB_TCPTABLE_OWNER_PID zawiera licznik i wiersze po sześć pól DWORD.
    // https://learn.microsoft.com/windows/win32/api/tcpmib/ns-tcpmib-mib_tcprow_owner_pid
    let mut buffer = vec![0u32; 4096];
    for attempt in 0..4 {
        let mut bytes = size_of_val(&buffer[..]) as u32;
        let result = unsafe {
            GetExtendedTcpTable(
                Some(buffer.as_mut_ptr().cast()),
                &mut bytes,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER.0 && bytes <= 4 * 1024 * 1024 {
            buffer.resize(bytes.div_ceil(4) as usize, 0);
            continue;
        }
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        for row in buffer[1..].chunks_exact(6).take(buffer[0] as usize) {
            let [state, local_ip, local_port, remote_ip, remote_port, pid] = row else {
                unreachable!()
            };
            if *state == MIB_TCP_STATE_ESTAB.0 as u32
                && *local_ip == localhost
                && *remote_ip == localhost
                && u16::from_be(*local_port as u16) == server.port()
                && u16::from_be(*remote_port as u16) == client.port()
            {
                return if *pid == expected_pid {
                    Ok(())
                } else {
                    Err(io::ErrorKind::PermissionDenied.into())
                };
            }
        }
        if attempt < 3 {
            thread::sleep(Duration::from_millis(20));
        }
    }
    Err(io::ErrorKind::PermissionDenied.into())
}

fn reserve_port() -> io::Result<TcpListener> {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    if socket.local_addr()?.port() == DEFAULT_PORT {
        // Zachowaj pierwszą rezerwację, dopóki system nie przydzieli innego portu.
        return TcpListener::bind((Ipv4Addr::LOCALHOST, 0));
    }
    Ok(socket)
}

fn enabled(family: Family, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match family {
        Family::Razer => {
            if matches!(
                name.as_str(),
                "razer chroma addressable rgb controller"
                    | "razer chroma hdk"
                    | "razer chroma pc case lighting kit"
            ) {
                return true;
            }
            // PID 0F21 jest współdzielony ze stacją dokującą.
            name != "razer kraken kitty black edition"
                && name
                    .strip_prefix("razer ")
                    .and_then(|model| model.split_whitespace().next())
                    .is_some_and(|model| {
                        matches!(
                            model,
                            "abyssus"
                                | "basilisk"
                                | "blackwidow"
                                | "blade"
                                | "book"
                                | "cobra"
                                | "cynosa"
                                | "deathadder"
                                | "deathstalker"
                                | "diamondback"
                                | "firefly"
                                | "goliathus"
                                | "huntsman"
                                | "kraken"
                                | "lancehead"
                                | "leviathan"
                                | "mamba"
                                | "naga"
                                | "nommo"
                                | "orbweaver"
                                | "ornata"
                                | "seiren"
                                | "strider"
                                | "tartarus"
                                | "tiamat"
                                | "viper"
                        )
                    })
        }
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

fn settings(family: Option<Family>, address: SocketAddr, unique_argb: bool) -> serde_json::Value {
    // OpenRGB domyślnie uruchamia każdy brakujący detektor. Lista pochodzi
    // z tej samej wersji co archiwum pobierane przez package.rs.
    let detectors: std::collections::BTreeMap<_, _> = include_str!("detectors.txt")
        .lines()
        .map(|name| {
            let name = name.replace("\\x20", " ");
            let active = family.is_some_and(|f| enabled(f, &name))
                && (unique_argb || name != razer_strip::DETECTOR);
            (name, active)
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

// ResourceManager OpenRGB 1.1 otwiera port przed BeginDetection. SDK v1 nie
// dostaje komunikatu DetectionComplete. Czekamy na stabilną listę urządzeń
// i uwzględniamy wolniejsze wykrywanie USB po enumeracji interfejsów I2C.
#[derive(Default)]
struct Scan {
    previous: Option<(u32, Instant)>,
}

impl Scan {
    fn ready(&mut self, count: u32, now: Instant) -> bool {
        let Some((previous, since)) = self.previous.filter(|(n, _)| *n == count) else {
            self.previous = Some((count, now));
            return false;
        };
        let quiet = if previous == 0 {
            Duration::from_secs(8)
        } else {
            Duration::from_millis(650)
        };
        now.duration_since(since) >= quiet
    }
}

/// Brak rodziny służy wyłącznie do testów protokołu bez skanowania sprzętu.
pub(super) fn start(exe: &Path, family: Option<Family>) -> io::Result<(Endpoint, Server)> {
    let root = tempfile::Builder::new().prefix("nginehub-rgb-").tempdir()?;
    let profile = root.path().join("OpenRGB");
    fs::create_dir(&profile)?;
    let socket = reserve_port()?;
    let endpoint = socket.local_addr()?;
    // Ogranicz dobieranie dwóch interfejsów 0F1F już podczas startu OpenRGB.
    let unique_argb = family == Some(Family::Razer)
        && razer_strip::unique_id(&crate::adapters::usb_instances()).is_some();
    fs::write(
        profile.join("OpenRGB.json"),
        settings(family, endpoint, unique_argb).to_string(),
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
    let endpoint = Endpoint {
        address: endpoint,
        pid: server.process.id(),
    };
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut scan = Scan::default();
    let mut probe = None;
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait()? {
            return Err(io::Error::other(format!("OpenRGB {status}")));
        }
        if probe.is_none() {
            match Client::connect(endpoint) {
                Ok(client) => probe = Some(client),
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Err(error),
                Err(_) => {}
            }
        }
        if let Some(client) = &mut probe {
            client.deadline = deadline.min(Instant::now() + super::TIMEOUT);
            match client.number(COUNT, &[]) {
                Ok(count) if count <= MAX_CONTROLLERS => {
                    if family.is_none() || scan.ready(count, Instant::now()) {
                        return Ok((endpoint, server));
                    }
                }
                Ok(_) => return Err(super::invalid()),
                Err(_) => {
                    // Zmiana listy jest naturalna w trakcie skanowania.
                    probe = None;
                    scan = Scan::default();
                }
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(io::ErrorKind::TimedOut.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_sessions_reserve_distinct_private_ports() {
        let first = reserve_port().unwrap();
        let second = reserve_port().unwrap();
        let a = first.local_addr().unwrap();
        let b = second.local_addr().unwrap();
        assert_eq!(a.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(a.port(), DEFAULT_PORT);
        assert_ne!(a, b);
    }

    #[test]
    fn refuses_another_process_before_sending_the_sdk_hello() {
        let listener = reserve_port().unwrap();
        let address = listener.local_addr().unwrap();
        let job = thread::spawn(move || {
            use std::io::Read;
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(super::super::TIMEOUT))
                .unwrap();
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let endpoint = Endpoint {
            address,
            pid: std::process::id() + 1,
        };
        assert_eq!(
            Client::connect(endpoint).err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        job.join().unwrap();
    }

    #[test]
    fn restricts_the_private_server() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let cfg = settings(Some(Family::Gigabyte), address, false);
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
        assert!(enabled(Family::Razer, "Razer Basilisk V3"));
        for model in [
            "Razer Chroma Addressable RGB Controller",
            "Razer Chroma HDK",
            "Razer Chroma PC Case Lighting Kit",
        ] {
            assert!(enabled(Family::Razer, model));
        }
        assert!(!enabled(Family::Razer, "Razer Chroma Mug Holder"));
        assert!(!enabled(
            Family::Razer,
            "Lian Li O11 Dynamic - Razer Edition"
        ));
        assert!(!enabled(Family::Razer, "Gigabyte RGB Fusion"));
        assert!(!enabled(Family::Gigabyte, "SteelSeries Apex 7"));
        assert!(!enabled(Family::Gainward, "HyperX Pulsefire"));
        assert_eq!(flags["Gigabyte RGB Fusion 2 USB"], true);
        for unique in [false, true] {
            let razer = settings(Some(Family::Razer), address, unique);
            let flags = &razer["Detectors"]["detectors"];
            assert_eq!(flags[razer_strip::DETECTOR], unique);
            assert_eq!(flags["Razer Chroma HDK"], true);
        }
        let gpu = settings(Some(Family::Gainward), address, false);
        let gpu = &gpu["Detectors"]["detectors"];
        assert_eq!(gpu["Palit GeForce RTX 5070 Ti GameRock"], true);
        assert_eq!(gpu["Gigabyte RGB Fusion 2 USB"], false);
    }

    #[test]
    fn listening_socket_does_not_finish_a_delayed_scan() {
        let mut scan = Scan::default();
        let t = Instant::now();
        assert!(!scan.ready(0, t));
        assert!(!scan.ready(0, t + Duration::from_secs(5)));
        assert!(!scan.ready(1, t + Duration::from_secs(6)));
        assert!(!scan.ready(2, t + Duration::from_millis(6400)));
        assert!(!scan.ready(2, t + Duration::from_millis(6800)));
        assert!(scan.ready(2, t + Duration::from_millis(7100)));
        let mut scan = Scan::default();
        assert!(!scan.ready(0, t));
        assert!(scan.ready(0, t + Duration::from_secs(9)));
    }

    #[test]
    #[ignore = "Wymaga wypakowanej oficjalnej wersji OpenRGB 1.1, bez detekcji sprzętu"]
    fn real_server_without_hardware() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/openrgb-package/OpenRGB Windows 64-bit/OpenRGB.exe")
            .canonicalize()
            .unwrap();
        assert!(super::super::package::verified(exe.parent().unwrap()));
        let (endpoint, server) = start(&exe, None).unwrap();
        assert_eq!(endpoint.pid, server.process.id());
        assert_ne!(endpoint.address.port(), DEFAULT_PORT);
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
