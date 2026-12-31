//! Diagnostics for action batches. These never decide ownership or replay.
//! Keep only normalized triggers, local IDs and durations. No SDK payloads,
//! player identifiers, paths, or producer-supplied free-form topics.
use super::{Source, Title, Trigger, executable};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub(super) const RECENT: usize = 4;
pub(super) const SAMPLES: usize = 128;
const SESSIONS: usize = 16;
const KEEP: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Outcome {
    Accepted,
    Duplicate,
    Standby,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventRecord {
    pub event_id: u64,
    pub trigger: Trigger,
    pub source: Source,
    pub outcome: Outcome,
    pub latency_us: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventStats {
    pub game: Title,
    pub received: u64,
    pub accepted: u64,
    pub duplicates: u64,
    pub standby: u64,
    pub errors: u64,
    /// One timing per batch, even when it contains many actions.
    pub samples: u64,
    pub p50_us: u64,
    pub p95_us: u64,
    pub last_us: u64,
    /// Most recent first. Zero ID means no event was assigned.
    pub recent: Vec<EventRecord>,
}

/// Stage decisions until the entire batch has been validated and committed.
/// A failed checkpoint must not add "accepted" or "duplicate" entries.
pub(super) struct Batch {
    source: Source,
    accepted: u64,
    duplicates: u64,
    standby: u64,
    errors: u64,
    recent: VecDeque<EventRecord>,
}

impl Batch {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            accepted: 0,
            duplicates: 0,
            standby: 0,
            errors: 0,
            recent: VecDeque::with_capacity(RECENT),
        }
    }

    pub fn note(&mut self, trigger: Trigger, outcome: Outcome, event_id: u64) {
        match outcome {
            Outcome::Accepted => self.accepted += 1,
            Outcome::Duplicate => self.duplicates += 1,
            Outcome::Standby => self.standby += 1,
            Outcome::Error => self.errors += 1,
        }
        if self.recent.len() == RECENT {
            self.recent.pop_back();
        }
        self.recent.push_front(EventRecord {
            event_id,
            trigger,
            source: self.source,
            outcome,
            latency_us: 0,
        });
    }

    pub fn reject(&mut self, count: usize, trigger: Trigger) {
        self.accepted = 0;
        self.duplicates = 0;
        self.standby = 0;
        // A failed commit still has normalized triggers. Keep them visible,
        // without exposing the tentative IDs or counting a partial success.
        if self.recent.is_empty() {
            for _ in 0..count.min(RECENT) {
                self.note(trigger, Outcome::Error, 0);
            }
        } else {
            for row in &mut self.recent {
                row.event_id = 0;
                row.outcome = Outcome::Error;
            }
        }
        self.errors = count as u64;
    }
}

struct Window {
    key: String,
    last: Instant,
    snapshot: EventStats,
    times: [u64; SAMPLES],
    next: usize,
}

impl Window {
    fn new(game: &str, now: Instant) -> Self {
        Self {
            key: game.to_owned(),
            last: now,
            snapshot: EventStats {
                game: Title::from(executable(game)),
                recent: Vec::with_capacity(RECENT),
                ..Default::default()
            },
            times: [0; SAMPLES],
            next: 0,
        }
    }

    fn add(&mut self, batch: Batch, now: Instant, latency: Duration) {
        self.last = now;
        let stats = &mut self.snapshot;
        stats.accepted += batch.accepted;
        stats.duplicates += batch.duplicates;
        stats.standby += batch.standby;
        stats.errors += batch.errors;
        stats.received = stats.accepted + stats.duplicates + stats.standby + stats.errors;
        stats.last_us = latency.as_micros().min(u128::from(u64::MAX)) as u64;
        for mut record in batch.recent.into_iter().rev() {
            record.latency_us = stats.last_us;
            if stats.recent.len() == RECENT {
                stats.recent.pop();
            }
            stats.recent.insert(0, record);
        }
        self.times[self.next] = stats.last_us;
        self.next = (self.next + 1) % SAMPLES;
        stats.samples = (stats.samples + 1).min(SAMPLES as u64);
        // Nearest rank. Do this only when an action arrives, never per LED frame.
        let mut copy = self.times;
        let slice = &mut copy[..stats.samples as usize];
        slice.sort_unstable();
        stats.p50_us = slice[slice.len().div_ceil(2) - 1];
        stats.p95_us = slice[(slice.len() * 95).div_ceil(100) - 1];
    }
}

#[derive(Default)]
pub(super) struct Metrics(VecDeque<Box<Window>>);

impl Metrics {
    pub fn record(&mut self, game: &str, now: Instant, latency: Duration, batch: Batch) {
        let mut window = self
            .0
            .iter()
            .position(|w| w.key == game)
            .and_then(|i| self.0.remove(i))
            .filter(|w| now.saturating_duration_since(w.last) < KEEP)
            .unwrap_or_else(|| Box::new(Window::new(game, now)));
        window.add(batch, now, latency);
        self.0.truncate(SESSIONS - 1);
        self.0.push_front(window);
    }

    pub fn snapshot(&self, selected: Option<&str>, now: Instant) -> Option<&EventStats> {
        let window = match selected {
            Some(key) => self.0.iter().find(|w| w.key == key)?,
            None => self.0.front()?,
        };
        (now.saturating_duration_since(window.last) < KEEP).then_some(&window.snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_uses_a_bounded_window_of_batches_including_zero() {
        let now = Instant::now();
        let mut metrics = Metrics::default();
        for us in 0..=128 {
            let mut batch = Batch::new(Source::GameSense);
            batch.note(Trigger::Kill, Outcome::Accepted, us + 1);
            batch.note(Trigger::Kill, Outcome::Duplicate, us + 1);
            metrics.record("@1.9/one", now, Duration::from_micros(us), batch);
            if us == 0 {
                let d = metrics.snapshot(None, now).unwrap();
                assert_eq!((d.samples, d.p50_us, d.p95_us, d.last_us), (1, 0, 0, 0));
            }
        }
        let d = metrics.snapshot(Some("@1.9/one"), now).unwrap();
        assert_eq!(
            (d.samples, d.p50_us, d.p95_us, d.last_us),
            (128, 64, 122, 128)
        );
        assert_eq!((d.received, d.accepted, d.duplicates), (258, 129, 129));
        assert_eq!(d.game.as_str(), "one");
        assert_eq!(d.recent.len(), 4);
        assert_eq!(d.recent[0].outcome, Outcome::Duplicate);
        assert_eq!(d.recent[1].outcome, Outcome::Accepted);
        assert_eq!(d.recent[3].latency_us, 127);
        assert!(metrics.snapshot(Some("@1.10/one"), now).is_none());
        assert!(metrics.snapshot(None, now + KEEP).is_none());
    }

    #[test]
    fn a_new_session_cannot_inherit_the_last_games_reports() {
        let mut metrics = Metrics::default();
        let now = Instant::now();
        for i in 0..=SESSIONS {
            let mut batch = Batch::new(Source::Ngine);
            batch.note(Trigger::Assist, Outcome::Accepted, i as u64 + 1);
            metrics.record(&format!("@1.{i}/game"), now, Duration::ZERO, batch);
        }
        assert_eq!(metrics.0.len(), SESSIONS);
        assert!(metrics.snapshot(Some("@1.0/game"), now).is_none());
        assert_eq!(metrics.snapshot(None, now).unwrap().received, 1);
    }
}
