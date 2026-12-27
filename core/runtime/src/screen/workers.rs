//! Adaptery ekranów w hubie i w programie marki. Wątek powstaje po starcie, a
//! uchwyt USB dopiero po włączeniu układu lub lokalnego widżetu. Zatrzymanie
//! i odłączenie zamykają sesję przed następną próbą otwarcia tego egzemplarza.
use super::{Display, Layout, displays, load, register_for};
use crate::{
    adapters::UsbInstance,
    device::Error,
    lights::watch,
    pacing::{Alarm, Waker},
};
use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Właściciel uchwytu tworzy go i zwalnia na tym samym wątku. Drop kończy
/// połączenie również w razie utraty urządzenia lub zmiany aplikacji.
pub trait Output {
    fn draw(&mut self, layout: &Layout) -> Result<(), Error>;
    /// Minimalny odstęp po zakończeniu poprzedniej transmisji. Dotyczy też
    /// odświeżeń po sygnale watch i zmian pochodzących z SDK.
    fn minimum_interval(&self) -> Duration {
        Duration::from_millis(100)
    }
}

type Open = fn(&UsbInstance) -> Result<Box<dyn Output>, Error>;
type Fallback = fn(&UsbInstance) -> bool;

struct Task {
    join: thread::JoinHandle<()>,
    stop: Arc<AtomicBool>,
    wake: Waker,
}

/// Wyłączność na fizyczny ekran niezależna od blokady zapisu układu.
/// Plik pozostaje na miejscu. System zwalnia uchwyt także po awarii procesu.
pub struct Owner {
    _guard: File,
}

impl Owner {
    /// Tej samej blokady używa sterownik oferujący ekran również jako wyjście RGB.
    pub fn claim(instance: &str) -> Result<Self, Error> {
        Self::at(&owner_path(instance)?)
    }

    fn at(path: &Path) -> Result<Self, Error> {
        let dir = path.parent().ok_or(Error::Unavailable)?;
        std::fs::create_dir_all(dir).map_err(|_| Error::Unavailable)?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| Error::Unavailable)?;
        file.try_lock().map_err(|_| Error::Unavailable)?;
        Ok(Self { _guard: file })
    }
}

fn owner_path(instance: &str) -> Result<PathBuf, Error> {
    super::path(instance)
        .map(|p| p.with_extension("owner"))
        .map_err(|_| Error::Unavailable)
}

// Wiele ekranów na jednym urządzeniu współdzieli sesję w obrębie jednego
// sterownika. Blokada znika wraz z ostatnim wyjściem, również przy błędzie.
#[derive(Default)]
struct Owners(BTreeMap<PathBuf, Weak<Owner>>);
impl Owners {
    fn claim(&mut self, path: PathBuf) -> Result<Arc<Owner>, Error> {
        if let Some(owner) = self.0.get(&path).and_then(Weak::upgrade) {
            return Ok(owner);
        }
        self.0.retain(|_, owner| owner.strong_count() > 0);
        let owner = Arc::new(Owner::at(&path)?);
        self.0.insert(path, Arc::downgrade(&owner));
        Ok(owner)
    }
}

struct Endpoint {
    usb: UsbInstance,
    display: Display,
    instance: String,
}

pub struct Service {
    inventory: Mutex<BTreeMap<String, Endpoint>>,
    task: Mutex<Option<Task>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Service {
    pub const fn new() -> Self {
        Self {
            inventory: Mutex::new(BTreeMap::new()),
            task: Mutex::new(None),
        }
    }

    pub fn register(&self, usb: &UsbInstance, name: &str, display: Display) {
        self.register_for(usb, &usb.id, name, display);
    }

    pub fn register_for(&self, usb: &UsbInstance, instance: &str, name: &str, display: Display) {
        if usb.id.trim().is_empty()
            || instance.trim().is_empty()
            || name.trim().is_empty()
            || !display.valid()
        {
            return;
        }
        lock(&self.inventory).insert(
            usb.id.clone(),
            Endpoint {
                usb: usb.clone(),
                display,
                instance: instance.to_owned(),
            },
        );
        register_for(&usb.id, instance, name, display);
    }

    pub fn start(&'static self, name: &str, open: Open, fallback: Fallback) {
        let mut task = lock(&self.task);
        if task.as_ref().is_some_and(|t| !t.join.is_finished()) {
            return;
        }
        let alarm = Alarm::default();
        watch::subscribe(&alarm);
        let wake = alarm.waker();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let join = thread::Builder::new().name(name.into()).spawn(move || {
            let mut owners = Owners::default();
            let mut active = BTreeMap::<String, Slot>::new();
            while !stopping.load(Ordering::Acquire) {
                let present = displays();
                let devices = {
                    let inventory = lock(&self.inventory);
                    present
                        .into_iter()
                        .filter_map(|(id, _, display)| {
                            let registered = inventory.get(&id)?;
                            (registered.display == display).then(|| {
                                (id, (registered.usb.clone(), registered.instance.clone()))
                            })
                        })
                        .collect::<BTreeMap<_, _>>()
                };
                let previous = active.len();
                active.retain(|id, slot| {
                    devices.get(id).is_some_and(|(usb, instance)| {
                        usb.vid == slot.vid && usb.pid == slot.pid && instance == &slot.instance
                    })
                });
                if previous != active.len() {
                    watch::changed();
                }
                let mut wake_at = Instant::now() + Duration::from_secs(1);
                for (id, (usb, instance)) in devices {
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    // This is the physical instance, shared by every display
                    // on a composite device. Drop even idle/unchanged screens
                    // before a USB recording, then reopen after release.
                    if crate::hid::lent::is_leaving(&instance) {
                        if active.remove(&id).is_some() {
                            watch::changed();
                        }
                        continue;
                    }
                    let slot = active
                        .entry(id.clone())
                        .or_insert_with(|| Slot::new(&usb, &instance));
                    slot.tick(
                        watch::resume_revision(),
                        || {
                            let layout = load(&id);
                            (layout.enabled || fallback(&usb)).then_some(layout)
                        },
                        || {
                            let owner = owners.claim(owner_path(&instance)?)?;
                            let device = open(&usb)?;
                            Ok(Active {
                                device,
                                _owner: owner,
                            })
                        },
                    );
                    wake_at = wake_at.min(slot.next);
                }
                // Zmiana układu budzi też bezczynne wyjścia. Zegar ogranicza
                // częstotliwość transmisji niezależnie od innych zmian RGB.
                alarm.wait(wake_at);
            }
        });
        if let Ok(join) = join {
            *task = Some(Task { join, stop, wake });
        }
    }

    pub fn stop(&self) {
        let mut task = lock(&self.task);
        if let Some(task) = task.take() {
            task.stop.store(true, Ordering::Release);
            task.wake.wake();
            let _ = task.join.join();
        }
    }
}

impl Default for Service {
    fn default() -> Self {
        Self::new()
    }
}

// Najpierw zwalniamy interfejs urządzenia, dopiero potem blokadę procesu.
struct Active {
    device: Box<dyn Output>,
    _owner: Arc<Owner>,
}

struct Slot {
    instance: String,
    vid: u16,
    pid: u16,
    output: Option<Active>,
    next: Instant,
    resumed: u64,
}

impl Slot {
    fn new(usb: &UsbInstance, instance: &str) -> Self {
        Self {
            instance: instance.to_owned(),
            vid: usb.vid,
            pid: usb.pid,
            output: None,
            next: Instant::now(),
            resumed: watch::resume_revision(),
        }
    }
    fn tick(
        &mut self,
        revision: u64,
        layout: impl FnOnce() -> Option<Layout>,
        open: impl FnOnce() -> Result<Active, Error>,
    ) {
        if Instant::now() < self.next && self.resumed == revision {
            return;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if self.resumed != revision {
                self.resumed = revision;
                self.output = None;
                self.next = Instant::now();
            }
            if let Some(layout) = layout() {
                self.update(&layout, open);
            } else {
                if self.output.take().is_some() {
                    watch::changed();
                }
                self.next = Instant::now() + Duration::from_millis(250);
            }
        }));
        if result.is_err() {
            self.next = Instant::now() + Duration::from_secs(2);
            if let Some(active) = self.output.take() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(active)));
            }
            crate::trace::error(
                "ScreenNGine",
                "Display worker recovered from a failed frame",
            );
            watch::changed();
        }
    }
    fn update(&mut self, layout: &Layout, open: impl FnOnce() -> Result<Active, Error>) {
        if Instant::now() < self.next {
            return;
        }
        if self.output.is_none() {
            self.output = open().ok();
        }
        let mut delay = Duration::from_secs(2);
        if let Some(Active { device, .. }) = self.output.as_mut() {
            if device.draw(layout).is_err() {
                self.output = None;
                watch::changed();
            } else {
                delay = device.minimum_interval().max(Duration::from_millis(16));
            }
        }
        self.next = Instant::now() + delay;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panic_backoff_is_local_and_resume_reopens_only_once() {
        let usb = UsbInstance {
            vid: 1,
            pid: 1,
            id: "test".into(),
        };
        let mut bad = Slot::new(&usb, "bad");
        bad.tick(0, || Some(Layout::default()), || panic!("one display"));
        let mut good = Slot::new(&usb, "good");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("good");
        struct Healthy;
        impl Output for Healthy {
            fn draw(&mut self, _: &Layout) -> Result<(), Error> {
                Ok(())
            }
        }
        let opens = std::cell::Cell::new(0);
        let start = || {
            opens.set(opens.get() + 1);
            Ok(Active {
                device: Box::new(Healthy),
                _owner: Arc::new(Owner::at(&path)?),
            })
        };
        let load = || Some(Layout::default());
        good.tick(0, load, start);
        good.tick(0, load, start);
        bad.tick(0, load, start);
        assert_eq!(opens.get(), 1);
        good.tick(1, load, start);
        good.tick(1, load, start);
        assert_eq!(opens.get(), 2);
    }
    struct Fake(Arc<AtomicBool>);
    impl Output for Fake {
        fn draw(&mut self, _: &Layout) -> Result<(), Error> {
            Err(Error::Unavailable)
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[test]
    fn another_process_can_open_the_display_only_after_release() {
        const CHILD: &str = "NGINE_TEST_DISPLAY_CLAIM";
        const FREE: &str = "NGINE_TEST_DISPLAY_FREE";
        if let Some(path) = std::env::var_os(CHILD) {
            let acquired = Owner::at(Path::new(&path)).is_ok();
            assert_eq!(acquired, std::env::var_os(FREE).is_some());
            return;
        }
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("mock.owner");
        let probe = |free: bool| {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args(["--exact", thread::current().name().unwrap()])
                .env(CHILD, &path)
                .env_remove(FREE);
            if free {
                child.env(FREE, "1");
            }
            let result = child.output().unwrap();
            assert!(
                result.status.success()
                    && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "{result:?}"
            );
        };
        let guard = Owner::at(&path).unwrap();
        probe(false);
        drop(guard);
        probe(true);
    }

    #[test]
    fn inventory_groups_all_surfaces_only_under_their_physical_owner() {
        let service = Service::new();
        let display = Display {
            width: 32,
            height: 16,
            round: false,
            mono: true,
        };
        let usb = |id| UsbInstance { vid: 1, pid: 2, id };
        let scan = |count| {
            super::super::discover(|| {
                for n in 0..count {
                    service.register_for(
                        &usb(format!("surface-{n}")),
                        "primary",
                        "Screen",
                        display,
                    );
                }
                service.register(&usb("primary-2".into()), "Screen", display);
            })
        };
        scan(11);
        assert_eq!(super::super::display_ids("primary").len(), 11);
        assert_eq!(super::super::display_ids("primary-2"), ["primary-2"]);
        assert!(super::super::display_ids("surface-1").is_empty());
        scan(0);
        assert!(super::super::display_ids("primary").is_empty());
        super::super::discover(|| ());
    }

    #[test]
    fn one_worker_can_share_screens_but_another_must_wait_for_the_last_release() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("primary.owner");
        let mut hub = Owners::default();
        let mut other = Owners::default();
        let first = hub.claim(path.clone()).unwrap();
        let second = hub.claim(path.clone()).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert!(other.claim(dir.path().join("second.owner")).is_ok());
        assert!(other.claim(path.clone()).is_err());
        drop(first);
        assert!(other.claim(path.clone()).is_err());
        drop(second);
        assert!(other.claim(path).is_ok());
    }

    #[test]
    fn lost_device_releases_owner_and_waits_before_reopen() {
        let mut slot = Slot::new(
            &UsbInstance {
                vid: 1,
                pid: 2,
                id: "a".into(),
            },
            "a",
        );
        let released = Arc::new(AtomicBool::new(false));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.owner");
        slot.update(&Layout::default(), || {
            Ok(Active {
                device: Box::new(Fake(released.clone())),
                _owner: Arc::new(Owner::at(&path)?),
            })
        });
        assert!(Owner::at(&path).is_ok());
        assert!(released.load(Ordering::Acquire));
        assert!(slot.output.is_none());
        slot.update(&Layout::default(), || panic!("too early"));
    }
}
