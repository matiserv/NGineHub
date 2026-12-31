use super::{AtomicU64, Mapping, NAME_WORDS, SeqCst, decode_source, read_name, write_name};
use crate::game::{
    EventRecord, EventStats, Outcome, Source, Trigger,
    stats::{RECENT, SAMPLES},
};
use windows::core::{HSTRING, PCWSTR};

const TITLE: usize = 11;
const ROWS: usize = TITLE + NAME_WORDS;
const WORDS: usize = ROWS + RECENT * 3;

pub(super) struct StatsView(Mapping);

impl StatsView {
    pub(super) fn open(channel: &str) -> Option<Self> {
        let name = HSTRING::from(format!("{channel}.events.v1"));
        Mapping::sized(PCWSTR(name.as_ptr()), WORDS * size_of::<AtomicU64>()).map(Self)
    }

    fn cells(&self) -> &[AtomicU64; WORDS] {
        // SAFETY: the aligned mapping has the exact length checked in open().
        unsafe { &*self.0.view.Value.cast::<[AtomicU64; WORDS]>() }
    }

    pub(super) fn write(&self, stats: &EventStats, version: u64) {
        let w = self.cells();
        let values = [
            stats.received,
            stats.accepted,
            stats.duplicates,
            stats.standby,
            stats.errors,
            stats.samples,
            stats.last_us,
            stats.p50_us,
            stats.p95_us,
            stats.recent.len() as u64,
        ];
        for (dst, value) in w[1..TITLE].iter().zip(values) {
            dst.store(value, SeqCst);
        }
        write_name(&w[TITLE..], stats.game.as_str());
        for (row, record) in w[ROWS..].as_chunks::<3>().0.iter().zip(&stats.recent) {
            let flags =
                record.source as u64 | (record.trigger as u64) << 8 | (record.outcome as u64) << 16;
            row[0].store(flags, SeqCst);
            row[1].store(record.event_id, SeqCst);
            row[2].store(record.latency_us, SeqCst);
        }
        w[0].store(version, SeqCst);
    }

    pub(super) fn read(&self, version: u64) -> Option<EventStats> {
        let w = self.cells();
        if w[0].load(SeqCst) != version {
            return None;
        }
        let get = |i: usize| w[i].load(SeqCst);
        let mut stats = EventStats {
            game: read_name(&w[TITLE..]),
            received: get(1),
            accepted: get(2),
            duplicates: get(3),
            standby: get(4),
            errors: get(5),
            samples: get(6),
            last_us: get(7),
            p50_us: get(8),
            p95_us: get(9),
            recent: Vec::new(),
        };
        let count = get(10);
        if stats.samples > SAMPLES as u64
            || count > RECENT as u64
            || stats.received
                != stats
                    .accepted
                    .checked_add(stats.duplicates)?
                    .checked_add(stats.standby)?
                    .checked_add(stats.errors)?
        {
            return None;
        }
        for row in w[ROWS..].as_chunks::<3>().0.iter().take(count as usize) {
            let flags = row[0].load(SeqCst);
            let source = decode_source(flags as u8);
            if source == Source::Auto {
                return None;
            }
            let trigger = *Trigger::ALL.get(((flags >> 8) & 255) as usize)?;
            let outcome = *[
                Outcome::Accepted,
                Outcome::Duplicate,
                Outcome::Standby,
                Outcome::Error,
            ]
            .get((flags >> 16) as usize)?;
            stats.recent.push(EventRecord {
                event_id: row[1].load(SeqCst),
                trigger,
                source,
                outcome,
                latency_us: row[2].load(SeqCst),
            });
        }
        Some(stats)
    }
}

#[test]
fn decisions_reach_another_process_and_do_not_leak_across_games_or_old_writers() {
    use super::{HAS_STATS, Live};
    use crate::{
        config::Rgb,
        game::{Action, Frame, Input, Payload, Report, Router},
    };
    use std::{
        env, process,
        time::{Duration, Instant},
    };
    const ENV: &str = "NGINE_TEST_DIAGNOSTICS_PARENT";
    let parent = env::var(ENV).ok().and_then(|v| v.parse::<u32>().ok());
    let channel = format!(
        r"Local\NGineHub.test.stats.{}",
        parent.unwrap_or_else(process::id)
    );
    let view = Live::open(&channel).unwrap();
    if parent.is_some() {
        let d = view.diagnostics(150);
        assert_eq!(d.selected, "new title");
        let s = d.stats.unwrap();
        assert_eq!(s.game.as_str(), "new title");
        assert_eq!(
            (s.received, s.accepted, s.duplicates, s.standby, s.errors),
            (4, 1, 1, 1, 1)
        );
        assert_eq!(s.samples, 4);
        assert_eq!(s.recent.len(), 4);
        assert_eq!(s.recent[0].latency_us, s.last_us);
        assert_eq!(s.recent[0].outcome, Outcome::Error);
        assert_eq!(s.recent[1].outcome, Outcome::Standby);
        assert_eq!(s.recent[2].outcome, Outcome::Duplicate);
        assert_eq!(s.recent[2].event_id, s.recent[3].event_id);
        assert_eq!(s.recent[3].outcome, Outcome::Accepted);
        assert_eq!(s.recent[3].source, Source::GameSense);
        assert_eq!(s.recent[3].trigger, Trigger::Death);
        assert!(s.p50_us <= s.p95_us);
        return;
    }

    let mut r = Router::default();
    let game = "@19.b/new title";
    let now = Instant::now();
    let picture = |name: &str| Input {
        game: name.into(),
        source: Source::GameSense,
        stream: 7,
        payload: Payload::Frame(Frame::new(1, 1, vec![Rgb(1, 2, 3)]).unwrap()),
    };
    r.ingest(picture(game), now, Duration::from_secs(8))
        .unwrap();
    let key = Action {
        topic: "death".into(),
        match_id: "match-42".into(),
        id: 32,
    };
    for source in [Source::GameSense, Source::Chroma] {
        r.actions(game, source, vec![key.clone()], now).unwrap();
    }
    let pulse = |topic: &str| {
        vec![Report::Pulse {
            topic: topic.into(),
        }]
    };
    r.reports(game, Source::Lightsync, pulse("death"), now)
        .unwrap();
    assert!(
        r.reports(game, Source::Ngine, pulse("bad topic"), now)
            .is_err()
    );
    view.update(&r, 0, now, 100);
    let out = process::Command::new(env::current_exe().unwrap())
        .args(["--exact", "game::bus::event_bus::decisions_reach_another_process_and_do_not_leak_across_games_or_old_writers"])
        .env(ENV, process::id().to_string())
        .output().unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{out:?}"
    );
    assert_eq!(view.diagnostics(200).stats.as_ref(), r.event_stats(now));
    assert!(view.diagnostics(4100).stats.is_none());
    // A v3 writer without the telemetry extension clears this flag.
    view.cells()[2].fetch_and(!HAS_STATS, SeqCst);
    assert!(view.diagnostics(200).stats.is_none());
    assert!(
        view.read(Source::Auto, crate::game::View::Lighting, 200)
            .is_some()
    );
    r.remove(Source::GameSense, now);
    view.update(&r, 0, now, 210);
    let ended = view.diagnostics(211);
    assert!(ended.selected.is_empty());
    assert_eq!(ended.stats.unwrap().accepted, 1);
    r.ingest(picture("@1a.c/new title"), now, Duration::from_secs(8))
        .unwrap();
    view.update(&r, 0, now, 220);
    assert!(view.diagnostics(221).stats.is_none());
}
