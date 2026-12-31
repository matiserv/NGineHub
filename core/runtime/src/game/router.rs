//! One owner serializes all inputs before publishing to devices or event consumers.
mod receipts;
use super::{
    EventStats, Frame, Outcome, Rules, Source, Trigger, executable,
    stats::{Batch, Metrics},
};
use anyhow::{Result, ensure};
use receipts::Receipts;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

pub struct Input {
    pub source: Source,
    pub game: String,
    pub stream: u64,
    pub payload: Payload,
}

pub enum Payload {
    Frame(Frame),
    /// A complete projection, including the absence of a previously removed field.
    Snapshot {
        level: Option<f32>,
        frame: Option<Frame>,
    },
    Update {
        level: Option<f32>,
        frame: Option<Frame>,
    },
    Heartbeat,
    Stop,
}

/// Optional replay protection for cooperating writers. Stock SDKs need no such key.
#[derive(Clone, Debug, Hash, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub match_id: String,
    pub topic: String,
    pub id: u64,
}

impl Action {
    pub fn normalized(mut self) -> Result<Self> {
        ensure!(token(&self.match_id), "invalid match_id");
        self.topic = normalize_topic(self.topic)?;
        Ok(self)
    }
}

/// A topic alone is enough. An explicit replay key must be complete.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Report {
    Scoped {
        match_id: String,
        topic: String,
        id: u64,
        player: String,
        namespace: String,
    },
    Keyed(Action),
    Pulse {
        topic: String,
    },
}

impl Report {
    pub fn normalized(self) -> Result<Self> {
        match self {
            Self::Scoped {
                match_id,
                topic,
                id,
                player,
                namespace,
            } => {
                ensure!(
                    token(&match_id) && token(&player) && token(&namespace),
                    "invalid action scope"
                );
                Ok(Self::Scoped {
                    match_id,
                    topic: normalize_topic(topic)?,
                    id,
                    player,
                    namespace,
                })
            }
            Self::Keyed(action) => Ok(Self::Keyed(action.normalized()?)),
            Self::Pulse { topic } => Ok(Self::Pulse {
                topic: normalize_topic(topic)?,
            }),
        }
    }

    fn key(&self) -> Option<Action> {
        match self {
            Self::Pulse { .. } => None,
            Self::Keyed(k) => Some(k.clone()),
            Self::Scoped {
                match_id,
                topic,
                id,
                player,
                namespace,
            } => Some(Action {
                match_id: format!("{namespace}/{player}/{match_id}"),
                topic: topic.clone(),
                id: *id,
            }),
        }
    }

    fn namespace(&self) -> Option<&str> {
        match self {
            Self::Pulse { .. } => None,
            Self::Keyed(_) => Some(""),
            Self::Scoped { namespace, .. } => Some(namespace),
        }
    }

    fn topic(&self) -> &str {
        match self {
            Self::Keyed(action) => &action.topic,
            Self::Pulse { topic } | Self::Scoped { topic, .. } => topic,
        }
    }
}

fn normalize_topic(mut topic: String) -> Result<String> {
    ensure!(token(&topic), "invalid topic");
    topic.make_ascii_lowercase();
    match topic.as_str() {
        "kill" | "player_kill" | "player-kill" => topic = Trigger::KILL.into(),
        "death" | "player_death" | "player-death" => topic = Trigger::DEATH.into(),
        "assist" | "player_assist" | "player-assist" => topic = Trigger::ASSIST.into(),
        _ => {}
    }
    Ok(topic)
}

fn token(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn game_key(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

pub fn valid_name(name: &str) -> bool {
    !game_key(name).is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
}

#[derive(Clone, Debug, Serialize)]
pub struct GameEvent {
    pub event_id: u64,
    pub topic: String,
    pub elapsed_ms: u64,
    #[serde(skip)]
    pub game_id: String,
    #[serde(skip)]
    pub session_id: u64,
    #[serde(skip)]
    pub source: Source,
}

#[derive(Default)]
pub(super) struct Reading {
    pub level: Option<f32>,
    pub frame: Option<Frame>,
}

struct Stream {
    game: String,
    source: Source,
    stream: u64,
    expires: Instant,
    reading: Reading,
    /// Only a live, verified match reader can claim this priority. An SDK's
    /// title, level or JSON field cannot opt into the trusted reader lane.
    match_reader: Option<&'static str>,
}

struct Owner {
    source: Source,
    namespace: Option<String>,
    last_id: u64,
}

#[derive(Clone)]
struct Flash {
    game: String,
    source: Source,
    until: Instant,
    id: u64,
    sources: u8,
}

struct History {
    last: Instant,
    ids: HashMap<Action, u64>,
    owners: HashMap<String, Owner>,
}

/// Events are kept separately from replaceable visual samples. Retain the identity
/// ledger across a reconnect, including after the last stream has disconnected.
pub struct Router {
    streams: Vec<Stream>,
    // Ephemeral picker suggestions, never used for session selection.
    recent: VecDeque<super::Title>,
    foreground: String,
    selected: String,
    history: HashMap<String, History>,
    lighting: Option<(String, Source, u64)>,
    epoch: Instant,
    session: u64,
    next: u64,
    events: VecDeque<GameEvent>,
    flashes: [Option<Flash>; 4],
    rules: Rules,
    metrics: Metrics,
    receipts: Option<Result<Receipts>>,
}

impl Default for Router {
    fn default() -> Self {
        Self {
            streams: Vec::new(),
            recent: VecDeque::new(),
            foreground: String::new(),
            selected: String::new(),
            history: HashMap::new(),
            lighting: None,
            epoch: Instant::now(),
            session: getrandom::u64().unwrap_or_default() & ((1 << 53) - 1),
            next: 1,
            events: VecDeque::new(),
            flashes: Default::default(),
            rules: Rules::default(),
            metrics: Metrics::default(),
            receipts: None,
        }
    }
}

impl Router {
    /// Called once by the server before it starts accepting traffic. A damaged
    /// checkpoint blocks new keyed actions, never ordinary frames or levels.
    pub fn enable_recovery(&mut self, path: std::path::PathBuf) {
        if self.receipts.is_none() && self.next == 1 {
            self.receipts = Some(Receipts::open(path).map(|(book, next)| {
                self.next = next;
                book
            }));
        }
    }

    pub fn configure(&mut self, rules: Rules, now: Instant) {
        if self.rules != rules {
            if !rules.enabled() {
                self.recent.clear();
            }
            if self.rules.enabled() != rules.enabled() {
                self.metrics = Metrics::default();
            }
            self.rules = rules;
            self.release_owners();
            self.refresh(now);
        }
    }

    fn expire_history(&mut self, now: Instant) {
        self.history.retain(|k, v| {
            now.saturating_duration_since(v.last) < Duration::from_secs(600)
                || self.streams.iter().any(|s| s.game == *k && s.expires > now)
        });
    }

    pub fn foreground(&mut self, exe: Option<&str>, now: Instant) {
        self.foreground = super::identity::executable_key(exe.unwrap_or_default());
        // A separate opt-in API can be discoverable before it has an SDK
        // stream. Never list arbitrary applications just because they had focus.
        let title = super::Title::from(self.foreground.as_str());
        if title.reads_league(Source::Auto) {
            self.remember(title);
        }
        self.refresh(now);
    }

    fn remember(&mut self, title: super::Title) {
        if !self.rules.enabled() || title.as_str().is_empty() || self.recent.front() == Some(&title)
        {
            return;
        }
        self.recent.retain(|t| *t != title);
        self.recent.truncate(super::MAX_TITLES - 1);
        self.recent.push_front(title);
    }

    fn refresh(&mut self, now: Instant) {
        let before = self.streams.len();
        self.streams.retain(|s| s.expires > now);
        if self.streams.len() != before {
            self.release_owners();
        }
        let selected = self.selected(now).unwrap_or_default();
        if self.selected != selected {
            self.selected = selected.to_owned();
        }
        // Pin the first real picture. Merely connecting, sending a level or
        // refreshing a second SDK's frame must never steal a running animation.
        let winner = self.picture_stream(now);
        if !winner.is_some_and(|s| self.is_primary(s)) {
            self.lighting = winner.map(|s| (s.game.clone(), s.source, s.stream));
        }
        for flash in &mut self.flashes {
            if flash.as_ref().is_some_and(|f| {
                f.until <= now
                    || f.game != self.selected
                    || !self.rules.accepts(&f.game, f.source)
                    || !self
                        .streams
                        .iter()
                        .any(|s| s.source == f.source && s.game == f.game)
            }) {
                *flash = None;
            }
        }
    }

    fn release_owners(&mut self) {
        for (game, history) in &mut self.history {
            history.owners.retain(|_, owner| {
                (self.rules.accepts(game, owner.source) || self.rules.records(game))
                    && self
                        .streams
                        .iter()
                        .any(|s| s.game == *game && s.source == owner.source)
            });
        }
    }

    fn is_primary(&self, stream: &Stream) -> bool {
        self.lighting.as_ref().is_some_and(|(name, source, id)| {
            *source == stream.source && *id == stream.stream && *name == stream.game
        })
    }

    fn picture_stream(&self, now: Instant) -> Option<&Stream> {
        let game = self.selected(now)?;
        self.streams
            .iter()
            .filter(|s| {
                s.game == game
                    && s.expires > now
                    && s.reading.frame.is_some()
                    && self.rules.accepts(game, s.source)
            })
            .min_by_key(|s| !self.is_primary(s))
    }

    /// The one full-color output of Auto, also used to select the shared-memory lane.
    pub fn lighting(&self, now: Instant) -> Option<(Source, &Frame)> {
        let stream = self.picture_stream(now)?;
        Some((stream.source, stream.reading.frame.as_ref()?))
    }

    pub fn selected(&self, now: Instant) -> Option<&str> {
        self.streams
            .iter()
            .filter(|s| s.expires > now && self.rules.accepts(&s.game, s.source))
            .min_by_key(|s| {
                (
                    executable(&s.game) != self.foreground,
                    s.game != self.selected,
                )
            })
            .map(|s| s.game.as_str())
    }

    /// Dedicated GameSense output remains independent of shared RGB title filters.
    pub fn local_gamesense(&self, now: Instant) -> Option<&str> {
        self.streams
            .iter()
            .filter(|s| s.source == Source::GameSense && s.expires > now)
            .min_by_key(|s| {
                (
                    executable(&s.game) != self.foreground,
                    s.game != self.selected,
                )
            })
            .map(|s| s.game.as_str())
    }

    /// Local GameSense listeners can coexist with a shared profile restricted
    /// to another SDK. Only a source requested for this title may own actions.
    pub fn accepts(&self, game: &str, source: Source) -> bool {
        self.rules.accepts(&game_key(game), source)
    }

    pub fn accepts_action(&self, game: &str, source: Source, now: Instant) -> bool {
        (self.rules.records(game)
            && self
                .streams
                .iter()
                .any(|s| s.game == game && s.source == source && s.expires > now))
            || (self.accepts(game, source) && self.selected(now) == Some(game))
    }

    pub fn latest_event_id(&self) -> u64 {
        self.next - 1
    }

    /// Last active session if there are no streams. Never substitute another
    /// game's statistics for a connected game which has only sent RGB.
    pub fn event_stats(&self, now: Instant) -> Option<&EventStats> {
        self.metrics.snapshot(self.selected(now), now)
    }

    /// Only the optional JSON bridge restarts on a change to the API mask.
    /// The LGS pipe uses a disjoint stream namespace (high bit set).
    pub fn remove_bridge(&mut self, now: Instant) {
        self.streams
            .retain(|s| s.source != Source::Lightsync || s.stream >= (1 << 63));
        self.release_owners();
        self.refresh(now);
    }

    pub fn remove(&mut self, source: Source, now: Instant) {
        self.streams.retain(|s| s.source != source);
        self.release_owners();
        self.refresh(now);
    }

    pub fn ingest(&mut self, input: Input, now: Instant, ttl: Duration) -> Result<()> {
        let Input {
            source,
            game,
            stream,
            payload,
        } = input;
        ensure!(
            source != Source::Auto && valid_name(&game),
            "invalid source or game"
        );
        let game = game_key(&game);
        let expires = now + ttl.min(Duration::from_secs(60));
        self.refresh(now);
        let slot = self
            .streams
            .iter()
            .position(|s| s.game == game && s.source == source && s.stream == stream);
        match payload {
            Payload::Stop => {
                if let Some(i) = slot {
                    self.streams.remove(i);
                    self.release_owners();
                }
            }
            Payload::Heartbeat => {
                if let Some(i) = slot {
                    self.streams[i].expires = expires;
                }
            }
            packet => {
                let replace = matches!(packet, Payload::Snapshot { .. });
                let (level, frame) = match packet {
                    Payload::Frame(f) => (None, Some(f)),
                    Payload::Snapshot { level, frame } | Payload::Update { level, frame } => {
                        (level, frame)
                    }
                    _ => unreachable!(),
                };
                ensure!(
                    level.is_none_or(|v| (0.0..=1.0).contains(&v)),
                    "invalid level"
                );
                let target = if let Some(i) = slot {
                    &mut self.streams[i]
                } else {
                    ensure!(self.streams.len() < 96, "too many active streams");
                    // Expire disconnected histories before inserting a new stream.
                    // Otherwise reconnecting the same game would keep its old IDs forever.
                    self.expire_history(now);
                    self.remember(super::Title::from(executable(&game)));
                    self.streams.push(Stream {
                        game,
                        source,
                        stream,
                        expires,
                        reading: Reading::default(),
                        match_reader: None,
                    });
                    self.streams.last_mut().unwrap()
                };
                target.expires = expires;
                if replace || level.is_some() {
                    target.reading.level = level;
                }
                if replace || frame.is_some() {
                    target.reading.frame = frame;
                }
            }
        }
        self.refresh(now);
        Ok(())
    }

    pub fn actions(
        &mut self,
        game: &str,
        source: Source,
        actions: Vec<Action>,
        now: Instant,
    ) -> Result<Vec<u64>> {
        self.reports(
            game,
            source,
            actions.into_iter().map(Report::Keyed).collect(),
            now,
        )
    }

    /// For an unkeyed topic, only one producer may advance the sequence.
    /// Other producers observe the current receipt without restarting the flash.
    /// No time debounce: two quick pulses from the owner are two occurrences.
    pub fn reports(
        &mut self,
        game: &str,
        source: Source,
        actions: Vec<Report>,
        now: Instant,
    ) -> Result<Vec<u64>> {
        self.accept(game, source, actions, now, None)
    }

    pub fn match_actions(
        &mut self,
        game: &str,
        stream: u64,
        adapter: Option<&'static str>,
        actions: Vec<Action>,
        now: Instant,
    ) -> Result<Vec<u64>> {
        ensure!(adapter.is_some() || actions.is_empty(), "unverified match");
        let current = self
            .streams
            .iter_mut()
            .find(|s| {
                s.source == Source::Ngine && s.game == game && s.stream == stream && s.expires > now
            })
            .ok_or_else(|| anyhow::anyhow!("missing match stream"))?;
        current.match_reader = adapter;
        self.accept(
            game,
            Source::Ngine,
            actions.into_iter().map(Report::Keyed).collect(),
            now,
            adapter,
        )
    }

    fn match_reader(&self, game: &str, now: Instant) -> Option<&'static str> {
        self.streams
            .iter()
            .filter(|s| s.game == game && s.expires > now)
            .find_map(|s| s.match_reader)
    }

    fn accept(
        &mut self,
        game: &str,
        source: Source,
        actions: Vec<Report>,
        now: Instant,
        from_api: Option<&'static str>,
    ) -> Result<Vec<u64>> {
        let started = Instant::now();
        ensure!(
            valid_name(game) && source != Source::Auto,
            "invalid source or game"
        );
        let game = game_key(game);
        if actions.is_empty() {
            return Ok(Vec::new());
        }
        ensure!(
            self.selected(now) == Some(game.as_str()) || self.accepts_action(&game, source, now),
            "game not active"
        );
        let count = actions.len();
        let trigger = if count == 1 {
            Trigger::topic(actions[0].topic())
        } else {
            Trigger::Any
        };
        let mut batch = Batch::new(source);
        let result = self.decide(&game, source, actions, now, from_api, &mut batch);
        let elapsed = started.elapsed();
        if result.is_err() {
            batch.reject(count, trigger);
        }
        self.metrics.record(&game, now, elapsed, batch);
        result
    }

    fn decide(
        &mut self,
        game: &str,
        source: Source,
        actions: Vec<Report>,
        now: Instant,
        from_api: Option<&'static str>,
        batch: &mut Batch,
    ) -> Result<Vec<u64>> {
        let actions = actions
            .into_iter()
            .map(Report::normalized)
            .collect::<Result<Vec<_>>>()?;
        self.expire_history(now);
        let reader = self.match_reader(game, now);
        ensure!(
            self.history.len() < 16 || self.history.contains_key(game),
            "too many games with actions"
        );
        let history = self
            .history
            .entry(game.to_owned())
            .or_insert_with(|| History {
                last: now,
                ids: HashMap::new(),
                owners: HashMap::new(),
            });
        let topics = actions
            .iter()
            .map(Report::topic)
            .filter(|topic| !history.owners.contains_key(*topic))
            .collect::<std::collections::HashSet<_>>();
        ensure!(
            history.owners.len() + topics.len() <= 8192,
            "too many topics"
        );
        let mut ids = Vec::with_capacity(actions.len());
        let mut fresh = HashMap::new();
        let mut accepted = Vec::new();
        let mut duplicates = Vec::new();
        for report in actions {
            let topic = report.topic().to_owned();
            let trigger = Trigger::topic(&topic);
            let mut preferred = self.rules.preference(game, trigger);
            let api_only = reader.is_some()
                && trigger != Trigger::Any
                && matches!(preferred, Source::Auto | Source::Ngine);
            if api_only {
                preferred = Source::Ngine;
            }
            let mut key = report.key();
            if let (Some(adapter), Some(key)) = (from_api, &mut key) {
                key.match_id.insert_str(0, &format!("@{adapter}/"));
            }
            // A suppressed receipt belongs to the standby input only. Otherwise
            // a standby's early copy could suppress the genuine owner's next ID.
            let standby = key.as_ref().map(|action| Action {
                match_id: format!("@{}/{}", source as u8, action.match_id),
                ..action.clone()
            });
            let lookup = |action: &Action| {
                history
                    .ids
                    .get(action)
                    .or_else(|| fresh.get(action))
                    .copied()
                    .or_else(|| self.receipts.as_ref()?.as_ref().ok()?.lookup(game, action))
            };
            if let Some(id) = standby.as_ref().and_then(lookup) {
                batch.note(trigger, Outcome::Duplicate, id);
                ids.push(id);
                continue;
            }
            let owner = history.owners.get(&topic);
            let suppressed = !(self.rules.accepts(game, source) || self.rules.records(game))
                || (preferred != Source::Auto && source != preferred)
                || (api_only && from_api != reader)
                || (preferred == Source::Auto
                    && owner.is_some_and(|o| {
                        o.source != source
                            && (o.namespace.is_none()
                                || o.namespace.as_deref() != report.namespace())
                    }));
            if let Some(action) = &key
                && let Some(id) = lookup(action)
            {
                if !suppressed {
                    duplicates.push(id);
                }
                batch.note(trigger, Outcome::Duplicate, id);
                ids.push(id);
                continue;
            }
            if suppressed {
                let id = owner.map_or(0, |owner| owner.last_id);
                if id != 0
                    && let Some(alias) = standby
                {
                    fresh.insert(alias, id);
                }
                batch.note(trigger, Outcome::Standby, id);
                ids.push(id);
                continue;
            }
            let event_id = self.next + accepted.len() as u64;
            if let Some(action) = key {
                fresh.insert(action, event_id);
            }
            batch.note(trigger, Outcome::Accepted, event_id);
            ids.push(event_id);
            accepted.push((
                topic,
                trigger,
                report.namespace().map(str::to_owned),
                event_id,
            ));
        }
        ensure!(
            history.ids.len() + fresh.len() <= 8192,
            "event history full"
        );
        if !fresh.is_empty()
            && let Some(book) = &mut self.receipts
        {
            book.as_mut()
                .map_err(|e| anyhow::anyhow!("event recovery unavailable: {e}"))?
                .persist(game, &fresh)?;
        }
        history.last = now;
        history.ids.extend(fresh);
        for f in self.flashes.iter_mut().flatten() {
            if f.until > now && duplicates.contains(&f.id) {
                f.sources |= source.mask();
            }
        }
        self.next += accepted.len() as u64;
        for (topic, trigger, namespace, event_id) in accepted {
            history.owners.insert(
                topic.clone(),
                Owner {
                    source,
                    namespace,
                    last_id: event_id,
                },
            );
            if self.events.len() == 256 {
                self.events.pop_front();
            }
            self.events.push_back(GameEvent {
                session_id: self.session,
                game_id: super::Title::from(executable(game)).as_str().to_owned(),
                source,
                event_id,
                topic,
                elapsed_ms: now.saturating_duration_since(self.epoch).as_millis() as u64,
            });
            if !self.rules.accepts(game, source) || game != self.selected {
                continue;
            }
            let flash = Flash {
                game: game.to_owned(),
                source,
                until: now + Duration::from_millis(350),
                id: event_id,
                sources: source.mask(),
            };
            if trigger != Trigger::Any {
                self.flashes[trigger as usize] = Some(flash.clone());
            }
            self.flashes[0] = Some(flash);
        }
        Ok(ids)
    }

    /// Legacy v1 projection of the same selected game.
    pub fn level(&self, now: Instant) -> Option<(f32, Duration)> {
        [Source::Ngine, Source::GameSense]
            .into_iter()
            .find_map(|source| self.meter(source, now))
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    pub fn events_after(&self, after: u64) -> impl Iterator<Item = &GameEvent> {
        self.events.iter().filter(move |e| e.event_id > after)
    }

    pub fn gap(&self, after: u64) -> bool {
        after.saturating_add(1) < self.events.front().map_or(self.next, |e| e.event_id)
    }

    pub(super) fn meter(&self, source: Source, now: Instant) -> Option<(f32, Duration)> {
        let game = self.selected(now)?;
        if !self.rules.accepts(game, source) {
            return None;
        }
        self.streams
            .iter()
            .filter(|s| {
                s.game == game && s.source == source && s.expires > now && s.reading.level.is_some()
            })
            .min_by_key(|s| s.stream != u64::MAX - 1)
            .map(|s| (s.reading.level.unwrap(), s.expires - now))
    }

    #[cfg(any(windows, test))]
    pub(super) fn reading(&self, source: Source, now: Instant) -> Option<(&Reading, Duration)> {
        let game = self.selected(now)?;
        if !self.rules.accepts(game, source) {
            return None;
        }
        let s = self
            .streams
            .iter()
            .filter(|s| s.game == game && s.source == source && s.expires > now)
            .min_by_key(|s| (!self.is_primary(s), s.reading.frame.is_none()))?;
        Some((&s.reading, s.expires - now))
    }

    #[cfg(test)]
    fn flash(&self, now: Instant) -> Option<(Source, Duration, u64)> {
        self.pulse(Trigger::Any, now)
            .map(|(s, d, id, _)| (s, d, id))
    }

    #[cfg(any(windows, test))]
    pub(super) fn pulse(
        &self,
        trigger: Trigger,
        now: Instant,
    ) -> Option<(Source, Duration, u64, u8)> {
        let f = self.flashes[trigger as usize].as_ref()?;
        (f.until > now && self.selected(now)? == f.game)
            .then(|| (f.source, f.until - now, f.id, f.sources))
    }

    #[cfg(windows)]
    pub(super) fn titles(&self, now: Instant) -> impl Iterator<Item = &str> {
        self.streams
            .iter()
            .filter(move |s| s.expires > now)
            .map(|s| executable(&s.game))
            .chain(self.recent.iter().map(super::Title::as_str))
    }

    #[cfg(windows)]
    pub(super) fn authority(&self, trigger: Trigger, now: Instant) -> Source {
        let Some(game) = self.selected(now) else {
            return Source::Auto;
        };
        let preferred = self.rules.preference(game, trigger);
        if preferred != Source::Auto {
            return preferred;
        }
        if trigger != Trigger::Any && self.match_reader(game, now).is_some() {
            return Source::Ngine;
        }
        self.history
            .get(game)
            .and_then(|h| match trigger {
                Trigger::Any => h.owners.values().max_by_key(|owner| owner.last_id),
                Trigger::Kill => h.owners.get("player.kill"),
                Trigger::Death => h.owners.get("player.death"),
                Trigger::Assist => h.owners.get("player.assist"),
            })
            .map_or(Source::Auto, |owner| owner.source)
    }
}

#[cfg(test)]
mod tests;
