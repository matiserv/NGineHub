use crate::audio::{Audio, Discord, Microphone, Mixer};
use crate::timeline::{Cut, MAX_MS, Timeline};
use crate::video::{self, Recorder, Segment};
use ngine_core::moments::{
    Failure, Game, Kind,
    library::{self, Draft},
    protocol::{Command, Reply},
    tick_ms,
};
use ngine_platform::moments::{self as platform, Window};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Failure>;
const MAX_BYTES: usize = 192 * 1024 * 1024;

pub struct Target {
    pub session: u64,
    pub hwnd: isize,
    pub pid: u32,
    pub started: u64,
    pub mic_muted: bool,
}

fn approved(root: &Path, target: &Target) -> Result<(Window, Game)> {
    let win = platform::recording_target(target.hwnd, target.pid, target.started)
        .ok_or(Failure::Window)?;
    let game = library::load(root)?
        .games
        .into_iter()
        .find(|g| g.matches(&win))
        .ok_or(Failure::Config)?;
    if !platform::still_active(&win) {
        return Err(Failure::Window);
    }
    Ok((win, game))
}

#[derive(Default)]
struct Ring {
    segments: VecDeque<Arc<Segment>>,
    bytes: usize,
}

struct Job {
    parts: Vec<Arc<Segment>>,
    draft: Draft,
}

impl Ring {
    fn append(&mut self, segment: Segment, since: u64) {
        self.bytes += segment.bytes();
        self.segments.push_back(Arc::new(segment));
        while self
            .segments
            .front()
            .is_some_and(|s| s.end_ms <= since || self.bytes > MAX_BYTES)
        {
            self.bytes -= self.segments.pop_front().unwrap().bytes();
        }
    }

    fn end(&self) -> u64 {
        self.segments.back().map_or(0, |s| s.end_ms)
    }

    fn buffered(&self) -> u64 {
        self.segments
            .front()
            .map_or(0, |s| self.end().saturating_sub(s.start_ms))
    }

    fn extract(&self, mut cut: Cut, session: u64, wall_ms: u64) -> Result<Job> {
        let mut parts: Vec<_> = self
            .segments
            .iter()
            .filter(|s| s.end_ms > cut.start && s.start_ms < cut.end)
            .cloned()
            .collect();
        let end = parts.last().ok_or(Failure::Empty)?.end_ms;
        // Never start between keyframes. Constrain the actual encoded span
        // as well as the requested timeline when rounding outwards.
        parts.retain(|p| end.saturating_sub(p.start_ms) <= MAX_MS);
        let start = parts.first().ok_or(Failure::Empty)?.start_ms;
        cut.markers
            .retain(|m| m.at_ms >= start.saturating_sub(250) && m.at_ms <= end);
        if cut.markers.is_empty() {
            return Err(Failure::Empty);
        }
        for m in &mut cut.markers {
            m.at_ms = m.at_ms.saturating_sub(start);
        }
        let tracks = parts[0].tracks.clone();
        Ok(Job {
            parts,
            draft: Draft {
                session,
                created_ms: wall_ms + start,
                duration_ms: end - start,
                tracks,
                markers: cut.markers,
            },
        })
    }
}

struct Writer {
    send: Option<mpsc::SyncSender<Job>>,
    results: mpsc::Receiver<Result<String>>,
    busy: usize,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Writer {
    fn new(root: &Path, game: &Game) -> Self {
        let (send, jobs) = mpsc::sync_channel::<Job>(1);
        let (tx, results) = mpsc::channel();
        let dir = root.to_owned();
        let game = game.clone();
        let worker = std::thread::spawn(move || {
            while let Ok(job) = jobs.recv() {
                let result = library::publish(&dir, &game, job.draft, |mp4, jpg| {
                    video::save(&job.parts, mp4, jpg).map_err(|_| Failure::Save)
                });
                let failed = result.is_err();
                if tx.send(result).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            send: Some(send),
            results,
            busy: 0,
            worker: Some(worker),
        }
    }

    fn queue(&mut self, job: Job) -> Result<()> {
        self.send
            .as_ref()
            .unwrap()
            .try_send(job)
            .map_err(|_| Failure::Busy)?;
        self.busy += 1;
        Ok(())
    }

    fn close(&mut self) {
        self.send.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn report(&mut self, session: u64, reply: &mut impl FnMut(Reply) -> Result<()>) -> Result<()> {
        loop {
            match self.results.try_recv() {
                Ok(result) => {
                    self.busy = self.busy.saturating_sub(1);
                    reply(Reply::ClipSaved {
                        session,
                        id: result?,
                    })?;
                }
                Err(mpsc::TryRecvError::Disconnected) if self.busy > 0 => {
                    return Err(Failure::Save);
                }
                Err(_) => return Ok(()),
            }
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.close()
    }
}

pub fn run(
    root: &Path,
    target: Target,
    rx: mpsc::Receiver<Command>,
    mut reply: impl FnMut(Reply) -> Result<()>,
) -> Result<()> {
    let (window, game) = approved(root, &target)?;
    let session = target.session;
    // Keep the process-wide MF runtime alive until the last background
    // remux and decode has joined, even when capture ended early.
    let _runtime = video::Runtime::new().map_err(|_| Failure::Video)?;
    let mut writer = Writer::new(root, &game);
    let mut timeline = Timeline::new(game.before, game.after);
    let mut ring = Ring::default();
    let mut video =
        Recorder::new(window.hwnd, game.high, game.tracks()).map_err(|_| Failure::Video)?;
    if !platform::still_active(&window) {
        return Err(Failure::Window);
    }
    let mut audio = (game.sound && game.game_volume > 0)
        .then(|| Audio::new(window.pid))
        .transpose()
        .map_err(|_| Failure::Audio)?;
    if !platform::still_active(&window) {
        return Err(Failure::Window);
    }
    let mut mic = game
        .microphone
        .as_deref()
        .filter(|_| !target.mic_muted && game.mic_volume > 0)
        .map(Microphone::new)
        .transpose()
        .map_err(|_| Failure::Audio)?;
    let mut mixer = Mixer::new(
        game.sound.then_some(game.game_volume),
        game.microphone.as_ref().map(|_| game.mic_volume),
        game.discord.then_some(game.discord_volume),
    );
    mixer.mute_mic(target.mic_muted);
    if !platform::still_active(&window) || !library::load(root)?.games.contains(&game) {
        return Err(Failure::Window);
    }
    let discord = (game.discord && game.discord_volume > 0)
        .then(|| Discord::new(window.clone()))
        .transpose()
        .map_err(|_| Failure::Audio)?;
    let epoch = tick_ms();
    let wall_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let clock = Instant::now();
    reply(Reply::Ready { session, epoch })?;
    let mut heartbeat = Instant::now();
    let mut status = Instant::now();
    let mut last_elapsed = 0;
    'capture: loop {
        let command = rx.recv_timeout(Duration::from_millis(4));
        if heartbeat.elapsed() > Duration::from_secs(3) || !platform::still_active(&window) {
            break;
        }
        match command {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Command::Stop { session: id } | Command::Pause { session: id }) if id == session => {
                break;
            }
            Ok(Command::Heartbeat { session: id }) if id == session => heartbeat = Instant::now(),
            Ok(Command::Mute { session: id, muted }) if id == session => {
                if muted {
                    mic = None;
                } else if mic.is_none()
                    && game.mic_volume > 0
                    && let Some(endpoint) = &game.microphone
                {
                    if !platform::still_active(&window) {
                        break;
                    }
                    mic = Some(Microphone::new(endpoint).map_err(|_| Failure::Audio)?);
                }
                mixer.mute_mic(muted);
            }
            Ok(Command::Mark {
                session: id,
                mut marker,
            }) if id == session && game.accepts(marker.kind) => {
                let now = clock.elapsed().as_millis() as u64;
                if marker.at_ms > now + 50
                    || now.saturating_sub(marker.at_ms) > 5000
                    || (marker.kind == Kind::Manual) != (marker.event_id == 0)
                {
                    continue;
                }
                marker.at_ms = marker.at_ms.min(now);
                timeline.push(marker);
            }
            _ => {}
        }
        match writer.report(session, &mut reply) {
            // The supervisor can exit while the previous clip finishes.
            // Still flush any *already marked* action before releasing the lock.
            Err(Failure::Process) => break,
            other => other?,
        }
        let pcm = audio
            .as_mut()
            .map(Audio::drain)
            .transpose()
            .map_err(|_| Failure::Audio)?
            .unwrap_or_default();
        let voice = mic
            .as_mut()
            .map(Microphone::drain)
            .transpose()
            .map_err(|_| Failure::Audio)?
            .unwrap_or_default();
        let chat = discord.as_ref().map(Discord::drain).unwrap_or_default();
        let elapsed = clock.elapsed().as_millis() as u64;
        let mix = mixer.mix_tracks(elapsed, &pcm, &voice, &chat);
        if let Some(s) = video.tick(elapsed, &mix).map_err(|_| Failure::Video)? {
            ring.append(s, timeline.keep_since(elapsed));
            while let Some(cut) = timeline.due(ring.end(), false) {
                match ring.extract(cut, session, wall_ms) {
                    Ok(job) => writer.queue(job)?,
                    Err(error) => reply(Reply::Failed { session, error })?,
                }
            }
        }
        last_elapsed = elapsed;
        if status.elapsed() >= Duration::from_millis(250) {
            if reply(Reply::Buffering {
                session,
                buffered_ms: ring.buffered(),
                saving: timeline.saving() || writer.busy > 0,
                performance: Some(video.performance(elapsed, ring.bytes)),
            })
            .is_err()
            {
                break 'capture;
            }
            status = Instant::now();
        }
    }
    // Never sample the replacement window or leave a WASAPI stream active
    // while draining the encoder, remuxing or verifying a completed file.
    video.close_capture();
    drop((mic, audio, discord, mixer));
    if timeline.saving() {
        for s in video.finish(last_elapsed).map_err(|_| Failure::Video)? {
            ring.append(s, timeline.keep_since(last_elapsed));
        }
        while let Some(cut) = timeline.due(ring.end(), true) {
            match ring.extract(cut, session, wall_ms) {
                Ok(job) => writer.queue(job)?,
                Err(error) => {
                    let _ = reply(Reply::Failed { session, error });
                }
            }
        }
    } else {
        drop(video)
    }
    drop(ring);
    writer.close();
    writer.report(session, &mut reply)
}

#[test]
fn two_confirmed_actions_and_a_replay_publish_one_decoded_clip() {
    use ngine_core::game::{Action, Input, Payload, Router, Source};
    use ngine_core::moments::{Config, feed::Feed};
    let root = tempfile::tempdir().unwrap();
    let _runtime = video::Runtime::new().unwrap();
    let mut game = Game::from_window(&Window {
        hwnd: 10,
        pid: 1,
        started: 1,
        path: root.path().join("Any new game.exe"),
        class: "synthetic".into(),
        title: String::new(),
    });
    game.folder = root.path().join("video");
    game.sound = true;
    game.after = 1;
    library::configure(
        root.path(),
        &Config {
            games: vec![game.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    let mut ring = Ring::default();
    let mut timeline = Timeline::new(game.before, game.after);
    let key = "@1.1/any new game";
    let mut router = Router::default();
    let mut feed = Feed::default();
    let start = Instant::now();
    for (id, at_ms) in [(81, 600), (82, 1350), (81, 1900)] {
        let now = start + Duration::from_millis(at_ms);
        for (source, topic) in [
            (Source::GameSense, "PLAYER_KILL"),
            (Source::Chroma, "kill"),
            (Source::Lightsync, "player.kill"),
        ] {
            router
                .ingest(
                    Input {
                        game: key.into(),
                        source,
                        stream: 0,
                        payload: Payload::Update {
                            level: None,
                            frame: None,
                        },
                    },
                    now,
                    Duration::from_secs(3),
                )
                .unwrap();
            let before = router.latest_event_id();
            router
                .actions(
                    key,
                    source,
                    vec![Action {
                        match_id: "round".into(),
                        topic: topic.into(),
                        id,
                    }],
                    now,
                )
                .unwrap();
            feed.begin(key, router.session(), at_ms);
            for event in router.events_after(before) {
                feed.append(event.event_id, &event.topic, 0);
            }
            // Repeat the full IPC tail to exercise the recorder's own guard.
            for marker in &feed.items {
                timeline.push(marker.clone());
            }
        }
    }
    for s in video::tests::synthetic_segments(true).unwrap() {
        ring.append(Arc::into_inner(s).unwrap(), 0);
    }
    let cut = timeline.due(ring.end(), false).unwrap();
    let job = ring.extract(cut, 57, 1000).unwrap();
    let mut writer = Writer::new(root.path(), &game);
    writer.queue(job).unwrap();
    drop(ring);
    writer.close();
    let mut ids = Vec::new();
    writer
        .report(57, &mut |reply| {
            let Reply::ClipSaved { session: 57, id } = reply else {
                panic!("unexpected reply")
            };
            ids.push(id);
            Ok(())
        })
        .unwrap();
    let items = library::list(root.path()).unwrap();
    assert_eq!(items.len(), 1);
    let clip = &items[0];
    assert_eq!(ids.as_slice(), std::slice::from_ref(&clip.id));
    assert_eq!(
        clip.markers
            .iter()
            .map(|m| (m.event_id, m.at_ms))
            .collect::<Vec<_>>(),
        [(1, 600), (2, 1350)]
    );
    assert!(
        clip.markers
            .iter()
            .all(|m| m.router_session == router.session() && m.topic() == Some("player.kill"))
    );
    assert_eq!(clip.duration_ms, 2900);
    assert_eq!(clip.tracks, game.tracks());
    assert!(clip.movie.is_file() && clip.bytes > 100);
    assert_eq!(image::image_dimensions(&clip.poster).unwrap(), (320, 240));
    assert!(!timeline.saving());
}
