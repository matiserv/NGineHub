//! Shared, demand-driven sampling. Missing or stale readings stay absent.
use crate::screen::{self, Kind, Widget};
mod metric;
#[cfg(any(windows, target_os = "linux"))]
mod shared;
pub use metric::{History, Metric, Reading};
#[cfg(any(windows, target_os = "linux"))]
pub use shared::{Batteries, battery, battery_key};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
use linux as local;
#[cfg(windows)]
use windows as local;

pub(crate) const FRESH: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Current,
    Stale,
    Missing,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub cpu: Option<f64>,
    pub cpu_temp: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_memory: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub ram: Option<f64>,
    pub fps: Option<f64>,
    pub track: Option<String>,
    pub artist: Option<String>,
    pub position: Option<u32>,
    pub length: Option<u32>,
    pub sampled: Option<Instant>,
    pub stale: u8,
    pub measured: [Option<Instant>; 7],
}
#[derive(Default)]
struct State {
    data: Snapshot,
    sampled: Option<Instant>,
    requests: std::collections::HashMap<Kind, Instant>,
    worker: bool,
}
// A blocked WMI provider, CSV filesystem or media player must never block
// another sensor. Bound the total number of workers even on repeated timeouts.
static STATE: LazyLock<[Mutex<State>; 5]> = LazyLock::new(Default::default);

fn source(kind: Kind) -> usize {
    match kind {
        Kind::CpuTemp => 1,
        Kind::GpuLoad | Kind::GpuTemp | Kind::GpuMemory => 2,
        Kind::Fps => 3,
        Kind::Track => 4,
        _ => 0,
    }
}

impl Snapshot {
    fn merge(&mut self, group: usize, state: &State) {
        let current = state.sampled.is_some_and(|at| at.elapsed() < FRESH);
        for metric in Metric::ALL
            .into_iter()
            .filter(|metric| source(metric.kind()) == group)
        {
            let i = metric as usize;
            let value = state.data.number(metric);
            if !current || value.is_none() {
                if state.data.measured[i].is_some() {
                    self.stale |= 1 << i;
                }
                continue;
            }
            self.measured[i] = state.sampled;
            self.sampled = self.sampled.max(state.sampled);
            *match metric {
                Metric::CpuLoad => &mut self.cpu,
                Metric::CpuTemp => &mut self.cpu_temp,
                Metric::GpuLoad => &mut self.gpu,
                Metric::GpuTemp => &mut self.gpu_temp,
                Metric::GpuMemory => &mut self.gpu_memory,
                Metric::Ram => &mut self.ram,
                Metric::Fps => &mut self.fps,
            } = value;
        }
        if group == 4 && current {
            self.track = state.data.track.clone();
            self.artist = state.data.artist.clone();
            self.position = state.data.position;
            self.length = state.data.length;
        }
    }

    pub fn availability(&self, metric: Metric) -> Availability {
        if self.number(metric).is_some() {
            Availability::Current
        } else if self.stale & (1 << metric as usize) != 0 {
            Availability::Stale
        } else {
            Availability::Missing
        }
    }
    pub(crate) fn current(
        widgets: &[Widget],
        source: Option<(&crate::oled::Live, screen::Feeds)>,
    ) -> Self {
        let mut data = Self::read(
            widgets,
            source.is_some(),
            source.is_some_and(|(_, feeds)| feeds.shared_stats),
        );
        if let Some((live, feeds)) = source {
            // Dane są próbkowane przez silnik. Nie uruchamiamy drugiego
            // odtwarzacza ani monitora sprzętu na potrzeby tej strony.
            if !feeds.shared_stats {
                data.sampled = feeds.stats;
                data.cpu = None;
                data.gpu = None;
                data.gpu_memory = None;
                data.ram = None;
                data.gpu_temp = None;
                if screen::Feeds::fresh(feeds.stats) {
                    data.cpu = Some(f64::from(live.stats.cpu) * 100.);
                    data.ram = Some(f64::from(live.stats.memory) * 100.);
                    if let Some(gpu) = live.stats.gpu {
                        data.gpu_memory = Some(f64::from(gpu.memory) * 100.);
                        data.gpu = Some(f64::from(gpu.load) * 100.);
                        data.gpu_temp = Some(f64::from(gpu.temperature));
                    }
                } else if feeds.stats.is_some() {
                    for metric in Metric::ALL {
                        if !matches!(metric, Metric::CpuTemp | Metric::Fps)
                            && (live.stats.gpu.is_some()
                                || !matches!(
                                    metric,
                                    Metric::GpuLoad | Metric::GpuTemp | Metric::GpuMemory
                                ))
                        {
                            data.stale |= 1 << (metric as usize);
                        }
                    }
                }
            }
            data.track = None;
            data.artist = None;
            data.position = None;
            data.length = None;
            if screen::Feeds::fresh(feeds.music)
                && let Some(track) = &live.track
                && widgets.iter().any(|w| {
                    matches!(
                        w.kind,
                        Kind::Track | Kind::TrackBar | Kind::TrackTime | Kind::Artist
                    )
                })
            {
                let length = (track.length > 0.).then_some(f64::from(track.length));
                let position =
                    (length.is_some() || track.position > 0.).then_some(f64::from(track.position));
                data.song(&track.title, &track.artist, position, length);
            }
        }
        data
    }
    fn read(widgets: &[Widget], provided: bool, shared_stats: bool) -> Self {
        let mut requests = widgets
            .iter()
            .filter_map(|widget| match widget.kind {
                Kind::Artist | Kind::TrackTime | Kind::TrackBar => Some(Kind::Track),
                Kind::CpuGraph => Some(Kind::CpuLoad),
                Kind::Instrument(item) => item.local(),
                Kind::CpuLoad
                | Kind::CpuTemp
                | Kind::GpuLoad
                | Kind::GpuMemory
                | Kind::GpuTemp
                | Kind::Fps
                | Kind::Ram
                | Kind::Track => Some(widget.kind),
                _ => None,
            })
            // The producer samples load and VRAM together. Keep the two
            // quantities distinct everywhere except the request queue.
            .map(|kind| {
                if kind == Kind::GpuMemory {
                    Kind::GpuLoad
                } else {
                    kind
                }
            })
            .filter(|kind| {
                !provided
                    || matches!(kind, Kind::CpuTemp | Kind::Fps)
                    || (shared_stats && *kind != Kind::Track)
            })
            .peekable();
        if requests.peek().is_none() {
            return Self::default();
        }
        let requests: Vec<_> = requests.collect();
        let now = Instant::now();
        let mut data = Self::default();
        for (group, lock) in STATE.iter().enumerate() {
            let mut matching = requests
                .iter()
                .copied()
                .filter(|&k| source(k) == group)
                .peekable();
            if matching.peek().is_none() {
                continue;
            }
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            for kind in matching {
                state.requests.insert(kind, now);
            }
            #[cfg(any(windows, target_os = "linux"))]
            if !state.worker {
                state.worker = std::thread::Builder::new()
                    .name(format!("ngine-telemetry-{group}"))
                    .spawn(move || worker(group))
                    .is_ok();
            }
            data.merge(group, &state);
        }
        data
    }
    /// Jedno zapytanie do aktywnego odtwarzacza dla wszystkich jego
    /// widżetów. Brak czasu nagrania na żywo nie oznacza zera sekund.
    fn song(&mut self, title: &str, artist: &str, position: Option<f64>, length: Option<f64>) {
        let field = |s: &str| (!s.trim().is_empty()).then(|| s.trim().chars().take(240).collect());
        self.track = field(title);
        self.artist = field(artist);
        self.length = length
            .filter(|n| n.is_finite() && *n >= 1.)
            .map(|n| n.round() as u32);
        self.position = position
            .filter(|n| n.is_finite() && *n >= 0.)
            .map(|n| (n as u32).min(self.length.unwrap_or(u32::MAX)));
    }
    pub fn value(&self, widget: &Widget) -> String {
        if let Some(metric) = Metric::from_kind(widget.kind) {
            let text = self.reading(metric).map(|r| r.text).unwrap_or_else(|| {
                if self.availability(metric) == Availability::Stale {
                    "…".into()
                } else {
                    "—".into()
                }
            });
            return format!("{} {text}", metric.short());
        }
        match widget.kind {
            Kind::Text => widget.text.clone(),
            Kind::Clock | Kind::Date => {
                #[cfg(any(windows, target_os = "linux"))]
                if let Some([y, m, d, h, min, s]) = local::clock() {
                    return if widget.kind == Kind::Clock {
                        format!("{h:02}:{min:02}:{s:02}")
                    } else {
                        format!("{y:04}-{m:02}-{d:02}")
                    };
                }
                "—".into()
            }
            Kind::Track => self.track.clone().unwrap_or_else(|| "—".into()),
            Kind::Artist => self.artist.clone().unwrap_or_else(|| "—".into()),
            Kind::TrackTime => {
                let Some(pos) = self.position else {
                    return "—".into();
                };
                let clock = |s: u32| format!("{}:{:02}", s / 60, s % 60);
                if let Some(length) = self.length {
                    format!("{} / {}", clock(pos), clock(length))
                } else {
                    clock(pos)
                }
            }
            _ => String::new(),
        }
    }
}

/// Local date and wall time for an explicit hardware-clock sync.
pub(crate) fn local_date_time() -> Option<[u16; 6]> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        local::clock()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

pub(crate) fn clock() -> Option<crate::oled::Time> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let [_, month, day, hour, minute, second] = local::clock()?;
        Some(crate::oled::Time {
            month,
            day,
            hour,
            minute,
            second,
            ..Default::default()
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    None
}

fn cpu(previous: &mut Option<(u64, u64)>, now: (u64, u64)) -> Option<f64> {
    let last = previous.replace(now)?;
    let idle = now.0.checked_sub(last.0)?;
    let total = now.1.checked_sub(last.1)?;
    if total == 0 || idle > total {
        return None;
    }
    Some(100. * (total - idle) as f64 / total as f64)
}

#[cfg(any(windows, target_os = "linux"))]
fn worker(group: usize) {
    struct Reset(usize);
    impl Drop for Reset {
        fn drop(&mut self) {
            STATE[self.0]
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .worker = false;
        }
    }
    let _reset = Reset(group);
    let mut monitor = local::Monitor::default();
    let mut shared = shared::Collectors::default();
    loop {
        let requests = {
            let mut state = STATE[group].lock().unwrap_or_else(|e| e.into_inner());
            state
                .requests
                .retain(|_, last| last.elapsed() < Duration::from_secs(4));
            if state.requests.is_empty() {
                state.data = Snapshot::default();
                state.sampled = None;
                return;
            }
            state.requests.clone()
        };
        let started = Instant::now();
        let mut data = shared.sample(
            |kind| requests.contains_key(&kind),
            |need| {
                let mut data = monitor.sample(need);
                if need(Kind::Fps)
                    && let Some(path) = screen::fps_log()
                    && let Some(fps) = screen::capture::fps(&path)
                {
                    data.fps = Some(fps);
                }
                data
            },
        );
        {
            let mut state = STATE[group].lock().unwrap_or_else(|e| e.into_inner());
            for metric in Metric::ALL {
                let i = metric as usize;
                data.measured[i] = if data.number(metric).is_some() {
                    Some(started)
                } else {
                    state.data.measured[i]
                };
            }
            state.data = data;
            state.sampled = Some(started);
        }
        std::thread::sleep(Duration::from_millis(900));
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    #[test]
    fn stale_cpu_source_cannot_hide_a_fresh_zero_in_another_source() {
        let mut state = State {
            sampled: Some(Instant::now() - FRESH),
            ..State::default()
        };
        state.data.cpu_temp = Some(55.);
        state.data.measured[Metric::CpuTemp as usize] = state.sampled;
        let mut result = Snapshot::default();
        result.merge(source(Kind::CpuTemp), &state);
        state.sampled = Some(Instant::now());
        state.data.fps = Some(0.);
        result.merge(source(Kind::Fps), &state);
        assert_eq!(result.availability(Metric::CpuTemp), Availability::Stale);
        assert_eq!(result.availability(Metric::Ram), Availability::Missing);
        assert_eq!(result.availability(Metric::Fps), Availability::Current);
        assert_eq!(result.fps, Some(0.));
        assert_eq!(result.cpu_temp, None);
    }

    #[test]
    fn an_unknown_media_position_is_not_zero_and_all_fields_share_one_sample() {
        let mut data = Snapshot::default();
        let text = |data: &Snapshot, kind| data.value(&Widget::new(kind));
        data.song(" Title ", " Artist ", None, None);
        assert_eq!(text(&data, Kind::Track), "Title");
        assert_eq!(text(&data, Kind::Artist), "Artist");
        assert_eq!(text(&data, Kind::TrackTime), "—");
        data.song("Live", "", Some(0.), None);
        assert_eq!(text(&data, Kind::Artist), "—");
        assert_eq!(text(&data, Kind::TrackTime), "0:00");
        data.song("Title", "Artist", Some(63.), Some(185.));
        assert_eq!(text(&data, Kind::TrackTime), "1:03 / 3:05");
        data.song("Title", "Artist", Some(205.), Some(185.));
        assert_eq!(text(&data, Kind::TrackTime), "3:05 / 3:05");
    }
}
