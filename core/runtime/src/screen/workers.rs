//! Adaptery ekranów w procesie huba. Wątek powstaje po starcie huba, a
//! uchwyt USB dopiero po włączeniu układu lub lokalnego widżetu. Zatrzymanie
//! i odłączenie zamykają sesję przed następną próbą otwarcia tego egzemplarza.
use super::{Display, Layout, displays, load, register};
use crate::{
    adapters::UsbInstance,
    device::Error,
    lights::watch,
    pacing::{Alarm, Waker},
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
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

pub struct Service {
    inventory: Mutex<BTreeMap<String, (UsbInstance, Display)>>,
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
        if usb.id.trim().is_empty() || name.trim().is_empty() || !display.valid() {
            return;
        }
        lock(&self.inventory).insert(usb.id.clone(), (usb.clone(), display));
        register(&usb.id, name, display);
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
            let mut active = BTreeMap::<String, Slot>::new();
            while !stopping.load(Ordering::Acquire) {
                let present = displays();
                let devices = {
                    let inventory = lock(&self.inventory);
                    present
                        .into_iter()
                        .filter_map(|(id, _, display)| {
                            let (usb, registered) = inventory.get(&id)?;
                            (*registered == display).then(|| (id, usb.clone()))
                        })
                        .collect::<BTreeMap<_, _>>()
                };
                let previous = active.len();
                active.retain(|id, slot| {
                    devices
                        .get(id)
                        .is_some_and(|usb| usb.vid == slot.vid && usb.pid == slot.pid)
                });
                if previous != active.len() {
                    watch::changed();
                }
                let mut wake_at = Instant::now() + Duration::from_secs(1);
                for (id, usb) in devices {
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    let layout = load(&id);
                    if !layout.enabled && !fallback(&usb) {
                        if let Some(slot) = active.remove(&id) {
                            drop(slot);
                            // Wyjście RGB może teraz ponownie otworzyć ekran LINK.
                            watch::changed();
                        }
                        continue;
                    }
                    let slot = active.entry(id).or_insert_with(|| Slot::new(&usb));
                    slot.update(&layout, || open(&usb));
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

struct Slot {
    vid: u16,
    pid: u16,
    output: Option<Box<dyn Output>>,
    next: Instant,
}

impl Slot {
    fn new(usb: &UsbInstance) -> Self {
        Self {
            vid: usb.vid,
            pid: usb.pid,
            output: None,
            next: Instant::now(),
        }
    }
    fn update(&mut self, layout: &Layout, open: impl FnOnce() -> Result<Box<dyn Output>, Error>) {
        if Instant::now() < self.next {
            return;
        }
        if self.output.is_none() {
            self.output = open().ok();
        }
        let mut delay = Duration::from_secs(2);
        if let Some(device) = self.output.as_mut() {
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
    fn lost_device_releases_owner_and_waits_before_reopen() {
        let mut slot = Slot::new(&UsbInstance {
            vid: 1,
            pid: 2,
            id: "a".into(),
        });
        let released = Arc::new(AtomicBool::new(false));
        slot.update(&Layout::default(), || Ok(Box::new(Fake(released.clone()))));
        assert!(released.load(Ordering::Acquire));
        assert!(slot.output.is_none());
        slot.update(&Layout::default(), || panic!("too early"));
    }
}
