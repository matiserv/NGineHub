//! Shared, demand-driven sampling. Missing or stale readings stay absent.
use super::{Kind, Widget};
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

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub cpu: Option<f64>,
    pub cpu_temp: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub ram: Option<f64>,
    pub fps: Option<f64>,
    pub track: Option<String>,
}
#[derive(Default)]
struct State {
    data: Snapshot,
    sampled: Option<Instant>,
    requests: std::collections::HashMap<Kind, Instant>,
    worker: bool,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

impl Snapshot {
    pub fn current(widgets: &[Widget]) -> Self {
        let mut state = STATE.lock().unwrap();
        let now = Instant::now();
        let mut needed = false;
        for widget in widgets {
            if matches!(
                widget.kind,
                Kind::CpuLoad
                    | Kind::CpuTemp
                    | Kind::GpuLoad
                    | Kind::GpuTemp
                    | Kind::Fps
                    | Kind::Ram
                    | Kind::Track
            ) {
                state.requests.insert(widget.kind, now);
                needed = true;
            }
        }
        if !needed {
            return Self::default();
        }
        #[cfg(any(windows, target_os = "linux"))]
        if !state.worker {
            state.worker = std::thread::Builder::new()
                .name("screen-readings".into())
                .spawn(worker)
                .is_ok();
        }
        if state
            .sampled
            .is_some_and(|time| time.elapsed() < Duration::from_secs(5))
        {
            state.data.clone()
        } else {
            Self::default()
        }
    }
    pub fn value(&self, widget: &Widget) -> String {
        let label = |prefix: &str, value: Option<f64>, unit: &str| {
            let value = value
                .filter(|n| n.is_finite())
                .map(|n| format!("{n:.0}{unit}"))
                .unwrap_or_else(|| "—".into());
            format!("{prefix} {value}")
        };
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
            Kind::CpuLoad => label("CPU", self.cpu, "%"),
            Kind::CpuTemp => label("CPU", self.cpu_temp, "°C"),
            Kind::GpuLoad => label("GPU", self.gpu, "%"),
            Kind::GpuTemp => label("GPU", self.gpu_temp, "°C"),
            Kind::Ram => label("RAM", self.ram, "%"),
            Kind::Fps => label("FPS", self.fps, ""),
            Kind::Track => self.track.clone().unwrap_or_else(|| "—".into()),
            _ => String::new(),
        }
    }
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
fn worker() {
    let mut monitor = local::Monitor::default();
    loop {
        let requests = {
            let mut state = STATE.lock().unwrap();
            state
                .requests
                .retain(|_, last| last.elapsed() < Duration::from_secs(4));
            if state.requests.is_empty() {
                state.worker = false;
                state.data = Snapshot::default();
                state.sampled = None;
                return;
            }
            state.requests.clone()
        };
        let mut data = monitor.sample(|kind| requests.contains_key(&kind));
        if requests.contains_key(&Kind::Fps)
            && let Some(path) = super::fps_log()
            && let Some(fps) = super::capture::fps(&path)
        {
            data.fps = Some(fps);
        }
        {
            let mut state = STATE.lock().unwrap();
            state.data = data;
            state.sampled = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(900));
    }
}
