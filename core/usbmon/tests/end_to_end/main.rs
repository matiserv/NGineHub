//! Cały pomocnik na prawdziwym jądrze, ale bez sprzętu: urządzenia udaje
//! `vhci-hcd`. Uruchamia go wyłącznie człowiek, jako root, na komputerze albo
//! maszynie do testów. Polecenia są w `docs/linux.md`.
//!
//! Dowodzi, że ABI, filtr, oddanie uprawnień, moduł i sprzątanie działają
//! z jądrem, na którym test ruszył. Nie dowodzi niczego o prawdziwym
//! kontrolerze USB ani o oknie polkit.
#![cfg(target_os = "linux")]

use std::ffi::c_int;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use ngine_usbmon::abi::Packet;
use ngine_usbmon::device::{DEVICES, Device, port_of_hidraw};
use ngine_usbmon::environment::{HELPER, Kernel, POLICY, Roots, Trust};
use ngine_usbmon::helper::{Order, code};
use ngine_usbmon::reports::Inputs;

mod virtual_usb;
use virtual_usb::{
    KEY, KEYBOARD, MIXED, MOUSE, MOVEMENT, SERIAL, Shape, VENDOR, Virtual, answer, bus, wait_for,
};

const MODEL: (u16, u16) = (0x1209, 0x0001);
const OTHER: (u16, u16) = (0x1209, 0x0002);
const NOBODY: &str = "65534\t65534\t65534\t65534";

fn module_loaded(name: &str) -> bool {
    Path::new("/sys/module").join(name).exists()
}

fn modprobe(arguments: &[&str]) {
    let status = Command::new("/usr/sbin/modprobe").args(arguments).status();
    assert!(status.unwrap().success(), "{arguments:?}");
}

/// Kopia pomocnika w katalogu administratora, w takim samym układzie jak po
/// instalacji. Reguły własności sprawdza prawdziwy kod.
struct Installed(tempfile::TempDir);

impl Installed {
    fn new(helper: &Path) -> Self {
        let root = tempfile::Builder::new()
            .prefix("nginehub-e2e-")
            .tempdir_in("/run")
            .unwrap();
        let installed = Self(root);
        for (path, mode) in [(HELPER, 0o755), (POLICY, 0o644)] {
            let path = installed.at(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            match mode {
                0o755 => fs::copy(helper, &path).map(|_| ()).unwrap(),
                _ => fs::write(&path, "").unwrap(),
            }
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        }
        installed
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.path().join(&path[1..])
    }

    fn command(&self, device: &Device, load: bool) -> Command {
        let mut command = Command::new(self.at(HELPER));
        command
            .args(Order::new(device, load).arguments())
            .env_clear()
            .env("PKEXEC_UID", "1000");
        command
    }

    fn start(&self, device: &Device, load: bool) -> Recording {
        let mut child = self
            .command(device, load)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let control = child.stdin.take();
        let mut output = child.stdout.take().unwrap();
        let mut header = [0; 24];
        if output.read_exact(&mut header).is_err() {
            let mut text = String::new();
            child
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            panic!("{:?} {text}", child.wait());
        }
        assert_eq!(header[20..], 220u32.to_ne_bytes());
        Recording {
            child,
            control,
            output,
        }
    }
}

struct Recording {
    child: Child,
    control: Option<ChildStdin>,
    output: ChildStdout,
}

struct Result {
    code: Option<i32>,
    events: Vec<(Packet, Vec<u8>)>,
    raw: Vec<u8>,
    lost: u64,
    /// Od zamknięcia wejścia do końca procesu.
    took: Duration,
}

impl Recording {
    /// Proces, który czyta. Gdy pomocnik załadował moduł, to jego potomek.
    fn reader(&self) -> u32 {
        let id = self.child.id();
        let children = fs::read_to_string(format!("/proc/{id}/task/{id}/children")).unwrap();
        children.trim().parse().unwrap_or(id)
    }

    fn stop(mut self) -> Result {
        let start = Instant::now();
        drop(self.control.take());
        self.finish(start)
    }

    /// Czeka, aż skończy sam.
    fn finish(mut self, start: Instant) -> Result {
        let mut raw = Vec::new();
        self.output.read_to_end(&mut raw).unwrap();
        let status = self.child.wait().unwrap();
        let took = start.elapsed();
        let lines = BufReader::new(self.child.stderr.take().unwrap()).lines();
        let last = lines.map_while(std::result::Result::ok).last();
        let lost = last.and_then(|line| line.strip_prefix("lost ")?.parse().ok());
        Result {
            code: status.code(),
            events: read(&raw),
            raw,
            lost: lost.unwrap_or_default(),
            took,
        }
    }
}

fn read(mut data: &[u8]) -> Vec<(Packet, Vec<u8>)> {
    let mut found = Vec::new();
    while !data.is_empty() {
        let size = |at: usize| u32::from_ne_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let (kept, whole) = (size(8), size(12));
        assert!(kept >= 64 && whole >= kept);
        let packet = Packet::from_bytes(data[16..80].try_into().unwrap());
        assert_eq!(kept, 64 + packet.captured as usize);
        found.push((packet, data[80..16 + kept].to_vec()));
        data = &data[16 + kept..];
    }
    found
}

fn signal(id: u32, signal: c_int) {
    // SAFETY: numer należy do procesu, który uruchomił ten test.
    assert_eq!(unsafe { libc::kill(id as libc::pid_t, signal) }, 0);
}

fn open(device: &Virtual) -> Device {
    let port = device.port();
    // `usbhid` ładuje udev, a sterownik zgłasza się po chwili.
    for interface in [KEYBOARD, MOUSE, VENDOR, MIXED] {
        let node = device.hidraw(interface);
        let name = node.file_name().unwrap().to_str().unwrap();
        let class = Path::new("/sys/class/hidraw");
        assert_eq!(port_of_hidraw(class, name), Some(port.clone()));
    }
    Device::open(Path::new(DEVICES), &port).unwrap()
}

/// Program, który rozmawia z urządzeniem przez `hidraw`, np. OpenRGB. Otwarty
/// uchwyt sprawia, że jądro odpytuje endpointy wejściowe.
struct Vendor(Vec<File>);

impl Vendor {
    fn new(device: &Virtual) -> Self {
        let open = |interface| {
            let mut options = File::options();
            options.read(true).write(true);
            options.open(device.hidraw(interface)).unwrap()
        };
        Self([KEYBOARD, MOUSE, VENDOR, MIXED].map(open).into())
    }

    fn node(&self, interface: u8) -> &File {
        &self.0[usize::from(interface)]
    }

    /// Pytanie i odpowiedź kanałem producenta.
    fn ask(&self, mark: u8) {
        let mut node = self.node(VENDOR);
        let mut report = [mark; 33];
        report[0] = 0;
        node.write_all(&report).unwrap();
        let mut reply = [0; 64];
        assert_eq!(node.read(&mut reply).unwrap(), 32);
        assert_eq!(reply[..32], answer(&[mark; 32]));
    }

    /// To samo kanałem, który dzieli endpoint z klawiaturą.
    fn ask_shared(&self, mark: u8) {
        let mut node = self.node(MIXED);
        let command = [0x10, mark, 1, 2, 3, 4, 5];
        node.write_all(&command).unwrap();
        let mut reply = [0; 64];
        while node.read(&mut reply).unwrap() != 7 {}
        assert_eq!(reply[..7], answer(&command));
    }

    /// `HIDIOCGFEATURE`
    fn feature(&self) {
        let mut report = [0; 91];
        let request = 3u32 << 30 | (report.len() as u32) << 16 | u32::from(b'H') << 8 | 7;
        // SAFETY: jądro zapisuje najwyżej tyle bajtów, ile podaje numer.
        let length = unsafe {
            libc::ioctl(
                self.node(MOUSE).as_raw_fd(),
                request as _,
                report.as_mut_ptr(),
            )
        };
        assert!(length > 0, "{}", std::io::Error::last_os_error());
    }
}

/// Odczyt numeru seryjnego, jaki robi wiele programów (`libusb`).
fn read_serial(device: &Device) {
    #[repr(C)]
    struct Transfer {
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
        timeout: u32,
        data: *mut u8,
    }
    let path = format!("/dev/bus/usb/{:03}/{:03}", device.bus, device.address);
    let file = File::options().read(true).write(true).open(path).unwrap();
    let mut data = [0; 128];
    let mut transfer = Transfer {
        kind: 0x80,
        request: 6,
        value: 0x0303,
        index: 0x0409,
        length: data.len() as u16,
        timeout: 1000,
        data: data.as_mut_ptr(),
    };
    let request = 3u32 << 30 | (size_of::<Transfer>() as u32) << 16 | u32::from(b'U') << 8;
    // SAFETY: `USBDEVFS_CONTROL` zapisuje najwyżej `length` bajtów do `data`.
    let length = unsafe { libc::ioctl(file.as_raw_fd(), request as _, &raw mut transfer) };
    assert_eq!(length as usize, 2 + 2 * SERIAL.len());
}

fn contains(data: &[u8], part: &[u8]) -> bool {
    data.windows(part.len()).any(|window| window == part)
}

fn status(id: u32, field: &str) -> String {
    let text = fs::read_to_string(format!("/proc/{id}/status")).unwrap();
    let line = text.lines().find_map(|line| line.strip_prefix(field));
    line.unwrap().trim().to_owned()
}

/// Uprawnienia są już oddane, a otwarte są tylko potoki, usbmon i sysfs.
fn check_privileges(recording: &Recording, supervised: bool) {
    let (parent, reader) = (recording.child.id(), recording.reader());
    assert_eq!(parent != reader, supervised);
    for field in ["Uid:", "Gid:"] {
        assert_eq!(status(reader, field), NOBODY);
    }
    assert_eq!(status(reader, "Groups:"), "");
    for field in ["CapInh:", "CapPrm:", "CapEff:", "CapAmb:"] {
        assert_eq!(status(reader, field), "0000000000000000");
    }
    assert_eq!(status(reader, "NoNewPrivs:"), "1");
    let files: Vec<_> = fs::read_dir(format!("/proc/{reader}/fd"))
        .unwrap()
        .map(|entry| fs::read_link(entry.unwrap().path()).unwrap())
        .map(|path| path.to_str().unwrap().to_owned())
        .collect();
    let known = |path: &String| {
        path.starts_with("pipe:")
            || *path == format!("/dev/usbmon{}", bus())
            || path.starts_with("/sys/devices/platform/vhci_hcd.0/")
    };
    assert!(files.iter().all(known), "{files:?}");
    if supervised {
        let left = fs::read_dir(format!("/proc/{parent}/fd")).unwrap().count();
        assert_eq!(left, 0);
    }
}

/// Rozmowa dwóch bliźniaków i obcego urządzenia, a nagrywany jest jeden.
fn conversation(installed: &Installed, main: &Virtual, twin: &Virtual, other: &Virtual) -> Vec<u8> {
    let device = open(main);
    let (second, third) = (open(twin), open(other));
    assert_eq!(device.model, second.model);
    assert_ne!(device.address, second.address);
    let inputs = |number| device.interface(number).unwrap().inputs();
    assert_eq!(inputs(KEYBOARD), Inputs::LengthOnly);
    assert_eq!(inputs(MOUSE), Inputs::LengthOnly);
    assert_eq!(inputs(VENDOR), Inputs::Single(32));
    assert_eq!(inputs(MIXED), Inputs::Numbered(vec![(0x10, 7)]));

    let programs = [main, twin, other].map(Vendor::new);
    let was_loaded = module_loaded("usbmon");
    let recording = installed.start(&device, true);
    check_privileges(&recording, !was_loaded);
    for (index, program) in programs.iter().enumerate() {
        let mark = 0xa0 + index as u8;
        program.ask(mark);
        program.ask_shared(mark);
        program.feature();
    }
    read_serial(&device);
    for device in [main, twin, other] {
        device.send(0x81, &KEY);
        device.send(0x82, &MOVEMENT);
    }
    std::thread::sleep(Duration::from_millis(200));
    let result = recording.stop();
    assert_eq!((result.code, result.lost), (Some(code::DONE), 0));
    // Moduł był potrzebny tylko na czas nagrania.
    assert_eq!(module_loaded("usbmon"), was_loaded);

    // Opisy z sysfs: urządzenie, konfiguracja i cztery opisy raportów.
    let (opening, events) = result.events.split_at(12);
    let kinds: Vec<_> = opening.iter().map(|(packet, _)| packet.setup[3]).collect();
    assert_eq!(kinds, [1, 0, 2, 0, 0x22, 0, 0x22, 0, 0x22, 0, 0x22, 0]);
    assert_eq!(opening[1].1[8..12], [0x09, 0x12, 0x01, 0x00]);
    let time = |(packet, _): &(Packet, Vec<u8>)| (packet.seconds, packet.micros);
    assert!(events.iter().all(|event| time(event) >= time(&opening[0])));
    let own = |packet: &Packet| (packet.bus, packet.address) == (device.bus, device.address);
    assert!(events.iter().all(|(packet, _)| own(packet)));
    assert_ne!(device.address, third.address);
    let find = |kind, endpoint, data: &[u8]| {
        events.iter().position(|(packet, kept)| {
            (packet.kind, packet.endpoint) == (kind, endpoint) && kept == data
        })
    };
    // Polecenie i odpowiedź, w tej kolejności, każde ze swoim zakończeniem.
    let asked = find(b'S', 0x04, &[0xa0; 32]).expect("polecenie");
    let answered = find(b'C', 0x83, &answer(&[0xa0; 32])).expect("odpowiedź");
    assert!(asked < answered);
    let confirmed = events
        .iter()
        .position(|(packet, _)| packet.kind == b'C' && packet.id == events[asked].0.id);
    assert_eq!(events[confirmed.unwrap()].0.endpoint, 0x04);
    // Klawisz między poleceniem a odpowiedzią: widać długość i nic więcej.
    let command = [0x10, 0xa0, 1, 2, 3, 4, 5];
    let shared = find(b'S', 0x00, &command).expect("polecenie wspólnym kanałem");
    assert_eq!(events[shared].0.setup, [0x21, 9, 0x10, 2, MIXED, 0, 7, 0]);
    let end = find(b'C', 0x85, &answer(&command)).expect("odpowiedź wspólnym kanałem");
    let between = events[shared..end]
        .iter()
        .find(|(packet, _)| (packet.kind, packet.endpoint) == (b'C', 0x85));
    let (key, kept) = between.expect("klawisz między poleceniem a odpowiedzią");
    assert_eq!((key.length, kept.len()), (8, 0));
    // Raport ustawień myszy rozruchowej, bo to odpowiedź na pytanie.
    let feature: Vec<u8> = (0..90).map(|n| n ^ 0x55).collect();
    assert!(find(b'C', 0x80, &feature).is_some());
    // Klawiatura i mysz: same długości.
    for (endpoint, length) in [(0x81, 8), (0x82, 5)] {
        let mut typed = events
            .iter()
            .filter(|(packet, _)| (packet.kind, packet.endpoint) == (b'C', endpoint));
        let (packet, kept) = typed.next().expect("ruch");
        assert_eq!((packet.length, kept.len()), (length, 0));
    }
    let serial: Vec<u8> = SERIAL.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let asked = events
        .iter()
        .any(|(packet, _)| packet.setup[..4] == [0x80, 6, 3, 3]);
    assert!(asked && !contains(&result.raw, &serial));
    assert!(!contains(&result.raw, &MOVEMENT[1..]));
    for mark in [0xa1u8, 0xa2] {
        assert!(!contains(&result.raw, &[mark; 8]) && !contains(&result.raw, &[!mark; 8]));
    }
    println!(
        "rozmowa: {} zdarzeń, koniec po {:?}",
        events.len(),
        result.took
    );
    result.raw
}

fn cancelling(installed: &Installed, main: &Virtual) {
    let device = open(main);
    let mut slowest = Duration::ZERO;
    for _ in 0..10 {
        let recording = installed.start(&device, false);
        check_privileges(&recording, false);
        std::thread::sleep(Duration::from_millis(120));
        let result = recording.stop();
        assert_eq!(result.code, Some(code::DONE));
        slowest = slowest.max(result.took);
    }
    assert!(slowest < Duration::from_millis(100), "{slowest:?}");
    assert!(module_loaded("usbmon"));
    println!("anulowanie na cichej magistrali: najwolniej {slowest:?}");
}

fn flooding(installed: &Installed, main: &Virtual) {
    let device = open(main);
    let _program = Vendor::new(main);
    let cpu = |id: u32| {
        let text = fs::read_to_string(format!("/proc/{id}/stat")).unwrap();
        let fields: Vec<_> = text.rsplit(')').next().unwrap().split(' ').collect();
        let ticks = |at: usize| fields[at].parse::<u64>().unwrap();
        // Setne części sekundy w programie i w jądrze.
        ticks(12) + ticks(13)
    };
    let drain = |mut output: ChildStdout| {
        std::thread::spawn(move || {
            let mut data = Vec::new();
            output.read_to_end(&mut data).unwrap();
            data
        })
    };
    let run = |pause: bool| {
        let mut recording = installed.start(&device, false);
        let id = recording.reader();
        let reader = drain(recording.child.stdout.take().unwrap_or(recording.output));
        let sent = main.sent();
        main.flood(Some(0x83));
        if pause {
            signal(id, libc::SIGSTOP);
            std::thread::sleep(Duration::from_secs(4));
            signal(id, libc::SIGCONT);
        }
        std::thread::sleep(Duration::from_secs(2));
        main.flood(None);
        std::thread::sleep(Duration::from_millis(300));
        let sent = main.sent() - sent;
        let used = cpu(id);
        drop(recording.control.take());
        let raw = reader.join().unwrap();
        let mut errors = String::new();
        let mut status = recording.child.stderr.take().unwrap();
        status.read_to_string(&mut errors).unwrap();
        assert_eq!(recording.child.wait().unwrap().code(), Some(code::DONE));
        let last = errors.lines().last().unwrap();
        let lost: u64 = last.strip_prefix("lost ").unwrap().parse().unwrap();
        let replies = read(&raw)
            .iter()
            .filter(|(packet, data)| packet.kind == b'C' && data.len() == 32)
            .count() as u64;
        (sent, replies, lost, used)
    };
    let (sent, replies, lost, used) = run(false);
    assert!(sent > 1000);
    assert_eq!((replies, lost), (sent, 0));
    println!("zalew: {sent} raportów w 2 s, zgubionych {lost}, procesor {used}0 ms");
    // Zatrzymany czytelnik: bufor jądra się przepełnia.
    let (sent, replies, lost, _) = run(true);
    assert!(lost > 0 && replies < sent, "{sent} {replies} {lost}");
    // Każdy raport to dwa zdarzenia. Licznik obejmuje oba i całą magistralę.
    assert!(replies * 2 + lost >= sent * 2, "{sent} {replies} {lost}");
    println!(
        "zatrzymany czytelnik: {sent} raportów, {replies} zapisanych, {lost} zdarzeń zgubionych"
    );
}

fn unplugging(installed: &Installed, main: Virtual) {
    let device = open(&main);
    let recording = installed.start(&device, false);
    let program = Vendor::new(&main);
    program.ask(0xb0);
    std::thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    drop(main);
    let result = recording.finish(start);
    assert_eq!(result.code, Some(code::GONE));
    assert!(contains(&result.raw, &[!0xb0; 28]));
    println!(
        "odłączenie zauważone i nagranie skończone po {:?}",
        result.took
    );
}

/// Następca dostaje to samo gniazdo, adres i model, a pomocnik w tym czasie
/// śpi i nie może zauważyć zmiany na bieżąco.
fn address_reuse(installed: &Installed) {
    let first = Virtual::plug(0, MODEL, Shape::Composite);
    let device = open(&first);
    // Jądro rozdaje adresy po kolei. Zużywamy pozostałe, żeby następny wolny
    // był znowu ten.
    let mut last = 0;
    while last != device.address - 1 {
        let spare = Virtual::plug(3, OTHER, Shape::Empty);
        let path = Path::new(DEVICES).join(spare.port()).join("devnum");
        last = wait_for("adres", || {
            fs::read_to_string(&path).ok()?.trim().parse().ok()
        });
        if last == 127 && device.address == 1 {
            break;
        }
    }
    let recording = installed.start(&device, false);
    let program = Vendor::new(&first);
    program.ask(0xc0);
    std::thread::sleep(Duration::from_millis(100));
    signal(recording.reader(), libc::SIGSTOP);
    drop(program);
    drop(first);
    let next = Virtual::plug(0, MODEL, Shape::Composite);
    let successor = open(&next);
    assert_eq!(Order::new(&successor, false), Order::new(&device, false));
    Vendor::new(&next).ask(0xd0);
    let start = Instant::now();
    signal(recording.reader(), libc::SIGCONT);
    let result = recording.finish(start);
    assert_eq!(result.code, Some(code::GONE));
    assert!(contains(&result.raw, &[!0xc0; 28]));
    assert!(!contains(&result.raw, &[0xd0; 32]) && !contains(&result.raw, &[!0xd0; 28]));
    println!("następca pod adresem {} nie został nagrany", device.address);
}

/// Program okienkowy ginie bez pożegnania, a moduł załadował pomocnik.
fn application_crash(installed: &Installed, main: &Virtual) {
    let device = open(main);
    let mut application = Command::new("/bin/sh");
    // Powłoka trzyma drugi koniec wejścia pomocnika, jak robi to NGineHub.
    let script = r#"mkfifo "$1/input"; "$@" 2>&1 <"$1/input" & exec 9>"$1/input"; wait"#;
    let script = script.replace(r#""$@""#, r#""$2" "$3" "$4" "$5" "$6" "$7""#);
    let command = installed.command(&device, true);
    let mut child = application
        .args(["-c", &script, "sh"])
        .arg(installed.0.path())
        .arg(command.get_program())
        .args(command.get_args())
        .env("PKEXEC_UID", "1000")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = child.stdout.take().unwrap();
    output.read_exact(&mut [0; 24]).unwrap();
    assert!(module_loaded("usbmon"));
    let start = Instant::now();
    child.kill().unwrap();
    child.wait().unwrap();
    output.read_to_end(&mut Vec::new()).unwrap();
    wait_for("zwolnienie modułu", || {
        (!module_loaded("usbmon")).then_some(())
    });
    println!(
        "po śmierci programu wszystko znikło w {:?}",
        start.elapsed()
    );
}

/// Root i `PKEXEC_UID` to za mało. Każde złe zlecenie kończy się, zanim
/// cokolwiek zostanie otwarte albo załadowane.
fn refusals(installed: &Installed, main: &Virtual) {
    let device = open(main);
    let was_loaded = module_loaded("usbmon");
    let good = Order::new(&device, false);
    let run = |arguments: &[String], uid: bool, output: Stdio| {
        let mut command = Command::new(installed.at(HELPER));
        command.args(arguments).env_clear();
        if uid {
            command.env("PKEXEC_UID", "1000");
        }
        command.stdin(Stdio::piped()).stdout(output);
        let result = command.stderr(Stdio::piped()).spawn().unwrap();
        let result = result.wait_with_output().unwrap();
        assert!(result.stdout.is_empty());
        result.status.code().unwrap()
    };
    let mut wrong = good.arguments();
    wrong[1] = "../../etc".into();
    assert_eq!(run(&wrong, true, Stdio::piped()), code::ARGUMENTS);
    assert_eq!(run(&wrong[..2], true, Stdio::piped()), code::ARGUMENTS);
    let other = Order {
        address: device.address + 50,
        ..good.clone()
    };
    assert_eq!(run(&other.arguments(), true, Stdio::piped()), code::GONE);
    let good = good.arguments();
    assert_eq!(run(&good, false, Stdio::piped()), code::REFUSED);
    let file = File::create(installed.0.path().join("file")).unwrap();
    assert_eq!(run(&good, true, file.into()), code::REFUSED);
    if !was_loaded {
        assert_eq!(run(&good, true, Stdio::piped()), code::MODULE);
    }
    assert_eq!(module_loaded("usbmon"), was_loaded);
}

/// Dwa bliźniaki i trzecie urządzenie rozmawiają, dopóki nie minie czas.
/// W tym czasie nagrywa je drugi program, np. test pakietu `ngine-core`.
#[test]
#[ignore = "NGINE_USBMON_SERVE=20: trzyma wirtualne urządzenia przez 20 sekund"]
fn virtual_devices_for_another_program() {
    let Ok(seconds) = std::env::var("NGINE_USBMON_SERVE") else {
        return;
    };
    let models = [MODEL, MODEL, OTHER];
    let devices: Vec<_> = (0..)
        .zip(models)
        .map(|(index, model)| Virtual::plug(index, model, Shape::Composite))
        .collect();
    let programs: Vec<_> = devices.iter().map(Vendor::new).collect();
    let until = Instant::now() + Duration::from_secs(seconds.parse().unwrap());
    println!("gotowe");
    while Instant::now() < until {
        for program in &programs {
            program.ask(0x42);
            program.ask_shared(0x43);
            program.feature();
        }
        devices.iter().for_each(|device| device.send(0x81, &KEY));
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn ownership(installed: &Installed) {
    let roots = Roots {
        root: installed.0.path().into(),
        release: "test".into(),
        owner: 0,
    };
    assert_eq!(roots.helper(), Trust::Good);
    let helper = installed.at(HELPER);
    let set = |mode| fs::set_permissions(&helper, fs::Permissions::from_mode(mode)).unwrap();
    set(0o775);
    assert_eq!(roots.helper(), Trust::Doubtful);
    set(0o755);
    std::os::unix::fs::chown(&helper, Some(1000), None).unwrap();
    assert_eq!(roots.helper(), Trust::Doubtful);
    std::os::unix::fs::chown(&helper, Some(0), None).unwrap();
    assert_eq!(roots.helper(), Trust::Good);
}

#[test]
#[ignore = "Wymaga roota i modułu vhci-hcd, a na czas testu ładuje usbmon"]
fn the_whole_helper_on_a_real_kernel_with_virtual_devices() {
    let helper = std::env::var_os("NGINE_USBMON_HELPER")
        .map(PathBuf::from)
        .expect("NGINE_USBMON_HELPER: ścieżka programu nginehub-usbmon");
    assert!(module_loaded("vhci_hcd"), "najpierw: modprobe vhci-hcd");
    let installed = Installed::new(&helper);
    ownership(&installed);
    let was_loaded = module_loaded("usbmon");
    let system = Roots::system();
    let expected = if was_loaded {
        Kernel::Loaded
    } else {
        Kernel::Unloaded
    };
    assert_eq!(system.kernel(), expected);

    let main = Virtual::plug(0, MODEL, Shape::Composite);
    let twin = Virtual::plug(1, MODEL, Shape::Composite);
    let other = Virtual::plug(2, OTHER, Shape::Composite);
    refusals(&installed, &main);
    let stream = conversation(&installed, &main, &twin, &other);
    if let Some(path) = std::env::var_os("NGINE_USBMON_SAVE") {
        // Wyłącznie zmyślone dane wirtualnego urządzenia, do porównań
        // z parserem nagrań.
        let data = [&ngine_usbmon::file_header()[..], &stream].concat();
        fs::write(path, data).unwrap();
    }
    if !was_loaded {
        application_crash(&installed, &main);
    }

    modprobe(&["usbmon"]);
    assert_eq!(system.kernel(), Kernel::Loaded);
    let node = fs::metadata(format!("/dev/usbmon{}", bus())).unwrap();
    assert_eq!(node.permissions().mode() & 0o777, 0o600);
    cancelling(&installed, &main);
    flooding(&installed, &main);
    unplugging(&installed, main);
    drop((twin, other));
    address_reuse(&installed);
    if !was_loaded {
        modprobe(&["-r", "usbmon"]);
        assert!(!module_loaded("usbmon"));
    }
}
