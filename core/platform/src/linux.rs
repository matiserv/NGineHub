//! Lokalizacja danych XDG i komunikacja między uruchomieniami tego samego użytkownika.
use super::{Action, Capabilities, absolute};
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::{
    fs::{DirBuilderExt, MetadataExt},
    net::UnixDatagram,
};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

pub const CAPABILITIES: Capabilities = Capabilities {
    tray: false,
    bundled_openrgb: true,
    key_events: false,
    game_events: false,
    sound_capture: false,
    screen_capture: false,
};

/// Milisekundy od uruchomienia systemu, wspólne dla wszystkich procesów.
pub fn uptime() -> u64 {
    use rustix::time::{ClockId, clock_gettime};
    let now = clock_gettime(ClockId::Boottime);
    now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000
}

fn home() -> io::Result<PathBuf> {
    absolute("HOME").ok_or(ErrorKind::NotFound.into())
}

pub fn config_home() -> io::Result<PathBuf> {
    absolute("XDG_CONFIG_HOME").map_or_else(|| Ok(home()?.join(".config")), Ok)
}

pub fn data_dir() -> io::Result<PathBuf> {
    let base = match absolute("XDG_DATA_HOME") {
        Some(dir) => dir,
        None => home()?.join(".local/share"),
    };
    Ok(base.join("nginehub"))
}

fn private_dir(path: PathBuf) -> io::Result<PathBuf> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path)?;
    let info = path.symlink_metadata()?;
    if !info.is_dir()
        || info.uid() != rustix::process::geteuid().as_raw()
        || info.mode() & 0o077 != 0
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(path)
}

pub fn runtime_dir() -> io::Result<PathBuf> {
    let path = match absolute("XDG_RUNTIME_DIR") {
        Some(dir) => dir.join("nginehub"),
        None => data_dir()?.join("run"),
    };
    private_dir(path)
}

/// Właścicielem urządzenia jest użytkownik. Zmiana katalogu danych lub sesji
/// XDG w innym procesie nie może rozdzielać blokad tego samego urządzenia.
pub fn coordination_dir() -> io::Result<PathBuf> {
    let uid = rustix::process::geteuid().as_raw();
    private_dir(PathBuf::from(format!("/tmp/nginehub-hardware-{uid}")))
}

// Blokada pozostaje w procesie do zamknięcia. Po awarii jądro zwalnia ją,
// a kolejny właściciel może bezpiecznie usunąć osierocone gniazdo.
fn bind(path: &Path) -> io::Result<Option<(fs::File, UnixDatagram)>> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(fs::TryLockError::WouldBlock) => return Ok(None),
        Err(fs::TryLockError::Error(err)) => return Err(err),
    }
    match fs::remove_file(path) {
        Ok(()) => (),
        Err(err) if err.kind() == ErrorKind::NotFound => (),
        Err(err) => return Err(err),
    }
    Ok(Some((lock, UnixDatagram::bind(path)?)))
}

fn path(id: &str) -> io::Result<PathBuf> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(runtime_dir()?.join(format!("{id}.sock")))
}

fn send(path: &Path, command: &[u8]) -> io::Result<()> {
    let socket = UnixDatagram::unbound()?;
    socket.set_write_timeout(Some(Duration::from_millis(100)))?;
    // Pierwszy proces może dopiero tworzyć gniazdo po zajęciu blokady.
    for _ in 0..10 {
        match socket.send_to(command, path) {
            Ok(_) => return Ok(()),
            Err(err)
                if matches!(
                    err.kind(),
                    ErrorKind::ConnectionRefused | ErrorKind::NotFound
                ) =>
            {
                thread::sleep(Duration::from_millis(10))
            }
            Err(err) => return Err(err),
        }
    }
    Err(ErrorKind::NotConnected.into())
}

pub fn claim(
    id: &'static str,
    activate: bool,
    action: impl Fn(Action) + Send + 'static,
) -> io::Result<bool> {
    let path = path(id)?;
    let Some((lock, socket)) = bind(&path)? else {
        if activate {
            send(&path, b"show")?;
        }
        return Ok(false);
    };
    thread::Builder::new()
        .name(format!("{id}-instance"))
        .spawn(move || {
            let _lock = lock;
            let mut buf = [0; 8];
            while let Ok(size) = socket.recv(&mut buf) {
                match &buf[..size] {
                    b"show" => action(Action::Show),
                    b"quit" => action(Action::Quit),
                    _ => continue,
                }
            }
            let _ = fs::remove_file(path);
        })?;
    Ok(true)
}

pub fn quit(id: &str) -> bool {
    let Ok(path) = path(id) else { return false };
    let lock = path.with_extension("lock");
    let Ok(file) = fs::File::options().write(true).open(&lock) else {
        return !lock.exists();
    };
    if file.try_lock().is_ok() {
        return true;
    }
    if send(&path, b"quit").is_err() {
        return false;
    }
    for _ in 0..400 {
        if file.try_lock().is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Zdarzenia z API mogą nadejść seriami. Ograniczamy równoczesne oczekiwanie
/// na kliknięcie i nie zatrzymujemy wątku GPUI na połączeniu z D-Bus.
pub mod toast {
    use notify_rust::{Hint, Notification};
    use smol::{Timer, future::race, lock::Semaphore};
    use std::{io, time::Duration};

    static SLOTS: Semaphore = Semaphore::new(16);

    pub fn show(
        title: &str,
        body: &str,
        sound: bool,
        open: impl Fn() + Send + 'static,
    ) -> io::Result<()> {
        let permit = SLOTS.try_acquire().ok_or(io::ErrorKind::WouldBlock)?;
        let plain = body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let mut notice = Notification::new();
        notice
            .appname("NGineHub")
            .summary(title)
            .body(&plain)
            .hint(Hint::SuppressSound(!sound))
            .action("default", "NGineHub");
        smol::spawn(async move {
            let _permit = permit;
            let response = async move {
                match notice.show_async().await {
                    Ok(handle) => {
                        handle
                            .wait_for_action_async(move |action| {
                                if matches!(action, notify_rust::NotificationResponse::Default) {
                                    open();
                                }
                            })
                            .await
                    }
                    Err(error) => eprintln!("powiadomienie: {error}"),
                }
            };
            race(response, async {
                Timer::after(Duration::from_secs(120)).await;
            })
            .await;
        })
        .detach();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::Mutex;

    // Między fork i exec proces potomny może jeszcze trzymać kopię deskryptora
    // blokady z sąsiedniego testu, nawet przy ustawionym CLOEXEC. Nie uruchamiaj
    // procesów w trakcie sprawdzania natychmiastowego odzyskania gniazda.
    static INSTANCE_TEST: Mutex<()> = Mutex::new(());

    #[test]
    fn rejects_symlinks_and_public_runtime_directories() {
        let dir = tempfile::tempdir().unwrap();
        let private = private_dir(dir.path().join("private")).unwrap();
        let link = dir.path().join("link");
        symlink(private, &link).unwrap();
        assert_eq!(
            private_dir(link).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            private_dir(dir.path().to_owned()).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
        assert!(path("../app").is_err());
    }

    #[test]
    fn second_process_activates_and_quits_the_existing_instance() {
        use std::{process::Command, sync::mpsc};
        const JOB: &str = "NGINE_TEST_SECOND_PROCESS";
        const ID: &str = "test-hub";
        if let Some(job) = std::env::var_os(JOB) {
            match job.to_str().unwrap() {
                "owner" => {
                    let (tx, rx) = mpsc::channel();
                    assert!(claim(ID, false, move |action| tx.send(action).unwrap()).unwrap());
                    assert!(!claim(ID, false, |_| unreachable!()).unwrap());
                    assert!(rx.try_recv().is_err());
                    fs::write(runtime_dir().unwrap().join("ready"), []).unwrap();
                    for action in [Action::Show, Action::Quit] {
                        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), action);
                    }
                }
                "activate" => assert!(!claim(ID, true, |_| unreachable!()).unwrap()),
                "quit" => assert!(quit(ID)),
                _ => panic!(),
            }
            return;
        }

        let _guard = INSTANCE_TEST.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let launch = |job| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "linux::tests::second_process_activates_and_quits_the_existing_instance",
                ])
                .stdout(std::process::Stdio::null())
                .env(JOB, job)
                .env("XDG_RUNTIME_DIR", dir.path());
            command
        };
        let mut owner = launch("owner").spawn().unwrap();
        let ready = dir.path().join("nginehub/ready");
        for _ in 0..300 {
            if ready.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let activated = ready.exists() && launch("activate").status().unwrap().success();
        let quit = activated && launch("quit").status().unwrap().success();
        assert!(owner.wait().unwrap().success());
        assert!(quit);
    }

    #[test]
    fn single_owner_receives_requests_and_recovers_stale_socket() {
        let _guard = INSTANCE_TEST.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sock");
        let (lock, socket) = bind(&path).unwrap().unwrap();
        assert!(bind(&path).unwrap().is_none());
        send(&path, b"show").unwrap();
        let mut buf = [0; 8];
        assert_eq!(socket.recv(&mut buf).unwrap(), 4);
        assert_eq!(&buf[..4], b"show");
        drop((socket, lock));
        assert!(bind(&path).unwrap().is_some());
    }
}
