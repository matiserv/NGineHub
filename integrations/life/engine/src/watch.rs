//! Co sekundę sprawdza, jakie programy działają i który jest na wierzchu.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use lifengine_core::Truck;
use lifengine_device::system;

use crate::app::Event;
use crate::trucks;

/// Gry instaluje się rzadko, więc szukamy ich raz na pół minuty.
const TRUCKS_EVERY: u32 = 30;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// Nazwy plików programów, małymi literami.
    pub running: Vec<String>,
    pub foreground: Option<String>,
    pub trucks: Vec<Truck>,
}

pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

pub fn spawn(events: Sender<Event>) -> Watcher {
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let thread = thread::spawn(move || {
        let mut seen = Seen::default();
        for turn in 0u32.. {
            if turn.is_multiple_of(TRUCKS_EVERY) {
                seen.trucks = trucks::list();
            }
            seen.running = system::processes();
            seen.foreground = system::foreground();
            if events.send(Event::Seen(seen.clone())).is_err() {
                return;
            }
            thread::park_timeout(Duration::from_secs(1));
            if stopping.load(Relaxed) {
                return;
            }
        }
    });
    Watcher { stop, thread }
}

impl Watcher {
    pub fn stop(self) {
        self.stop.store(true, Relaxed);
        self.thread.thread().unpark();
        let _ = self.thread.join();
    }
}
