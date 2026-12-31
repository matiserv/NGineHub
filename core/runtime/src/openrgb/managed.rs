//! OpenRGB działa bez GUI, w odrębnym katalogu, z nasłuchem tylko na pętli
//! zwrotnej. Nie wczytuje profili użytkownika z jego instalacji OpenRGB.
use std::{
    fs, io,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
use std::os::windows::{io::OwnedHandle, process::CommandExt};
use tempfile::TempDir;
#[cfg(windows)]
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

#[cfg(windows)]
use super::foreign;
use super::{
    COUNT, Client, DEFAULT_PORT, Endpoint, Family, MAX_CONTROLLERS, msi, razer_strip, usb,
};

pub(super) struct Server {
    process: Child,
    #[cfg(windows)]
    _job: OwnedHandle,
    _profile: TempDir,
}

impl Server {
    pub fn running(&mut self) -> bool {
        matches!(self.process.try_wait(), Ok(None))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Nie wywołujemy polecenia zamknięcia przez SDK. Nigdy nie chcemy
        // ubić cudzej sesji, nawet jeśli w międzyczasie przejęła port.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

// Zwalniamy rezerwację tuż przed uruchomieniem OpenRGB. W tym krótkim oknie
// inny proces mógłby przejąć port, więc sprawdzamy PID konkretnego połączenia
// po zestawieniu TCP, jeszcze przed wysłaniem pierwszego bajtu protokołu.
#[cfg(windows)]
pub(super) fn verify_peer(socket: &std::net::TcpStream, expected_pid: u32) -> io::Result<()> {
    use windows::Win32::NetworkManagement::IpHelper::{
        MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_CONNECTIONS,
    };

    let server = socket.peer_addr()?;
    let client = socket.local_addr()?;
    let localhost = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
    for attempt in 0..4 {
        let rows = foreign::sockets(TCP_TABLE_OWNER_PID_CONNECTIONS)?;
        for [state, local_ip, local_port, remote_ip, remote_port, pid] in rows {
            if state == MIB_TCP_STATE_ESTAB.0 as u32
                && local_ip == localhost
                && remote_ip == localhost
                && u16::from_be(local_port as u16) == server.port()
                && u16::from_be(remote_port as u16) == client.port()
            {
                return if pid == expected_pid {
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

/// Sterownik SuperIO. W OpenRGB 1.1 obsługuje tylko dwie płyty, ale zanim
/// sprawdzi model, wysyła polecenia do układu na każdej płycie GIGABYTE.
const SUPER_IO: &str = "Gigabyte RGB";
const SUPER_IO_BOARDS: [&str; 2] = ["X570 UD", "Z390 DESIGNARE-CF"];

/// Detektory na magistrali systemowej. Gdy działa też OpenRGB użytkownika,
/// należy ona do niego. Włączenie choć jednego detektora pamięci odpytuje
/// gniazda wszystkich modułów, także tych, którymi on steruje.
const SYSTEM_BUS: [&str; 3] = [
    "Gigabyte RGB Fusion",
    "Gigabyte RGB Fusion 2 SMBus",
    "Gigabyte RGB Fusion 2 DRAM",
];

/// Urządzenia AORUS spoza kart i płyt, wszystkie z interfejsem USB.
const GIGABYTE_PERIPHERALS: [&str; 8] = [
    "gigabyte aorus atc800",
    "gigabyte aorus c300 glass",
    "gigabyte aorus 15bkf backlight",
    "gigabyte aorus 15bkf keyboard",
    "gigabyte aorus 17x backlight",
    "gigabyte aorus 17x keyboard",
    "gigabyte aorus m2",
    "gigabyte aorus waterforce x ii 360",
];

/// Karty Palit i Gainward, które OpenRGB wykrywa pod nazwą układu NVIDIA.
const NVIDIA_NAMED_CARDS: [&str; 3] = [
    "nvidia geforce rtx 2060 super",
    "nvidia geforce rtx 2080 super",
    "nvidia nvapi illumination",
];

/// Detektory ASUS, które działają na magistrali płyty głównej, w sterowniku
/// ACPI, przez dysk albo na wbudowanej klawiaturze laptopa. Pomyłka może tam
/// zaszkodzić sprzętowi, którego nie da się odłączyć.
const RISKY_ASUS: [&str; 8] = [
    "asus aura smbus motherboard",
    "asus aura core",
    "asus tuf laptop",
    "asus rog strix scar 15",
    "asus rog strix scar 17",
    "asus rog ally",
    "asus rog ally x",
    "asus rog arion",
];

/// Detektory zarezerwowane przez dedykowaną integrację, także gdy na
/// konkretnej płycie lub przy danej liczbie urządzeń pomija ona część z nich.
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
                || name.eq_ignore_ascii_case(SUPER_IO)
                || GIGABYTE_PERIPHERALS.contains(&name.as_str())
        }
        Family::Gainward => {
            name.starts_with("palit geforce ")
                || name.starts_with("gainward geforce ")
                || NVIDIA_NAMED_CARDS.contains(&name.as_str())
        }
        Family::Asus => name.starts_with("asus ") && !RISKY_ASUS.contains(&name.as_str()),
        Family::Msi => msi::enabled(&name),
        Family::CoolerMaster => name.starts_with("cooler master "),
        Family::RgbNgine => false,
    }
}

/// Podział detektorów między serwery i warunki uruchomienia sterowników marki.
#[derive(Clone, Copy, Default)]
struct Conditions<'a> {
    dedicated: &'a [Family],
    unique_argb: bool,
    super_io_board: bool,
    msi_board: msi::Board,
    /// Obok działa OpenRGB użytkownika.
    beside: bool,
}

impl<'a> Conditions<'a> {
    fn check(family: Option<Family>, beside: bool, dedicated: &'a [Family]) -> Self {
        let hardware = crate::adapters::HardwareSnapshot::default();
        Self {
            dedicated,
            // Ogranicz dobieranie dwóch interfejsów 0F1F już podczas startu OpenRGB.
            unique_argb: family == Some(Family::Razer)
                && razer_strip::unique_id(hardware.usb()).is_some(),
            super_io_board: family == Some(Family::Gigabyte)
                && !super::has_usb_rgb_board(hardware.usb())
                && hardware.base_board().is_some_and(super_io_board),
            msi_board: (family == Some(Family::Msi))
                .then(|| hardware.base_board())
                .flatten()
                .map(msi::Board::new)
                .unwrap_or_default(),
            beside,
        }
    }

    fn allow(self, detector: &str) -> bool {
        match detector {
            // The pinned package currently has a detector only for MK850.
            // CK720/721 also have native drivers, including on package update.
            "Cooler Master MK850"
            | "Cooler Master CK720"
            | "Cooler Master CK721"
            | "Cooler Master SK620 Black"
            | "Cooler Master SK620 White" => false,
            razer_strip::DETECTOR => self.unique_argb,
            SUPER_IO => self.super_io_board && !self.beside,
            _ => {
                self.msi_board.allows(detector) && !(self.beside && SYSTEM_BUS.contains(&detector))
            }
        }
    }
}

fn super_io_board((vendor, model): (&str, &str)) -> bool {
    vendor == "Gigabyte Technology Co., Ltd." && SUPER_IO_BOARDS.contains(&model)
}

fn settings(
    family: Option<Family>,
    address: SocketAddr,
    conditions: Conditions<'_>,
) -> serde_json::Value {
    // DetectionManager::UpdateDetectorSettings w OpenRGB 1.1 uzupełnia
    // brakujące wpisy domyślną wartością każdego sterownika. Dla rgbNgine
    // wyłączamy tylko detektory aktywnych integracji, także spoza USB.
    let detectors: std::collections::BTreeMap<_, _> = include_str!("detectors.txt")
        .lines()
        .filter_map(|name| {
            let name = name.replace("\\x20", " ");
            if family == Some(Family::RgbNgine) {
                return conditions
                    .dedicated
                    .iter()
                    .any(|&brand| enabled(brand, &name))
                    .then_some((name, false));
            }
            let active = family.is_some_and(|f| enabled(f, &name)) && conditions.allow(&name);
            Some((name, active))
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

// ResourceManager OpenRGB 1.1 otwiera port przed BeginDetection. SDK w wersji 5
// nie dostaje komunikatu DetectionComplete. Czekamy na stabilną listę urządzeń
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
pub(super) fn start(
    exe: &Path,
    family: Option<Family>,
    beside: bool,
    dedicated: &[Family],
) -> io::Result<(Endpoint, Server)> {
    let root = tempfile::Builder::new().prefix("nginehub-rgb-").tempdir()?;
    let profile = root.path().join("OpenRGB");
    fs::create_dir(&profile)?;
    let socket = reserve_port()?;
    let endpoint = socket.local_addr()?;
    fs::write(
        profile.join("OpenRGB.json"),
        settings(
            family,
            endpoint,
            Conditions::check(family, beside, dedicated),
        )
        .to_string(),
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
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if family.is_none() {
        command.arg("--nodetect");
    }
    #[cfg(windows)]
    let job = {
        command.creation_flags(CREATE_NO_WINDOW.0);
        crate::process::child_job()?
    };
    #[cfg(target_os = "linux")]
    {
        use rustix::process::{self, Signal};
        use std::os::unix::process::CommandExt;
        let lib = exe
            .parent()
            .and_then(Path::parent)
            .ok_or(io::ErrorKind::InvalidInput)?
            .join("lib");
        command
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path())
            .env("XDG_DATA_HOME", root.path())
            .env("XDG_CACHE_HOME", root.path())
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("LD_LIBRARY_PATH", lib);
        let parent = process::getpid();
        // SAFETY: only prctl and getppid run between fork and exec.
        unsafe {
            command.pre_exec(move || {
                process::set_parent_process_death_signal(Some(Signal::KILL))?;
                if process::getppid() != Some(parent) {
                    return Err(io::Error::from_raw_os_error(3));
                }
                Ok(())
            });
        }
    }
    if family == Some(Family::RgbNgine)
        && (beside || !usb::enabled() || super::running() != super::Running::Nobody)
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    drop(socket);
    let mut server = Server {
        process: command.spawn()?,
        #[cfg(windows)]
        _job: job,
        _profile: root,
    };
    #[cfg(windows)]
    crate::process::attach(&server._job, &server.process)?;
    let endpoint = Endpoint {
        address: endpoint,
        pid: server.process.id(),
        foreign: false,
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
    use std::collections::BTreeSet;

    const DEDICATED: [Family; Family::COUNT - 1] = [
        Family::Gigabyte,
        Family::Gainward,
        Family::Razer,
        Family::Asus,
        Family::Msi,
        Family::CoolerMaster,
    ];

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
            foreign: false,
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
        let cfg = settings(Some(Family::Gigabyte), address, Conditions::default());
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
            let conditions = Conditions {
                unique_argb: unique,
                ..Conditions::default()
            };
            let razer = settings(Some(Family::Razer), address, conditions);
            let flags = &razer["Detectors"]["detectors"];
            assert_eq!(flags[razer_strip::DETECTOR], unique);
            assert_eq!(flags["Razer Chroma HDK"], true);
        }
        let gpu = settings(Some(Family::Gainward), address, Conditions::default());
        let gpu = &gpu["Detectors"]["detectors"];
        assert_eq!(gpu["Palit GeForce RTX 5070 Ti GameRock"], true);
        assert_eq!(gpu["Gigabyte RGB Fusion 2 USB"], false);
    }

    #[test]
    fn every_pinned_detector_of_both_pc_brands_is_enabled() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let active = |family| {
            let config = settings(Some(family), address, Conditions::default());
            let detectors = config["Detectors"]["detectors"].as_object().unwrap();
            let names = detectors.iter().filter(|(_, on)| **on == true);
            names.map(|(name, _)| name.clone()).collect::<Vec<_>>()
        };
        let gigabyte = active(Family::Gigabyte);
        let gainward = active(Family::Gainward);
        for line in include_str!("detectors.txt").lines() {
            let name = line.to_string();
            let lower = name.to_ascii_lowercase();
            if lower.starts_with("gigabyte ") && name != SUPER_IO {
                assert!(gigabyte.contains(&name), "{name}");
            }
            if lower.starts_with("palit ") || lower.starts_with("gainward ") {
                assert!(gainward.contains(&name), "{name}");
            }
        }
        for name in ["NVIDIA GeForce RTX 2060 SUPER", "Nvidia NvAPI Illumination"] {
            assert!(gainward.iter().any(|active| active == name), "{name}");
        }
        assert!(!gainward.iter().any(|name| name.contains("Dell")));
    }

    #[test]
    fn asus_detectors_stay_away_from_the_system_bus_and_laptops() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let config = settings(Some(Family::Asus), address, Conditions::default());
        let detectors = &config["Detectors"]["detectors"];
        for name in [
            "ASUS Aura Motherboard",
            "ASUS Aura Addressable",
            "ASUS TUF GeForce RTX 4090 Gaming OC",
            "Asus ROG Chakram Core",
        ] {
            assert_eq!(detectors[name], true, "{name}");
        }
        let mut blocked = 0;
        for (name, on) in detectors.as_object().unwrap() {
            let lower = name.to_ascii_lowercase();
            if RISKY_ASUS.contains(&lower.as_str()) {
                assert_eq!(*on, false, "{name}");
                blocked += 1;
            } else {
                assert_eq!(*on, lower.starts_with("asus "), "{name}");
            }
        }
        assert_eq!(blocked, RISKY_ASUS.len());
        assert_eq!(detectors["ENE SMBus DRAM"], false);
    }

    #[test]
    fn msi_board_detectors_start_only_on_an_msi_board() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let session = |board| {
            let conditions = Conditions {
                msi_board: msi::Board::new(board),
                ..Conditions::default()
            };
            settings(Some(Family::Msi), address, conditions)["Detectors"]["detectors"].take()
        };
        let card = "MSI GeForce RTX 3080 12GB Gaming Z Trio LHR";
        let old = session((
            "Micro-Star International Co., Ltd.",
            "B450 TOMAHAWK MAX (MS-7C02)",
        ));
        assert_eq!(old["MSI Mystic Light MS_7C02"], true);
        assert_eq!(old["MSI Mystic Light Common"], false);
        assert_eq!(old[card], true);
        // Karta MSI na płycie innej marki nie uruchamia detektorów płyt.
        let other = session(("Gigabyte Technology Co., Ltd.", "X570 UD"));
        assert_eq!(other[card], true);
        for (name, on) in other.as_object().unwrap() {
            assert!(!name.contains("Mystic Light") || on == false, "{name}");
        }
        assert_eq!(old["MSI-RGB"], false);
        assert_eq!(old["ENE SMBus DRAM"], false);
    }

    #[test]
    fn cooler_master_detectors_skip_native_keyboard() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let config = settings(Some(Family::CoolerMaster), address, Conditions::default());
        for (name, on) in config["Detectors"]["detectors"].as_object().unwrap() {
            assert_eq!(
                *on,
                name.starts_with("Cooler Master ")
                    && !matches!(
                        name.as_str(),
                        "Cooler Master MK850"
                            | "Cooler Master CK720"
                            | "Cooler Master CK721"
                            | "Cooler Master SK620 Black"
                            | "Cooler Master SK620 White"
                    ),
                "{name}"
            );
        }
    }

    fn generic_detectors(dedicated: &[Family]) -> serde_json::Value {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let mut config = settings(
            Some(Family::RgbNgine),
            address,
            Conditions {
                dedicated,
                ..Conditions::default()
            },
        );
        config["Detectors"]["detectors"].take()
    }

    #[test]
    fn generic_discovery_inherits_usb_and_system_bus_defaults() {
        assert_eq!(generic_detectors(&[]), serde_json::json!({}));
        assert_eq!(
            generic_detectors(&[Family::RgbNgine]),
            serde_json::json!({})
        );
        let flags = generic_detectors(&[Family::Razer, Family::Gainward]);
        assert_eq!(flags["Razer Basilisk V3"], false);
        assert_eq!(flags[razer_strip::DETECTOR], false);
        assert_eq!(flags["Nvidia NvAPI Illumination"], false);
        for name in [
            "AOC GM500",
            "ENE SMBus DRAM",
            "MSI-RGB",
            "Gigabyte RGB Fusion 2 USB",
            "Gigabyte RGB Fusion 2 SMBus",
        ] {
            assert!(flags.get(name).is_none(), "{name}");
        }
    }

    #[test]
    fn generic_discovery_excludes_the_union_of_active_families_only() {
        let flags = generic_detectors(&DEDICATED);
        let all = flags.as_object().unwrap();
        assert!(all.values().all(|value| *value == false));
        assert_eq!(flags[SUPER_IO], false);
        assert_eq!(flags["MSI Mystic Light Common"], false);
        let mut union = BTreeSet::new();
        for family in DEDICATED {
            let single = generic_detectors(&[family, family]);
            let single = single.as_object().unwrap();
            assert!(!single.is_empty());
            for name in include_str!("detectors.txt").lines() {
                let name = name.replace("\\x20", " ");
                assert_eq!(single.contains_key(&name), enabled(family, &name), "{name}");
            }
            union.extend(single.keys().cloned());
        }
        assert_eq!(union, all.keys().cloned().collect::<BTreeSet<_>>());
    }

    #[test]
    fn native_only_brands_do_not_enter_dedicated_servers() {
        for name in include_str!("detectors.txt").lines() {
            if [
                "corsair ",
                "roccat ",
                "turtle beach ",
                "steelseries ",
                "logitech ",
                "hyperx ",
                "dark project ",
                "genesis ",
                "glorious ",
            ]
            .iter()
            .any(|prefix| name.to_ascii_lowercase().starts_with(prefix))
            {
                assert!(
                    DEDICATED.iter().all(|&family| !enabled(family, name)),
                    "{name}"
                );
            }
        }
        // Same brand, distinct PIDs. Keep the 0532 detector even though
        // the newer 05A3 Leviathan V2 is native.
        assert!(enabled(Family::Razer, "Razer Leviathan V2"));
        for detector in ["Genesis Thor 230", "Glorious Model O Eternal"] {
            assert!(DEDICATED.iter().all(|&family| !enabled(family, detector)));
        }
        let conditions = Conditions::default();
        for model in ["MK850", "CK720", "CK721", "SK620 Black", "SK620 White"] {
            assert!(!conditions.allow(&format!("Cooler Master {model}")));
        }
        assert!(conditions.allow("Cooler Master CK530"));
    }

    #[test]
    fn super_io_detector_needs_one_of_its_two_boards() {
        let gigabyte = "Gigabyte Technology Co., Ltd.";
        assert!(super_io_board((gigabyte, "X570 UD")));
        assert!(super_io_board((gigabyte, "Z390 DESIGNARE-CF")));
        assert!(!super_io_board((gigabyte, "X570 UD-CF")));
        assert!(!super_io_board((gigabyte, "B550 GAMING X V2")));
        assert!(!super_io_board(("ASUSTeK", "X570 UD")));
        assert!(!Conditions::default().allow(SUPER_IO));
        assert!(Conditions::default().allow("Gigabyte RGB Fusion"));
    }

    #[test]
    fn a_session_beside_the_users_server_detects_one_family_without_the_system_bus() {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 16424));
        let active = |family, beside| -> Vec<String> {
            let conditions = Conditions {
                super_io_board: true,
                msi_board: msi::Board::new(("MSI", "B850MPOWER (MS-7E83)")),
                beside,
                ..Conditions::default()
            };
            let config = settings(Some(family), address, conditions);
            let detectors = config["Detectors"]["detectors"].as_object().unwrap();
            let names = detectors.iter().filter(|(_, on)| **on == true);
            names.map(|(name, _)| name.clone()).collect()
        };
        let mut seen = std::collections::HashSet::new();
        for family in DEDICATED {
            for name in active(family, true) {
                let lower = name.to_ascii_lowercase();
                assert!(
                    !lower.contains("dram") && !lower.contains("smbus"),
                    "{name}"
                );
                // Dwie rodziny mogą należeć do dwóch różnych serwerów.
                assert!(seen.insert(name.clone()), "{name}");
            }
        }
        let alone = active(Family::Gigabyte, false);
        let beside = active(Family::Gigabyte, true);
        for name in SYSTEM_BUS.into_iter().chain([SUPER_IO]) {
            assert!(alone.iter().any(|on| on == name), "{name}");
            assert!(!beside.iter().any(|on| on == name), "{name}");
        }
        assert!(beside.iter().any(|on| on == "Gigabyte RGB Fusion 2 USB"));
        assert_eq!(
            active(Family::Gainward, false),
            active(Family::Gainward, true)
        );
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
    #[ignore = "Wymaga paczki przygotowanej przez scripts/openrgb.py. Bez detekcji sprzętu."]
    fn real_server_without_hardware() {
        use super::super::package;
        // Only the test can point at a staging directory. No environment
        // variable can override the runtime choice or the pinned hashes.
        let bundle = std::env::var_os("NGINE_TEST_OPENRGB_DIR").map(std::path::PathBuf::from);
        #[cfg(windows)]
        let private = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let exe = match bundle {
            Some(dir) => {
                package::stage_test_copy(private.path(), &dir.join("OpenRGB.zip")).unwrap()
            }
            None => Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/openrgb-package/OpenRGB Windows 64-bit/OpenRGB.exe")
                .canonicalize()
                .unwrap(),
        };
        #[cfg(windows)]
        assert!(package::verified(exe.parent().unwrap()));
        #[cfg(target_os = "linux")]
        let exe = match bundle {
            Some(dir) => {
                let root = dir.join("OpenRGB");
                assert!(package::verified(&root));
                root.join("bin/OpenRGB")
            }
            None => package::executable().unwrap(),
        };
        let (endpoint, server) = start(&exe, None, false, &[]).unwrap();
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
