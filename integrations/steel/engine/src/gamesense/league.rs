//! Opt-in RGB input for the foreground League of Legends game. The Riot
//! client, a launcher, and background games do not activate the reader.
mod api;
mod events;

use super::{GameSense, Input, Payload, Source};
use events::{Snapshot, Tracker};
use ngine_core::game::identity::{self, Process};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const STREAM: u64 = u64::MAX - 1;
const TTL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct League(Option<Worker>);

struct Worker {
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

impl League {
    pub(crate) fn update(
        &mut self,
        games: &Arc<Mutex<GameSense>>,
        enabled: bool,
        changed: impl Fn() + Send + 'static,
    ) {
        if enabled && self.0.as_ref().is_some_and(|w| !w.thread.is_finished()) {
            return;
        }
        self.stop();
        if enabled {
            let games = games.clone();
            let (stop, rx) = mpsc::channel();
            if let Ok(thread) = thread::Builder::new()
                .name("league-rgb".into())
                .spawn(move || poll(&games, rx, changed))
            {
                self.0 = Some(Worker { stop, thread });
            }
        }
    }

    fn stop(&mut self) {
        if let Some(worker) = self.0.take() {
            let _ = worker.stop.send(());
            let _ = worker.thread.join();
        }
    }
}

impl Drop for League {
    fn drop(&mut self) {
        self.stop();
    }
}

fn foreground() -> Option<Process> {
    let mut pid = 0;
    // SAFETY: this reads the current HWND and the owning process ID only.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    identity::process(pid).filter(|p| p.exe.eq_ignore_ascii_case("League of Legends.exe"))
}

#[derive(Default)]
struct Session {
    game: Option<String>,
    tracker: Tracker,
}

impl Session {
    fn input(game: String, payload: Payload) -> Input {
        Input {
            game,
            source: Source::Ngine,
            stream: STREAM,
            payload,
        }
    }

    fn detach(&mut self, games: &Mutex<GameSense>, now: Instant) -> bool {
        let Some(game) = self.game.take() else {
            return false;
        };
        let stop = Self::input(game, Payload::Stop);
        let mut locked = games.lock().unwrap();
        let _ = locked.router.ingest(stop, now, TTL);
        self.tracker.discontinuity();
        true
    }

    fn apply(&mut self, games: &Mutex<GameSense>, game: String, data: Snapshot, now: Instant) {
        if self.game.as_deref() != Some(&game) {
            self.detach(games, now);
            self.game = Some(game.clone());
        }
        let level = data.level();
        let mut next = self.tracker.clone();
        let actions = next.consume(data);
        let sample = Self::input(game.clone(), Payload::Snapshot { level, frame: None });
        let mut locked = games.lock().unwrap();
        let router = &mut locked.router;
        // The worker has just verified the foreground PID on both sides of
        // the HTTP request. The engine's last window poll may still lag behind.
        router.foreground(Some("league of legends"), now);
        if router.ingest(sample, now, TTL).is_err() {
            return;
        }
        let before = router.latest_event_id();
        let Ok(ids) = router.match_actions(
            &game,
            STREAM,
            next.verified().then_some("riot"),
            actions,
            now,
        ) else {
            return;
        };
        if next.verified() {
            let evidence = next.ages.iter().copied().map(Some).collect::<Vec<_>>();
            locked.forward_clips(&game, before, &ids, &evidence);
        }
        self.tracker = next;
    }
}

fn poll(games: &Mutex<GameSense>, stop: mpsc::Receiver<()>, changed: impl Fn()) {
    let Ok(tls) = api::config() else { return };
    let mut session = Session::default();
    loop {
        // Process and network I/O must never hold the other SDKs' routing lock.
        let reading = foreground().and_then(|process| {
            let data = api::read(&tls, &process).ok()?;
            (foreground()? == process).then(|| (process.game_key(), data))
        });
        if stop.try_recv() != Err(mpsc::TryRecvError::Empty) {
            break;
        }
        let delay = if let Some((game, data)) = reading {
            session.apply(games, game, data, Instant::now());
            changed();
            Duration::from_millis(250)
        } else {
            if session.detach(games, Instant::now()) {
                changed();
            }
            Duration::from_millis(750)
        };
        if stop.recv_timeout(delay) != Err(mpsc::RecvTimeoutError::Timeout) {
            break;
        }
    }
    if session.detach(games, Instant::now()) {
        changed();
    }
}

#[cfg(test)]
mod tests;
