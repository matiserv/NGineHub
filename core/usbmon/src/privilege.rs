//! Część z uprawnieniami. Kolejność jest istotna: sprawdź wszystko, załaduj
//! moduł, otwórz jeden plik, oddaj uprawnienia, dopiero potem czytaj.

use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ngine_usbmon::device::{DEVICES, Device};
use ngine_usbmon::helper::{LIMITS, Order, Streams, code, stream};
use ngine_usbmon::{Recorder, Usbmon};

/// Konto bez żadnych praw, takie samo w każdej dystrybucji. Nie konto
/// użytkownika, bo jego programy mogłyby wtedy sięgać do tego procesu.
const NOBODY: libc::uid_t = 65534;
const MODULE: &CStr = c"usbmon";
/// Istnieje, gdy usbmon działa, także wbudowany w jądro.
const CLASS: &str = "/sys/class/usbmon";

type Refusal = (i32, &'static str);

pub fn run() -> i32 {
    match prepare() {
        Ok(code) => code,
        Err((code, reason)) => {
            eprintln!("nginehub-usbmon: {reason}");
            code
        }
    }
}

fn prepare() -> Result<i32, Refusal> {
    let caller = std::env::var("PKEXEC_UID").ok();
    isolate();
    // SAFETY: obie funkcje nie mają warunków.
    let root = unsafe { libc::getuid() == 0 && libc::geteuid() == 0 };
    let caller = caller.and_then(|uid| uid.parse::<libc::uid_t>().ok());
    if !root || caller.is_none() {
        return Err((code::REFUSED, "run it through pkexec"));
    }
    let streams = streams().ok_or((code::REFUSED, "standard streams must be pipes"))?;
    let order = Order::parse(std::env::args_os().skip(1)).ok_or((
        code::ARGUMENTS,
        "expected: record|load PORT BUS ADDRESS VID:PID:REV",
    ))?;
    let device = Device::open(Path::new(DEVICES), &order.port)
        .ok()
        .filter(|device| order.matches(device))
        .ok_or((code::GONE, "the device is not there"))?;
    if Path::new(CLASS).exists() {
        return record(device, streams, None);
    }
    if !order.load || !load() {
        return Err((code::MODULE, "the usbmon module is not loaded"));
    }
    supervise(device, streams)
}

/// Nic odziedziczonego po wywołującym nie ma wpływu na dalsze kroki.
fn isolate() {
    let none = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: proces ma jeden wątek, więc nikt nie czyta teraz środowiska ani
    // nie używa zamykanych deskryptorów. Wskaźniki są poprawne.
    unsafe {
        libc::clearenv();
        libc::umask(0o077);
        libc::chdir(c"/".as_ptr());
        libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32);
        // Bez zrzutu pamięci i bez podglądu przez inne procesy.
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        // `pkexec` prosi o sygnał po śmierci wątku, który go uruchomił. Zabiłby
        // nas, zanim zwolnimy moduł. O końcu mówi zamknięte wejście.
        libc::prctl(libc::PR_SET_PDEATHSIG, 0, 0, 0, 0);
    }
}

/// Potoki od NGineHub. Zwykły plik odrzucamy, więc nagrania nie da się w ten
/// sposób zapisać na dysku.
fn streams() -> Option<Streams> {
    let take = |fd| {
        // SAFETY: kopia jest nowym deskryptorem z jednym właścicielem.
        let file = unsafe {
            let copy = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3);
            if copy < 0 {
                return None;
            }
            File::from(OwnedFd::from_raw_fd(copy))
        };
        let kind = file.metadata().ok()?.file_type();
        (kind.is_fifo() || kind.is_socket()).then_some(file)
    };
    Some(Streams {
        control: take(0)?,
        output: take(1)?,
        status: take(2)?,
    })
}

/// Ładuje moduł, który jest częścią jądra tej dystrybucji. `modprobe` szuka go
/// tylko w `/lib/modules`, a opcja `-b` szanuje zakaz ustawiony przez
/// administratora.
fn load() -> bool {
    let program = ["/usr/sbin/modprobe", "/sbin/modprobe", "/usr/bin/modprobe"]
        .into_iter()
        .find(|path| Path::new(path).exists());
    let Some(program) = program else {
        return false;
    };
    let result = Command::new(program)
        .args(["-b", "--", "usbmon"])
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    result.is_ok_and(|status| status.success()) && Path::new(CLASS).exists()
}

/// Załadowaliśmy moduł, więc po nagraniu go zwalniamy. Zostaje do tego osobny
/// proces, bo nagrywający nie ma już uprawnień.
fn supervise(device: Device, streams: Streams) -> Result<i32, Refusal> {
    // SAFETY: proces ma jeden wątek, więc potomek dostaje spójną kopię.
    let child = unsafe { libc::fork() };
    if child == 0 {
        // SAFETY: funkcja nie ma warunków.
        let family = unsafe { libc::getppid() };
        return record(device, streams, Some(family));
    }
    drop((device, streams));
    let mut status = 0;
    // SAFETY: zamykamy kopie potoków, żeby druga strona zobaczyła koniec
    // potomka. Czekamy na własnego potomka, a nazwa modułu jest stała.
    unsafe {
        libc::syscall(libc::SYS_close_range, 0u32, u32::MAX, 0u32);
        libc::signal(libc::SIGTERM, libc::SIG_IGN);
        libc::signal(libc::SIGINT, libc::SIG_IGN);
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        if child > 0 {
            while libc::waitpid(child, &mut status, 0) < 0
                && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
            {}
        }
        // Bez wymuszania: gdy z modułu korzysta ktoś jeszcze, zostaje.
        libc::syscall(libc::SYS_delete_module, MODULE.as_ptr(), libc::O_NONBLOCK);
    }
    let ended = child > 0 && libc::WIFEXITED(status);
    Ok(if ended {
        libc::WEXITSTATUS(status)
    } else {
        code::FAILED
    })
}

/// `family`: proces, bez którego nie wolno działać dalej.
fn record(device: Device, streams: Streams, family: Option<libc::pid_t>) -> Result<i32, Refusal> {
    let source = open(device.bus).map_err(|_| (code::OPEN, "cannot open the usbmon device"))?;
    drop_privileges(family).map_err(|_| (code::FAILED, "cannot drop privileges"))?;
    // Od otwarcia katalogu urządzenia minęło trochę czasu.
    if !device.is_here() {
        return Err((code::GONE, "the device is not there"));
    }
    let (end, _) = stream(&mut Recorder::new(source, device), &streams, &LIMITS);
    Ok(end.code())
}

/// Pliki tworzy jądro od razu po załadowaniu modułu. Chwila zapasu jest dla
/// systemów, w których robi to udev.
fn open(bus: u16) -> io::Result<Usbmon> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        match Usbmon::open(Path::new("/dev"), Path::new(CLASS), bus) {
            Err(error) if error.kind() == io::ErrorKind::NotFound && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

fn drop_privileges(family: Option<libc::pid_t>) -> io::Result<()> {
    let check = |result: libc::c_int| match result {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    };
    let limit = |kind, value| {
        let limit = libc::rlimit {
            rlim_cur: value,
            rlim_max: value,
        };
        // SAFETY: struktura żyje do końca wywołania.
        check(unsafe { libc::setrlimit(kind, &limit) })
    };
    // Zero bajtów w zwykłych plikach, zero nowych procesów, mało deskryptorów.
    limit(libc::RLIMIT_FSIZE, 0)?;
    limit(libc::RLIMIT_NPROC, 0)?;
    limit(libc::RLIMIT_NOFILE, 32)?;
    limit(libc::RLIMIT_DATA, 64 << 20)?;
    // SAFETY: zmieniamy tylko tożsamość własnego procesu, w kolejności od grup
    // do użytkownika. Każdy wynik jest sprawdzony.
    unsafe {
        check(libc::setgroups(0, std::ptr::null()))?;
        check(libc::setresgid(NOBODY, NOBODY, NOBODY))?;
        check(libc::setresuid(NOBODY, NOBODY, NOBODY))?;
        check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0))?;
        check(libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0))?;
        // Zmiana konta kasuje to ustawienie, więc dopiero teraz.
        if let Some(family) = family {
            check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0))?;
            if libc::getppid() != family {
                return Err(io::ErrorKind::NotConnected.into());
            }
        }
        let mut ids = MaybeUninit::<[libc::uid_t; 3]>::zeroed().assume_init();
        let [real, effective, saved] = &mut ids;
        check(libc::getresuid(real, effective, saved))?;
        // Powrót musi być niemożliwy, a nie tylko nieplanowany.
        if ids != [NOBODY; 3] || libc::setresuid(0, 0, 0) == 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}
