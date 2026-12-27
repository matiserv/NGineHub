//! Autor grafiki może działać bez otwartego okna SteelNGine i bez wspólnego RGB.
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ngine_core::screen;
use steelngine_core::{ipc, screens};

#[derive(Default)]
struct Launch {
    active: BTreeSet<String>,
    running: bool,
    retry: Option<Instant>,
}

impl Launch {
    fn requested(&mut self, active: BTreeSet<String>, now: Instant) -> bool {
        let added = active.difference(&self.active).next().is_some();
        self.active = active;
        if self.active.is_empty() {
            self.retry = None;
            return false;
        }
        if self.running || (!added && self.retry.is_none_or(|t| t > now)) {
            return false;
        }
        self.running = true;
        self.retry = None;
        true
    }

    fn finished(&mut self, ok: bool, now: Instant) {
        self.running = false;
        self.retry = (!ok).then_some(now + Duration::from_secs(30));
    }
}

fn start() -> bool {
    ngine_ui::link::ensure_engine(ipc::connect, "steelngine-engine.exe")
}

/// Jedna próba po włączeniu układu lub podłączeniu urządzenia. Jeśli użytkownik
/// później zamknął działający silnik, kolejne skany go nie uruchamiają.
fn watch(stop: std::sync::mpsc::Receiver<()>) {
    let mut launch = Launch::default();
    loop {
        let active = screen::displays()
            .into_iter()
            .map(|(id, _, _)| id)
            .filter(|id| id.starts_with(screens::PREFIX) && screen::load(id).enabled)
            .collect();
        if launch.requested(active, Instant::now()) {
            launch.finished(start(), Instant::now());
        }
        if !matches!(
            stop.recv_timeout(Duration::from_millis(500)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}

struct Worker {
    stop: std::sync::mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}
static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

pub fn screens_start() {
    if ipc::is_apart() {
        return;
    }
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.is_some() {
        return;
    }
    let (stop, rx) = std::sync::mpsc::channel();
    if let Ok(thread) = std::thread::Builder::new()
        .name("SteelSeries OLED".into())
        .spawn(move || watch(rx))
    {
        *worker = Some(Worker { stop, thread });
    }
}

pub fn screens_stop() {
    if let Some(worker) = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = worker.stop.send(());
        let _ = worker.thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_newly_enabled_screen_or_failed_start_triggers_another_attempt() {
        let mut launch = Launch::default();
        let now = Instant::now();
        let selected = || BTreeSet::from(["id-a".to_owned()]);
        assert!(!launch.requested(BTreeSet::new(), now));
        assert!(launch.requested(selected(), now));
        assert!(!launch.requested(selected(), now));
        launch.finished(false, now);
        assert!(!launch.requested(selected(), now));
        let later = now + Duration::from_secs(31);
        assert!(launch.requested(selected(), later));
        launch.finished(true, later);
        assert!(!launch.requested(selected(), later));
        assert!(!launch.requested(BTreeSet::new(), later));
        assert!(launch.requested(selected(), later));
    }
}
