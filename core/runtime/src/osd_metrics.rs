//! A foreground game's OSD uses the same readings, units, time stamps and
//! graph scales as Dashboard and ScreenNGine. A global screen FPS value has
//! no process identity, so only accept FPS from the game's selected source.
pub mod frames;
use crate::{
    screen::capture,
    telemetry::{FRESH, History, Metric, Snapshot},
};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::{Instant, SystemTime},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub metric: Metric,
    pub label: &'static str,
    pub value: String,
    /// Oldest first, scaled to [0,1]. Missing data ends the current trace.
    pub history: Vec<Option<f32>>,
    pub source: Option<&'static str>,
}

impl Row {
    fn new(
        snapshot: &Snapshot,
        metric: Metric,
        history: &History,
        fps: Option<&'static str>,
    ) -> Self {
        let (low, range) = history.scale(metric);
        let reading = snapshot.reading(metric);
        let source = if metric == Metric::Fps && reading.is_some() {
            fps
        } else {
            None
        };
        let history = if reading.is_none() {
            vec![None]
        } else {
            history
                .values()
                .iter()
                .map(|&v| Some(((v - low) / range).clamp(0., 1.) as f32))
                .collect()
        };
        Self {
            metric,
            label: metric.label(),
            value: reading.map_or_else(|| "—".into(), |r| r.text),
            history,
            source,
        }
    }
}

/// Example data for the editor never open a file, map RTSS or request sensors.
pub fn example(metrics: &[Metric]) -> Vec<Row> {
    let data = Snapshot::example(&crate::oled::Live::example());
    metrics
        .iter()
        .map(|&metric| {
            let mid = data.reading(metric).map_or(0., |r| r.value);
            let values = (0..60).map(|i| {
                let t = f64::from(i + 7 * metric as u32);
                mid + 6. * (t * 0.31).sin() + 3. * (t * 1.21).cos()
            });
            Row::new(&data, metric, &History::example(values), Some("RTSS"))
        })
        .collect()
}

/// Syntax only, so validation in the editor never blocks on a removable drive.
pub fn valid_csv(path: &Path) -> bool {
    capture::valid(path)
}

// A busy or removed disk must not stall the overlay thread or hotkeys. The
// bounded inbox coalesces requests. Dropping the reader disconnects both ends,
// so a late reply can never be delivered to a new game, even at the same PID.
struct CsvReader {
    request: mpsc::SyncSender<()>,
    reply: mpsc::Receiver<Option<(capture::FpsSample, frames::Stats)>>,
    latest: Option<(capture::FpsSample, frames::Stats)>,
}

impl CsvReader {
    fn open(pid: u32, path: &Path) -> Option<Self> {
        if !valid_csv(path) {
            return None;
        }
        let path = path.to_owned();
        let (request, work) = mpsc::sync_channel(1);
        let (send, reply) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("ngine-osd-csv".into())
            .spawn(move || {
                // A sequence of game changes must never accumulate blocked reads.
                static READER: Mutex<()> = Mutex::new(());
                let mut log = frames::Log::default();
                while work.recv().is_ok() {
                    let sample = READER
                        .try_lock()
                        .ok()
                        .and_then(|_guard| log.poll(pid, &path));
                    if send.send(sample).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            request,
            reply,
            latest: None,
        })
    }

    fn poll(&mut self) -> Option<(f64, Stamp)> {
        while let Ok(sample) = self.reply.try_recv() {
            // Writing half a line changes the file's mtime. It must not
            // extend the previous measurement's lifetime or graph trace.
            if let (Some((new, _)), Some((old, _))) = (&sample, &self.latest)
                && new.partial
                && new.end == old.end
                && new.value == old.value
            {
                continue;
            }
            self.latest = sample;
        }
        let _ = self.request.try_send(());
        let (sample, _) = self.latest.as_ref()?;
        (sample.modified.elapsed().ok()? < FRESH)
            .then_some((sample.value, Stamp::Csv(sample.modified, sample.end)))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Stamp {
    #[cfg(windows)]
    Rtss(u32),
    Csv(SystemTime, u64),
}

#[derive(Default)]
pub struct Sampler {
    pid: u32,
    graphs: [History; Metric::ALL.len()],
    csv: Option<PathBuf>,
    reader: Option<CsvReader>,
    last: Option<(Stamp, Instant)>,
    #[cfg(windows)]
    ring: Option<u32>,
    periods: frames::Window,
}

impl Sampler {
    /// Call from the overlay worker only while visible. Dropping this object
    /// stops CSV demand and lets Snapshot's shared telemetry leases expire.
    pub fn sample(&mut self, pid: u32, csv: Option<&Path>, metrics: &[Metric]) -> Vec<Row> {
        if pid != self.pid || pid == 0 || metrics.is_empty() {
            *self = Self::default();
            if pid == 0 || metrics.is_empty() {
                return Vec::new();
            }
            self.pid = pid;
        }
        let mut data = Snapshot::sample(metrics.iter().copied().filter(|&m| m != Metric::Fps));
        let fps_visible = metrics.contains(&Metric::Fps);
        let csv = csv.filter(|_| fps_visible);
        if self.csv.as_deref() != csv || !fps_visible {
            self.csv = csv.map(Path::to_owned);
            self.reader = csv.and_then(|path| CsvReader::open(pid, path));
            self.last = None;
            #[cfg(windows)]
            {
                self.ring = None;
            }
            self.periods = frames::Window::default();
            self.graphs[Metric::Fps as usize] = History::default();
        }
        let source = if fps_visible {
            let rate = if csv.is_some() {
                self.reader.as_mut().and_then(CsvReader::poll)
            } else {
                #[cfg(windows)]
                {
                    let result = crate::telemetry::foreground_samples(pid, self.ring);
                    if let Some((_, _, Some((next, times)))) = &result {
                        self.ring = Some(*next);
                        let now = Instant::now();
                        for &time in times {
                            self.periods.push_ms(time, now);
                        }
                    } else {
                        self.ring = None;
                        self.periods = frames::Window::default();
                    }
                    result.map(|(value, tick, _)| (value, Stamp::Rtss(tick)))
                }
                #[cfg(not(windows))]
                {
                    None
                }
            };
            self.update_fps(&mut data, rate);
            Some(if csv.is_some() { "CSV" } else { "RTSS" })
        } else {
            None
        };
        self.rows(&data, metrics, source)
    }

    /// Fetch after sample() on the worker cadence, not on each render pass.
    pub fn stats(&self) -> frames::Stats {
        if self.csv.is_some() {
            return self
                .reader
                .as_ref()
                .and_then(|r| r.latest.as_ref())
                .filter(|(s, _)| s.modified.elapsed().is_ok_and(|age| age < FRESH))
                .map(|(_, stats)| stats.clone())
                .unwrap_or_default();
        }
        frames::Stats {
            presented: self.periods.stats().0,
            ..Default::default()
        }
    }

    fn update_fps(&mut self, data: &mut Snapshot, rate: Option<(f64, Stamp)>) {
        data.fps = rate.map(|(v, _)| v);
        self.last = rate.map(|(_, stamp)| {
            self.last
                .filter(|(last, _)| *last == stamp)
                .unwrap_or_else(|| (stamp, Instant::now()))
        });
        data.measured[Metric::Fps as usize] = self.last.map(|(_, at)| at);
    }

    fn rows(
        &mut self,
        data: &Snapshot,
        metrics: &[Metric],
        source: Option<&'static str>,
    ) -> Vec<Row> {
        for metric in Metric::ALL {
            let graph = &mut self.graphs[metric as usize];
            if metrics.contains(&metric) {
                graph.observe(data, metric);
            } else {
                *graph = History::default();
            }
        }
        metrics
            .iter()
            .map(|&metric| Row::new(data, metric, &self.graphs[metric as usize], source))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Widget;
    use std::time::Duration;

    #[test]
    fn dashboard_screen_and_overlay_share_units_limits_and_zero() {
        let mut data = Snapshot::example(&crate::oled::Live::example());
        data.cpu = Some(0.);
        data.gpu_memory = Some(83.);
        data.cpu_temp = None;
        let mut sampler = Sampler::default();
        let rows = sampler.rows(&data, &Metric::ALL, Some("RTSS"));
        for (&metric, row) in Metric::ALL.iter().zip(&rows) {
            let dash = data.reading(metric).map(|r| r.text);
            assert_eq!(row.metric, metric);
            assert_eq!(row.label, metric.label());
            assert_eq!(row.value, dash.as_deref().unwrap_or("—"));
            assert!(
                data.value(&Widget::new(metric.kind()))
                    .ends_with(&row.value)
            );
            assert_eq!(row.source, (metric == Metric::Fps).then_some("RTSS"));
        }
        assert_eq!(rows[Metric::CpuLoad as usize].history, [Some(0.)]);
        assert_eq!(rows[Metric::GpuMemory as usize].history, [Some(0.83)]);
        assert_eq!(rows[Metric::CpuTemp as usize].history, [None]);
        let demo = example(&Metric::ALL);
        assert!(demo.iter().all(|row| {
            row.history.len() == 60
                && row
                    .history
                    .iter()
                    .all(|v| v.is_some_and(|x| (0.0..=1.0).contains(&x)))
        }));
    }

    #[test]
    fn repeated_samples_do_not_advance_the_chart_and_gaps_break_it() {
        let mut sampler = Sampler::default();
        let metrics = [Metric::Fps, Metric::CpuLoad];
        let now = Instant::now();
        let mut data = Snapshot {
            cpu: Some(12.),
            sampled: Some(now),
            ..Default::default()
        };
        let stamp = Stamp::Csv(SystemTime::now(), 313);
        sampler.update_fps(&mut data, Some((60., stamp)));
        let first = sampler.rows(&data, &metrics, Some("CSV"));
        sampler.update_fps(&mut data, Some((60., stamp)));
        assert_eq!(sampler.rows(&data, &metrics, Some("CSV")), first);
        data.sampled = Some(now + Duration::from_secs(1));
        let next = sampler.rows(&data, &metrics, Some("CSV"));
        assert_eq!(next[0], first[0]);
        assert_eq!(next[1].history.len(), 2);
        sampler.update_fps(&mut data, None);
        data.sampled = Some(now + Duration::from_secs(1) + FRESH);
        let gap = sampler.rows(&data, &metrics, Some("CSV"));
        assert_eq!((&gap[0].value[..], gap[0].source), ("—", None));
        assert_eq!(gap[0].history, [None]);
        assert_eq!(gap[1].history.len(), 1);
        sampler.update_fps(&mut data, Some((0., stamp)));
        assert_eq!(
            sampler.rows(&data, &metrics, Some("CSV"))[0].history.len(),
            1
        );
    }

    #[test]
    fn incomplete_writes_do_not_keep_an_old_measurement_alive() {
        let fresh = SystemTime::now();
        let old = fresh - FRESH - Duration::from_secs(2);
        let sample = |modified, partial| {
            Some((
                capture::FpsSample {
                    end: 144,
                    modified,
                    value: 120.,
                    partial,
                },
                frames::Stats::default(),
            ))
        };
        let (request, _work) = mpsc::sync_channel(1);
        let (send, reply) = mpsc::sync_channel(1);
        let mut reader = CsvReader {
            request,
            reply,
            latest: sample(old, false),
        };
        send.send(sample(fresh, true)).unwrap();
        assert!(reader.poll().is_none());
        send.send(sample(fresh, false)).unwrap();
        assert_eq!(reader.poll().map(|(value, _)| value), Some(120.));
    }

    #[test]
    fn only_a_selected_game_reads_its_csv_and_disabling_it_discards_pending_samples() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("game.csv");
        std::fs::write(&path, "ProcessID,FPS\n11,72\n").unwrap();
        assert!(!valid_csv(Path::new("other.csv")));
        assert!(valid_csv(&path));
        let mut sampler = Sampler::default();
        let metrics = [Metric::Fps];
        assert!(sampler.sample(0, Some(&path), &metrics).is_empty());
        assert!(sampler.reader.is_none());
        let first = sampler.sample(11, Some(&path), &metrics);
        assert_eq!(first[0].source, None);
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            let row = &sampler.sample(11, Some(&path), &metrics)[0];
            if row.source == Some("CSV") {
                assert_eq!(row.value, "72");
                assert_eq!(row.history.len(), 1);
                break;
            }
            assert!(Instant::now() < limit, "no CSV sample");
            std::thread::sleep(Duration::from_millis(5));
        }
        let switched = sampler.sample(22, Some(&path), &metrics);
        assert_eq!(switched[0].history, [None]);
        assert_eq!(switched[0].source, None);
        assert!(sampler.sample(22, Some(&path), &[]).is_empty());
        assert!(sampler.reader.is_none());
        assert!(sampler.last.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn wrong_foreground_pid_cannot_receive_another_games_fps() {
        // A non-existent process can never be the Windows foreground target.
        let reading = Sampler::default().sample(u32::MAX, None, &[Metric::Fps]);
        assert_eq!(reading[0].source, None);
        assert_eq!(reading[0].value, "—");
        assert_eq!(reading[0].history, [None]);
    }
}
