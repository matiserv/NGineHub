//! Only new router decisions for the approved foreground process may enter
//! this queue. The IPC consumer cannot choose a target or send commands.
use super::{Kind, Marker, tick_ms};
use crate::ipc;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const CHANNEL: &str = "NGineHub.Moments.Actions.v2";
const LEASE_MS: u64 = 1500;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Feed {
    pub game_key: String,
    pub router_session: u64,
    pub updated: u64,
    pub items: Vec<Marker>,
}

impl Feed {
    /// The caller has just received a live reply. Source::request resets the
    /// feed on lease loss, even when the same window comes back. An event-only
    /// SDK can stay quiet for minutes between two actions in that lease.
    pub(super) fn recognized(&self, key: &str, now: u64) -> bool {
        self.game_key == key && self.updated > 0 && self.updated <= now
    }

    pub fn connected(&self, key: &str, now: u64) -> bool {
        self.recognized(key, now) && now - self.updated < LEASE_MS
    }

    pub fn begin(&mut self, game_key: &str, router_session: u64, now: u64) {
        if self.router_session != router_session || self.game_key != game_key {
            self.items.clear();
            self.game_key = game_key.into();
            self.router_session = router_session;
        }
        self.updated = now;
    }

    pub fn append(&mut self, event_id: u64, topic: &str, age_ms: u64) {
        use crate::game::Trigger;
        let kind = match Trigger::topic(topic) {
            Trigger::Kill => Kind::Kill,
            Trigger::Death => Kind::Death,
            Trigger::Assist => Kind::Assist,
            Trigger::Any
                if topic.strip_prefix("player.").is_some_and(|action| {
                    !action.is_empty()
                        && !matches!(action, "test" | "preview" | "color" | "rgb" | "heartbeat")
                }) =>
            {
                Kind::Other
            }
            _ => return,
        };
        if event_id == 0
            || self
                .items
                .last()
                .is_some_and(|last| last.event_id >= event_id)
        {
            return;
        }
        if self.items.len() >= 64 {
            self.items.remove(0);
        }
        self.items.push(Marker {
            at_ms: self.updated.saturating_sub(age_ms),
            kind,
            event_id,
            router_session: self.router_session,
            custom_topic: (kind == Kind::Other).then(|| topic.to_owned()),
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub game_key: String,
    pub hwnd: isize,
}

pub(super) fn window_key(w: &ngine_platform::moments::Window) -> String {
    crate::game::identity::Process {
        pid: w.pid,
        started: w.started,
        exe: w
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    }
    .game_key()
}

impl Target {
    fn approved() -> Option<Self> {
        let w = ngine_platform::moments::active()?;
        let cfg = super::library::load(&super::data_root().ok()?).ok()?;
        cfg.games.iter().find(|g| g.matches(&w) && g.automatic())?;
        Some(Self {
            game_key: window_key(&w),
            hwnd: w.hwnd,
        })
    }
}

#[derive(Default)]
pub struct Source {
    pub feed: Feed,
    target: Option<Target>,
    generation: u64,
    requested: Option<Instant>,
}

impl Source {
    pub fn target(&self) -> Option<&Target> {
        self.requested
            .filter(|t| t.elapsed() < Duration::from_millis(LEASE_MS))?;
        self.target.as_ref()
    }

    pub fn sdk_session(&self, game: &str) -> Option<u64> {
        let target = self.target()?;
        (target.game_key == game).then_some(self.generation)
    }

    pub fn request(&mut self, target: Option<Target>) -> (bool, Feed) {
        let start = self.target() != target.as_ref() || self.target != target;
        if start {
            self.feed = Feed::default();
            self.target = target;
            self.generation = self.generation.wrapping_add(1);
        }
        self.requested = Some(Instant::now());
        (start, self.feed.clone())
    }
}

/// A read-only local endpoint with no clip controls or filesystem access.
pub fn serve(mut read: impl FnMut(Option<Target>) -> Option<Feed> + Send + 'static) {
    let Ok(server) = ipc::Server::bind_to(CHANNEL) else {
        return;
    };
    std::thread::spawn(move || {
        while let Ok((tx, _rx)) = server.accept() {
            let Some(feed) = read(Target::approved()) else {
                break;
            };
            if let Ok(line) = ipc::encode(&feed) {
                let _ = tx.reply_until(&line, Instant::now() + Duration::from_millis(80));
            }
        }
    });
}

pub(super) fn poll() -> Option<Feed> {
    ipc::request_until(CHANNEL, Instant::now() + Duration::from_millis(35)).ok()
}

/// Cursor for one approved foreground window. IPC retries replay the same
/// tail. Never send earlier actions from another process or from before Start.
#[derive(Default)]
pub struct Sequence {
    current: Option<(u64, u64)>,
    retired: Vec<u64>,
}

impl Sequence {
    /// A restart can reuse event numbers. Never reopen a retired session
    /// when a delayed packet arrives. Fail closed after repeated churn.
    pub fn accept(&mut self, mark: &Marker) -> bool {
        if mark.event_id == 0 {
            return false;
        }
        if let Some((session, last)) = self.current {
            if session == mark.router_session {
                if mark.event_id <= last {
                    return false;
                }
            } else {
                if self.retired.len() >= 64 || self.retired.contains(&mark.router_session) {
                    return false;
                }
                self.retired.push(session);
            }
        }
        self.current = Some((mark.router_session, mark.event_id));
        true
    }
}

#[derive(Default)]
pub(super) struct Cursor(Sequence);

impl Cursor {
    pub fn take(&mut self, feed: &Feed, key: &str, epoch: u64) -> Vec<Marker> {
        self.at(feed, key, epoch, tick_ms())
    }

    fn at(&mut self, feed: &Feed, key: &str, epoch: u64, now: u64) -> Vec<Marker> {
        if !feed.connected(key, now) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for mark in &feed.items {
            if mark.router_session != feed.router_session
                || mark.kind == Kind::Manual
                || mark.at_ms < epoch
                || mark.at_ms > now
                || now - mark.at_ms > 5000
                || !self.0.accept(mark)
            {
                continue;
            }
            out.push(Marker {
                at_ms: mark.at_ms - epoch,
                ..mark.clone()
            });
        }
        out
    }
}

#[test]
fn quiet_game_retains_automatic_mode_but_stale_events_are_not_replayed() {
    let target = Some(Target {
        game_key: "arena".into(),
        hwnd: 1,
    });
    let mut source = Source::default();
    let mut cursor = Cursor::default();
    let (_, empty) = source.request(target.clone());
    assert!(!empty.recognized("arena", 1000));
    source.feed.begin("arena", 5, 1000);
    source.feed.append(1, "player.kill", 0);
    let (_, quiet) = source.request(target.clone());
    assert!(quiet.recognized("arena", 4000));
    assert!(!quiet.recognized("other", 4000));
    assert!(cursor.at(&quiet, "arena", 900, 4000).is_empty());
    source.requested = Some(Instant::now() - Duration::from_secs(2));
    let (renewed, feed) = source.request(target);
    assert!(renewed);
    assert!(!feed.recognized("arena", 4000));
    assert!(feed.items.is_empty());
}

#[test]
fn custom_actions_keep_their_topic_and_session_across_retries() {
    let mut c = Cursor::default();
    let mut f = Feed::default();
    f.begin("arena", 12, 1500);
    for rejected in [
        "test",
        "player.test",
        "color",
        "player.",
        "player.preview",
        "player.rgb",
    ] {
        f.append(1, rejected, 0);
    }
    assert!(f.items.is_empty());
    f.append(12, "player.goal", 20);
    let offers = c.at(&f, "arena", 1000, 1520);
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].topic(), Some("player.goal"));
    let first = f.clone();
    f.begin("arena", 13, 1600);
    f.append(1, "player.goal", 0);
    assert_eq!(c.at(&f, "arena", 1000, 1630).len(), 1);
    assert!(c.at(&first, "arena", 1000, 1650).is_empty());
}

#[test]
fn same_tail_reconnect_and_prior_windows_never_duplicate_markers() {
    let mut c = Cursor::default();
    let mut f = Feed::default();
    f.begin("old", 100, 900);
    f.append(70, "player.kill", 0);
    assert!(c.at(&f, "new", 600, 930).is_empty());
    f.begin("new", 100, 1000);
    f.append(71, "player.kill", 200);
    f.append(72, "player.kill", 35);
    f.append(73, "player.assist", 0);
    f.append(73, "player.assist", 0);
    f.append(74, "color", 0);
    let result = c.at(&f, "new", 900, 1100);
    assert_eq!(
        result
            .iter()
            .map(|m| (m.event_id, m.at_ms))
            .collect::<Vec<_>>(),
        [(72, 65), (73, 100)]
    );
    assert!(c.at(&f, "new", 900, 1200).is_empty());
    assert!(c.at(&f, "new", 900, 4000).is_empty());
}
