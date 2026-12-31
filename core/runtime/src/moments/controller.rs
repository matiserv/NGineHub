use super::*;
use std::sync::{Arc, Mutex, mpsc};
mod export;

enum Request {
    Configure(Config, Option<(Config, mpsc::SyncSender<Option<bool>>)>),
    Pause(bool),
    Mute(bool),
    Mark,
    Pin(String, bool),
    Delete(String, bool),
    Export(String, Edit),
    Refresh,
}

#[derive(Clone)]
pub struct Controller {
    tx: mpsc::Sender<Request>,
    view: Arc<Mutex<Snapshot>>,
    export: Arc<Mutex<export::State>>,
}

impl Controller {
    pub fn start() -> Self {
        let view = Arc::new(Mutex::new(Snapshot::default()));
        let (tx, rx) = mpsc::channel();
        let state = view.clone();
        let export = Arc::new(Mutex::new(export::State::default()));
        let progress = export.clone();
        std::thread::spawn(move || supervise(rx, state, progress));
        Self { tx, view, export }
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.export.lock().unwrap();
        let mut view = self.view.lock().unwrap().clone();
        view.exporting = state.source.clone();
        view.exported = state.result.clone();
        view.export_percent = state.percent;
        view.export_error = state.error;
        view
    }
    pub fn export(&self, id: &str, edit: Edit) -> bool {
        let mut state = self.export.lock().unwrap();
        if state.source.is_some() {
            return false;
        }
        *state = export::State {
            source: Some(id.into()),
            ..Default::default()
        };
        if self.tx.send(Request::Export(id.into(), edit)).is_err() {
            state.finish(Err(Failure::Process));
        }
        true
    }
    pub fn configure(&self, config: Config) {
        let _ = self.tx.send(Request::Configure(config, None));
    }
    /// Serialize external edits with the existing controller and desktop saves.
    /// Some(false) reports a stale base, None an unconfirmed save.
    pub fn compare_config(&self, before: Config, next: Config) -> Option<bool> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .send(Request::Configure(next, Some((before, tx))))
            .ok()?;
        rx.recv_timeout(Duration::from_secs(3)).ok()?
    }
    pub fn pause(&self, paused: bool) {
        let _ = self.tx.send(Request::Pause(paused));
    }
    pub fn mark(&self) {
        let _ = self.tx.send(Request::Mark);
    }
    pub fn mute(&self, muted: bool) {
        let _ = self.tx.send(Request::Mute(muted));
    }
    pub fn pin(&self, id: &str, pinned: bool) {
        let _ = self.tx.send(Request::Pin(id.into(), pinned));
    }
    pub fn delete(&self, id: &str) {
        let _ = self.tx.send(Request::Delete(id.into(), true));
    }
    pub fn delete_unpinned(&self, id: &str) {
        let _ = self.tx.send(Request::Delete(id.into(), false));
    }
    pub fn refresh(&self) {
        let _ = self.tx.send(Request::Refresh);
    }
}

use super::protocol::{Command, Reply, VERSION};
use ngine_platform::moments::{self as platform, Hotkey};
use std::io::BufReader;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::time::{Duration, Instant};

const NO_WINDOW: u32 = 0x0800_0000;

fn launch(file: &str) -> std::io::Result<std::process::Command> {
    let exe = std::env::current_exe()?.with_file_name(file);
    let mut cmd = std::process::Command::new(exe);
    cmd.creation_flags(NO_WINDOW);
    Ok(cmd)
}

struct Recording {
    child: Child,
    restarted: bool,
    tx: ChildStdin,
    replies: mpsc::Receiver<Reply>,
    window: Window,
    game: Game,
    key: String,
    session: u64,
    epoch: Option<u64>,
    stop: Option<Instant>,
    heartbeat: Instant,
    last_reply: Instant,
    feed_at: Instant,
    start_source: bool,
    mic_muted: bool,
    cursor: feed::Cursor,
    ended: bool,
}

impl Recording {
    fn start(window: Window, game: Game, restarted: bool) -> Result<Self, Failure> {
        let session = getrandom::u64().map_err(|_| Failure::Process)?.max(1);
        let mut child = launch("momentsngine.exe")
            .and_then(|mut cmd| {
                cmd.arg("--record")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
            })
            .map_err(|_| Failure::Process)?;
        let tx = child.stdin.take().ok_or(Failure::Process)?;
        let mut pipe = BufReader::new(child.stdout.take().ok_or(Failure::Process)?);
        let (sender, replies) = mpsc::sync_channel(64);
        std::thread::spawn(move || {
            while let Ok(Some(message)) = protocol::read(&mut pipe) {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let now = Instant::now();
        let key = feed::window_key(&window);
        Ok(Self {
            child,
            restarted,
            tx,
            replies,
            window,
            game,
            key,
            session,
            epoch: None,
            stop: None,
            heartbeat: now,
            last_reply: now,
            feed_at: now,
            start_source: true,
            mic_muted: false,
            cursor: Default::default(),
            ended: false,
        })
    }

    fn send(&mut self, c: Command) -> Result<(), Failure> {
        protocol::send(&mut self.tx, &c).map_err(|_| Failure::Process)
    }

    fn stop(&mut self, pause: bool) {
        if self.stop.is_none() {
            self.stop = Some(Instant::now());
            let session = self.session;
            let _ = self.send(if pause {
                Command::Pause { session }
            } else {
                Command::Stop { session }
            });
        }
    }

    fn tick(&mut self, view: &mut Snapshot, root: &Path, manual: bool) -> Result<bool, Failure> {
        let session = self.session;
        while let Ok(reply) = self.replies.try_recv() {
            self.last_reply = Instant::now();
            match reply {
                Reply::Hello(v) => {
                    if v != VERSION {
                        return Err(Failure::Version);
                    }
                    if self.stop.is_none() {
                        self.mic_muted = view.mic_muted;
                        self.send(Command::StartSession {
                            version: VERSION,
                            session,
                            hwnd: self.window.hwnd,
                            pid: self.window.pid,
                            started: self.window.started,
                            mic_muted: self.mic_muted,
                        })?;
                    }
                }
                Reply::Ready { session: id, epoch } if id == session => {
                    self.epoch = Some(epoch);
                    view.performance = None;
                    view.status = Status::Buffering;
                }
                Reply::Buffering {
                    session: id,
                    buffered_ms,
                    saving,
                    performance,
                } if id == session => {
                    view.buffered_ms = buffered_ms;
                    if let Some(reading) = performance
                        && view.config.games.contains(&self.game)
                    {
                        view.performance = Some((self.game.clone(), reading));
                    }
                    view.status = if saving {
                        Status::Saving
                    } else {
                        Status::Buffering
                    };
                }
                Reply::ClipSaved {
                    session: id,
                    id: clip,
                } if id == session => {
                    view.clips = Arc::new(library::list(root)?);
                    if !view
                        .clips
                        .iter()
                        .any(|c| c.id == clip && c.session == session && !c.edited)
                    {
                        return Err(Failure::Library);
                    }
                    if (view.config.notifications || view.config.overlay)
                        && !view.confirmations.iter().any(|c| c.clip == clip)
                    {
                        let queue = Arc::make_mut(&mut view.confirmations);
                        if queue.len() == 16 {
                            queue.pop_front();
                        }
                        queue.push_back(super::Confirmation {
                            clip: clip.clone(),
                            window: self.window.clone(),
                            session,
                            at: tick_ms(),
                        });
                    }
                    view.last_saved = Some(clip);
                    view.error = None;
                }
                Reply::Failed { session: id, error } if id == session || id == 0 => {
                    if error == Failure::Empty {
                        view.error = Some(error)
                    } else if error == Failure::Window && !platform::still_active(&self.window) {
                        self.stop(false)
                    } else {
                        return Err(error);
                    }
                }
                Reply::Ended { session: id } if id == session => self.ended = true,
                _ => return Err(Failure::Version),
            }
        }
        if self
            .child
            .try_wait()
            .map_err(|_| Failure::Process)?
            .is_some()
        {
            // The IPC reader may still be draining the final status.
            if !self.ended
                && self.stop.is_none()
                && self.last_reply.elapsed() < Duration::from_secs(1)
            {
                return Ok(false);
            }
            return if self.ended || self.stop.is_some() {
                Ok(true)
            } else {
                Err(Failure::Process)
            };
        }
        if self.ended || self.stop.is_some() {
            if self.stop.unwrap_or(self.last_reply).elapsed() > Duration::from_secs(20) {
                return Err(Failure::Process);
            }
            return Ok(false);
        }
        if self.last_reply.elapsed() > Duration::from_secs(12) {
            return Err(Failure::Process);
        }
        let Some(epoch) = self.epoch else {
            return Ok(false);
        };
        if !platform::still_active(&self.window) {
            self.stop(false);
            return Ok(false);
        }
        if self.game.microphone.is_some() && self.mic_muted != view.mic_muted {
            self.mic_muted = view.mic_muted;
            self.send(Command::Mute {
                session,
                muted: self.mic_muted,
            })?;
        }
        if self.heartbeat.elapsed() >= Duration::from_millis(350) {
            self.send(Command::Heartbeat { session })?;
            self.heartbeat = Instant::now();
        }
        if manual {
            self.send(Command::Mark {
                session,
                marker: Marker {
                    at_ms: tick_ms().saturating_sub(epoch),
                    kind: Kind::Manual,
                    router_session: 0,
                    custom_topic: None,
                    event_id: 0,
                },
            })?;
        }
        if self.game.automatic() && Instant::now() >= self.feed_at {
            self.feed_at = Instant::now() + Duration::from_millis(125);
            if let Some(data) = feed::poll() {
                view.automatic = data.recognized(&self.key, tick_ms());
                for marker in self.cursor.take(&data, &self.key, epoch) {
                    if self.game.accepts(marker.kind) {
                        self.send(Command::Mark { session, marker })?;
                    }
                }
            } else {
                view.automatic = false;
                self.feed_at = Instant::now() + Duration::from_millis(750);
                if self.start_source {
                    self.start_source = false;
                    let _ = launch("steelngine-engine.exe")
                        .and_then(|mut cmd| cmd.arg("--panel").spawn());
                }
            }
        }
        Ok(false)
    }
}

/// Retry an unexpected loss of an established worker once. Never restart on
/// a permission, codec, storage or protocol error, or while shutting down.
fn restart_at(error: Failure, running: bool, restarted: bool, now: Instant) -> Option<Instant> {
    (error == Failure::Process && running && !restarted).then(|| now + Duration::from_secs(2))
}

struct Blocked {
    window: Window,
    retry_at: Option<Instant>,
}

fn supervise(
    rx: mpsc::Receiver<Request>,
    state: Arc<Mutex<Snapshot>>,
    progress: Arc<Mutex<export::State>>,
) {
    let mut view = Snapshot::default();
    let Ok(root) = data_root() else {
        *state.lock().unwrap() = Snapshot {
            status: Status::Failed,
            error: Some(Failure::Storage),
            ..view
        };
        return;
    };
    match library::load(&root) {
        Ok(c) => view.config = c,
        Err(e) => view.error = Some(e),
    }
    if let Err(e) = library::recover(&root) {
        view.error = Some(e);
    }
    match library::list(&root) {
        Ok(clips) => view.clips = Arc::new(clips),
        Err(e) => view.error = Some(e),
    }
    let mut recording: Option<Recording> = None;
    let mut job: Option<export::Job> = None;
    let mut blocked: Option<Blocked> = None;
    let mut shortcut: Option<Hotkey> = None;
    let mut mute_key: Option<Hotkey> = None;
    let mut try_mute_at = Instant::now();
    let mut register_at = Instant::now();
    loop {
        let enabled = view.config.games.iter().any(|g| g.enabled) && !view.paused;
        if enabled && shortcut.is_none() && Instant::now() >= register_at {
            shortcut = Hotkey::register(view.config.fkey);
            register_at = Instant::now() + Duration::from_secs(5);
        } else if !enabled {
            shortcut = None;
        }
        view.hotkey_busy = enabled && shortcut.is_none();
        let mut manual = shortcut.as_ref().is_some_and(Hotkey::pressed);
        let with_mic = recording
            .as_ref()
            .is_some_and(|r| r.stop.is_none() && r.game.microphone.is_some());
        if !with_mic {
            mute_key = None;
            try_mute_at = Instant::now();
        } else if mute_key.is_none() && Instant::now() >= try_mute_at {
            mute_key = Hotkey::register_mic();
            try_mute_at = Instant::now() + Duration::from_secs(5);
        }
        if mute_key.as_ref().is_some_and(Hotkey::pressed) {
            view.mic_muted = !view.mic_muted;
        }
        view.mic_hotkey_busy = with_mic && mute_key.is_none();
        if let Some(active) = &mut job
            && let Some(result) = active.tick(&progress)
        {
            job = None;
            if matches!(result, Err(Failure::Process | Failure::Version)) {
                let _ = recover_and_refresh(&mut view, &root);
            }
            let result = result.and_then(|id| {
                refresh(&mut view, &root)?;
                view.clips
                    .iter()
                    .any(|clip| clip.id == id)
                    .then_some(id)
                    .ok_or(Failure::Library)
            });
            let mut export = progress.lock().unwrap();
            *state.lock().unwrap() = view.clone();
            export.finish(result);
        } else {
            *state.lock().unwrap() = view.clone();
        }
        let wait = if recording.is_some() {
            35
        } else if job.is_some() {
            100
        } else if enabled {
            180
        } else {
            2000
        };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(active) = &mut recording {
                    active.stop(false)
                }
                // The worker has a complete, validated export request. Allow
                // it to publish the copy even if the Hub exits for an update.
                if let Some(active) = job.take() {
                    active.detach();
                }
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(request) => {
                let keep_error = matches!(
                    request,
                    Request::Refresh | Request::Pin(..) | Request::Delete(..)
                ) && !matches!(view.error, Some(Failure::Library | Failure::Full));
                let result = match request {
                    Request::Export(id, edit) => {
                        match export::Job::start(id, edit) {
                            Ok(active) => job = Some(active),
                            Err(e) => progress.lock().unwrap().finish(Err(e)),
                        }
                        continue;
                    }
                    Request::Mute(muted) => {
                        view.mic_muted = muted;
                        Ok(())
                    }
                    Request::Mark => {
                        manual = true;
                        Ok(())
                    }
                    Request::Pause(paused) => {
                        view.paused = paused;
                        blocked = None;
                        if paused && let Some(r) = &mut recording {
                            r.stop(true)
                        }
                        Ok(())
                    }
                    Request::Configure(config, guard) => {
                        if let Some((before, reply)) = &guard
                            && before != &view.config
                        {
                            let _ = reply.try_send(Some(false));
                            continue;
                        }
                        let result = library::configure(&root, &config).map(|_| {
                            if let Some((game, _)) = &view.performance
                                && !config.games.contains(game)
                            {
                                view.performance = None;
                            }
                            if let Some(active) = &mut recording
                                && !config.games.contains(&active.game)
                            {
                                active.stop(false);
                            }
                            if config.fkey != view.config.fkey {
                                shortcut = None
                            }
                            register_at = Instant::now();
                            view.config = config;
                            blocked = None;
                        });
                        if let Some((_, reply)) = guard {
                            let _ = reply.try_send(result.is_ok().then_some(true));
                        }
                        result
                    }
                    Request::Pin(id, pin) => {
                        library::pin(&root, &id, pin).and_then(|_| refresh(&mut view, &root))
                    }
                    Request::Delete(id, allow_pinned) => {
                        if progress.lock().unwrap().source.as_ref() == Some(&id) {
                            Err(Failure::Busy)
                        } else {
                            library::delete_if(&root, &id, allow_pinned).and_then(|_| refresh(&mut view, &root))
                        }
                    }
                    Request::Refresh => refresh(&mut view, &root),
                };
                if result.is_err() || !keep_error {
                    view.error = result.err();
                }
            }
        }
        if let Some(r) = &mut recording {
            match r.tick(&mut view, &root, manual) {
                Ok(false) => {
                    if view.paused {
                        view.status = Status::Paused
                    }
                    continue;
                }
                Ok(true) => {
                    if let Err(error) = recover_and_refresh(&mut view, &root) {
                        view.error = Some(error);
                    }
                }
                Err(e) => {
                    view.error = Some(e);
                    blocked = Some(Blocked {
                        window: r.window.clone(),
                        retry_at: restart_at(
                            e,
                            r.epoch.is_some() && r.stop.is_none(),
                            r.restarted,
                            Instant::now(),
                        ),
                    });
                    r.stop(false);
                    if r.child.try_wait().ok().flatten().is_none() {
                        let _ = r.child.kill();
                        let _ = r.child.wait();
                    }
                    let _ = recover_and_refresh(&mut view, &root);
                }
            }
            recording = None;
            view.buffered_ms = 0;
            view.automatic = false;
        }
        view.game.clear();
        view.target = None;
        let enabled = view.config.games.iter().any(|g| g.enabled);
        view.status = if view.paused {
            Status::Paused
        } else if enabled {
            Status::Waiting
        } else {
            Status::Off
        };
        if !enabled || view.paused {
            continue;
        }
        if let Some(b) = &blocked {
            if !platform::still_active(&b.window) {
                blocked = None;
            } else if b.retry_at.is_none_or(|at| Instant::now() < at) {
                view.status = Status::Failed;
                view.target = Some(b.window.clone());
                continue;
            }
        }
        let Some(window) = platform::active() else {
            continue;
        };
        let Some(game) = view.config.games.iter().find(|g| g.matches(&window)) else {
            continue;
        };
        view.game = game.name();
        view.target = Some(window.clone());
        let restarted = blocked.take().is_some_and(|b| b.window == window);
        // Check the foreground identity again at launch. A retry creates a
        // fresh epoch, feed cursor and buffer and never replays old actions.
        let result = platform::recording_target(window.hwnd, window.pid, window.started)
            .filter(|target| *target == window)
            .ok_or(Failure::Window)
            .and_then(|target| Recording::start(target, game.clone(), restarted));
        match result {
            Ok(active) => {
                recording = Some(active);
                view.status = Status::Starting;
                view.error = None;
            }
            Err(e) => {
                blocked = Some(Blocked {
                    window,
                    retry_at: None,
                });
                view.status = Status::Failed;
                view.error = Some(e);
            }
        }
    }
}

fn recover_and_refresh(view: &mut Snapshot, root: &Path) -> Result<(), Failure> {
    let recovery = library::recover(root);
    refresh(view, root)?;
    recovery
}

#[test]
fn retry_is_bounded_and_only_for_a_crashed_active_recorder() {
    let now = Instant::now();
    assert_eq!(
        restart_at(Failure::Process, true, false, now),
        Some(now + Duration::from_secs(2))
    );
    assert_eq!(restart_at(Failure::Process, true, true, now), None);
    assert_eq!(restart_at(Failure::Process, false, false, now), None);
    for reason in [
        Failure::Window,
        Failure::Config,
        Failure::Version,
        Failure::Full,
        Failure::Audio,
        Failure::Video,
    ] {
        assert_eq!(restart_at(reason, true, false, now), None);
    }
}

fn refresh(view: &mut Snapshot, root: &Path) -> Result<(), Failure> {
    view.clips = Arc::new(library::list(root)?);
    Ok(())
}
