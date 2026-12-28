//! A running hub watches the engine through `keeper`. Without the hub the
//! engine starts a companion. It has no audio or HID owner. Its only trigger
//! is EOF on a private pipe, including abrupt termination of its engine.
use crate::{sessions, wasapi};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::Duration,
};
use steelngine_core::{ipc, keeper};

fn path(name: &str) -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!("audiongine-{name}.state")))
}

fn lock() -> io::Result<File> {
    let f = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path("owner")?)?;
    f.try_lock().map_err(io::Error::from)?;
    Ok(f)
}

/// Someone always watches: the hub, the companion or, for a moment, both.
#[derive(Default)]
struct Watch {
    hub: Option<keeper::Farewell>,
    companion: Option<Child>,
    is_finished: bool,
}

impl Watch {
    fn settle(&mut self) {
        if let Some(hub) = &mut self.hub {
            hub.settle();
        }
    }
}

type Shared = Arc<Mutex<Watch>>;

fn state(watch: &Shared) -> MutexGuard<'_, Watch> {
    watch.lock().unwrap_or_else(PoisonError::into_inner)
}

fn start_companion() -> io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .arg("--audio-recovery-pipe")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn dismiss(companion: Option<Child>) {
    if let Some(mut child) = companion {
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(b"Q");
        }
        let _ = child.wait();
    }
}

/// How long the engine waits for a hub that is already running.
const ANSWER: Duration = Duration::from_millis(700);

/// Where the watchers come from. Tests replace both of them.
struct Source<A, C> {
    ask_hub: A,
    start_companion: C,
    /// How often the engine looks for a hub that started later.
    look: Duration,
}

/// Hands the watch to the hub when there is one, and takes it back when the
/// hub is gone.
fn follow_hub<A, C>(watch: &Shared, asked: &mpsc::Sender<()>, source: &Source<A, C>)
where
    A: Fn() -> io::Result<keeper::Watched>,
    C: Fn() -> io::Result<Child>,
{
    loop {
        if let Ok(watched) = (source.ask_hub)() {
            let (farewell, hub) = watched.split();
            {
                let mut watch = state(watch);
                watch.hub = Some(farewell);
                if watch.is_finished {
                    watch.settle();
                    return;
                }
                dismiss(watch.companion.take());
            }
            let _ = asked.send(());
            hub.wait_until_gone();
            let mut watch = state(watch);
            watch.hub = None;
            if watch.is_finished {
                return;
            }
            match (source.start_companion)() {
                Ok(child) => watch.companion = Some(child),
                Err(error) => ngine_core::trace::error("audio recovery", format_args!("{error}")),
            }
        }
        let _ = asked.send(());
        std::thread::sleep(source.look);
        if state(watch).is_finished {
            return;
        }
    }
}

pub struct Guard {
    _lock: File,
    watch: Shared,
}
impl Guard {
    pub fn begin() -> io::Result<Self> {
        let lock = wait_for_owner(lock, || {
            std::thread::sleep(std::time::Duration::from_millis(100))
        })
        .ok_or(io::ErrorKind::WouldBlock)?;
        let watch = begin_watch(Source {
            ask_hub: keeper::ask,
            start_companion,
            look: Duration::from_secs(5),
        })?;
        Ok(Self { _lock: lock, watch })
    }
    pub fn finish(self) {
        end_watch(&self.watch);
    }
}

/// Returns only when someone already watches the engine.
fn begin_watch<A, C>(source: Source<A, C>) -> io::Result<Shared>
where
    A: Fn() -> io::Result<keeper::Watched> + Send + 'static,
    C: Fn() -> io::Result<Child> + Copy + Send + 'static,
{
    let start_companion = source.start_companion;
    let watch = Shared::default();
    let (asked, answer) = mpsc::channel();
    let shared = watch.clone();
    std::thread::Builder::new()
        .name("audio-guard".into())
        .spawn(move || follow_hub(&shared, &asked, &source))?;
    let _ = answer.recv_timeout(ANSWER);
    {
        let mut watch = state(&watch);
        if watch.hub.is_none() && watch.companion.is_none() {
            watch.companion = Some(start_companion()?);
        }
    }
    Ok(watch)
}

fn end_watch(watch: &Shared) {
    let mut watch = state(watch);
    watch.is_finished = true;
    watch.settle();
    dismiss(watch.companion.take());
}

pub fn watch() {
    if io::stdin().read_exact(&mut [0u8]).is_err() {
        recover_soon();
    }
}

/// The OS may close the pipe before the other handles. A restarted engine
/// takes recovery responsibility itself if it wins the lock.
pub fn recover_soon() {
    for _ in 0..20 {
        if recover_if_idle() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn recover_if_idle() -> bool {
    if ipc::is_apart() {
        return true;
    }
    let Ok(_lock) = lock() else { return false };
    wasapi::init_thread();
    restore();
    true
}

/// Wait for the retiring owner and its companion to release the file lock.
/// The application may disappear after this check, so a failed read, a busy
/// owner or unconfirmed restoration must be visible to the uninstaller.
pub fn before_removal() -> bool {
    if ipc::is_apart() {
        return true;
    }
    let Some(_owner) = wait_for_owner(lock, || {
        std::thread::sleep(std::time::Duration::from_millis(100))
    }) else {
        return false;
    };
    wasapi::init_thread();
    let settled = sessions::recover();
    crate::app::restore_roles();
    settled && !["output", "input", "mute"].into_iter().any(pending)
}

fn wait_for_owner<T>(
    mut acquire: impl FnMut() -> io::Result<T>,
    mut pause: impl FnMut(),
) -> Option<T> {
    for attempt in 0..=20 {
        if let Ok(guard) = acquire() {
            return Some(guard);
        }
        if attempt != 20 {
            pause();
        }
    }
    None
}

pub fn pending(name: &str) -> bool {
    !ipc::is_apart() && path(name).and_then(|p| p.try_exists()).unwrap_or(true)
}

pub fn restore() {
    if !crate::audio() || ipc::is_apart() {
        return;
    }
    sessions::recover();
    crate::app::restore_roles();
}

pub fn save(name: &str, record: &impl serde::Serialize) -> io::Result<()> {
    if ipc::is_apart() {
        return Ok(());
    }
    let file = path(name)?;
    let temp = file.with_extension("state.tmp");
    let mut writer = File::create(&temp)?;
    writer.write_all(&serde_json::to_vec(record)?)?;
    writer.sync_all()?;
    drop(writer);
    ngine_core::atomic_file::replace(temp, file)
}
pub fn load<T: serde::de::DeserializeOwned>(name: &str) -> io::Result<Option<T>> {
    if ipc::is_apart() {
        return Ok(None);
    }
    match fs::read(path(name)?) {
        Ok(data) => serde_json::from_slice::<T>(&data)
            .map(Some)
            .map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
pub fn clear(name: &str) {
    if !ipc::is_apart()
        && let Ok(file) = path(name)
    {
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::ipc::{Receiver, Sender, Server};

    /// Any program that lives until its input ends.
    fn companion() -> io::Result<Child> {
        Command::new("findstr")
            .arg("x")
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
    }

    fn accept(server: &Server) -> (Sender, Receiver) {
        let (mut sender, mut receiver) = server.accept().unwrap();
        assert!(receiver.recv::<serde_json::Value>().unwrap().is_some());
        sender.send(&"Agreed").unwrap();
        (sender, receiver)
    }

    fn until(watch: &Shared, is_done: impl Fn(&Watch) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !is_done(&state(watch)) {
            assert!(std::time::Instant::now() < end, "the watch did not change");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn hub_replaces_the_second_process_and_the_process_replaces_a_lost_hub() {
        let name = format!("ngine-test-watch-{}", std::process::id());
        let hub_name = name.clone();
        let source = Source {
            ask_hub: move || keeper::ask_at(&hub_name, "C:/ngine".into()),
            start_companion: companion,
            look: Duration::from_millis(20),
        };
        // Without the hub the engine has its own companion.
        let watch = begin_watch(source).unwrap();
        assert!(state(&watch).companion.is_some());
        // A hub that starts later takes over and the companion ends.
        let server = Server::bind_to(&name).unwrap();
        let hub = accept(&server);
        until(&watch, |w| w.hub.is_some() && w.companion.is_none());
        // The hub is gone, so the companion comes back.
        drop(hub);
        until(&watch, |w| w.hub.is_none() && w.companion.is_some());
        // The next hub learns that the engine ends on purpose.
        let (_sender, mut receiver) = accept(&server);
        until(&watch, |w| w.hub.is_some() && w.companion.is_none());
        end_watch(&watch);
        let word = receiver.recv::<serde_json::Value>().unwrap();
        assert_eq!(word, Some(serde_json::json!("Settled")));
        assert!(state(&watch).companion.is_none());
    }

    #[test]
    fn uninstall_check_waits_for_the_companion_but_can_report_a_busy_owner() {
        let mut pauses = 0;
        let mut tries = 0;
        let acquire = || {
            tries += 1;
            if tries < 3 {
                Err(io::Error::other("busy"))
            } else {
                Ok(42)
            }
        };
        assert_eq!(wait_for_owner(acquire, || pauses += 1), Some(42));
        assert_eq!(pauses, 2);
        pauses = 0;
        let busy = || Err::<(), _>(io::Error::other("busy"));
        assert!(wait_for_owner(busy, || pauses += 1).is_none());
        assert_eq!(pauses, 20);
    }
}
