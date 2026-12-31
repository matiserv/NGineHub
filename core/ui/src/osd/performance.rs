//! Performance is sampled independently of drawing. Each column has a
//! consistent scope. A present rate alone never implies generated frames.
use super::paint::{Line, Plot};
use crate::widgets::{ACCENT, CHAT, GOOD, TEXT_DIM};
use ngine_core::{
    i18n::decimal,
    osd::{FrameMetric, Layout, Scope},
    osd_metrics::{
        self, Row,
        frames::{Series, Stats},
    },
    osd_usage::{self, Resources, Usage},
    presentmon, t,
    telemetry::Metric,
};
use std::path::Path;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Monitor {
    shared: osd_metrics::Sampler,
    process: Option<osd_usage::Sampler>,
    live: Option<presentmon::Capture>,
    failed: Option<presentmon::Failure>,
    history: Traces,
}

#[derive(Default)]
pub(super) struct Traces {
    at: Option<Instant>,
    values: [Vec<Option<f32>>; 4],
}

impl Traces {
    fn observe(&mut self, usage: &Usage) {
        if usage.sampled == self.at {
            return;
        }
        if usage
            .sampled
            .zip(self.at)
            .is_none_or(|(new, old)| new.saturating_duration_since(old).as_secs() >= 5)
        {
            self.values = Default::default();
        }
        self.at = usage.sampled;
        let g = usage.game;
        for (history, value) in self.values.iter_mut().zip([
            g.cpu,
            g.gpu,
            pct(g.ram, usage.total_ram),
            pct(g.vram, usage.total_vram),
        ]) {
            if history.len() == 60 {
                history.remove(0);
            }
            history.push(value.map(|n| (n / 100.).clamp(0., 1.) as f32));
        }
    }
}

impl Monitor {
    pub fn sample(&mut self, layout: &Layout, pid: u32, csv: Option<&Path>) -> Vec<Line> {
        let rows = self.shared.sample(pid, csv, &layout.metrics);
        let resources = layout.metrics.iter().any(|m| match m {
            Metric::Ram | Metric::GpuMemory => layout.scope != Scope::Pc || layout.memory_gb,
            Metric::CpuLoad | Metric::GpuLoad => layout.scope != Scope::Pc,
            _ => false,
        });
        let usage = if resources {
            self.process
                .get_or_insert_with(Default::default)
                .sample(pid)
        } else {
            Usage::default()
        };
        self.history.observe(&usage);
        let fps = layout.metrics.contains(&Metric::Fps);
        let requested = fps && layout.presentmon && csv.is_none();
        if requested && self.failed.is_none() && self.live.is_none() {
            match presentmon::Capture::open(pid) {
                Ok(capture) => self.live = Some(capture),
                Err(_) => self.failed = Some(presentmon::Failure::Unavailable),
            }
        }
        let live = match self.live.as_mut().map(presentmon::Capture::stats) {
            Some(Ok(stats)) => Some(stats),
            Some(Err(e)) => {
                self.failed = Some(e);
                self.live = None;
                None
            }
            None => None,
        };
        let (stats, source) = if let Some(stats) = live.filter(has_data) {
            (stats, "PresentMon")
        } else if fps {
            (
                self.shared.stats(),
                if csv.is_some() { "CSV" } else { "RTSS" },
            )
        } else {
            (Stats::default(), "")
        };
        let mut lines = lines(layout, &rows, &usage, &self.history, &stats, source);
        if requested
            && self.live.is_none()
            && !has_data(&stats)
            && !rows
                .iter()
                .any(|r| r.metric == Metric::Fps && r.source.is_some())
        {
            let warning = if self.failed == Some(presentmon::Failure::Session) {
                t!("osd.etw_error")
            } else {
                t!("osd.fallback")
            };
            lines.push(Line::new("PresentMon", warning, TEXT_DIM));
        }
        lines
    }
}

fn has_data(stats: &Stats) -> bool {
    stats.application.fps.is_some()
        || stats.displayed.fps.is_some()
        || stats.presented.fps.is_some()
}

pub(super) fn metric_label(metric: FrameMetric) -> &'static str {
    match metric {
        FrameMetric::Rates => t!("osd.rates"),
        FrameMetric::Average => t!("osd.avgfps"),
        FrameMetric::Low1 => "1% low",
        FrameMetric::Low01 => t!("osd.low01"),
        FrameMetric::Mean => t!("osd.mean"),
        FrameMetric::P99 => "P99",
    }
}

fn pct(bytes: Option<u64>, capacity: Option<u64>) -> Option<f64> {
    Some(100. * bytes? as f64 / capacity.filter(|v| *v != 0)? as f64)
}
fn memory(bytes: Option<u64>, capacity: Option<u64>, gb: bool) -> Option<String> {
    if gb {
        Some(format!("{} GB", decimal((bytes? as f64 / 1e9) as f32, 2)))
    } else {
        Some(format!("{:.0}%", pct(bytes, capacity)?))
    }
}
fn resource(r: Resources, usage: &Usage, m: Metric, gb: bool) -> Option<String> {
    match m {
        Metric::Ram => memory(r.ram, usage.total_ram, gb),
        Metric::GpuMemory => memory(r.vram, usage.total_vram, gb),
        Metric::CpuLoad => r.cpu.map(|v| format!("{v:.0}%")),
        Metric::GpuLoad => r.gpu.map(|v| format!("{v:.0}%")),
        _ => None,
    }
}
fn pair(label: &str, first: impl Into<String>, second: impl AsRef<str>) -> Line {
    let mut line = Line::new(label, second, CHAT);
    line.plot = Plot::Pair(first.into());
    line
}

fn value(frame: &Series, metric: FrameMetric) -> String {
    let ms = matches!(metric, FrameMetric::Mean | FrameMetric::P99);
    let value = match metric {
        FrameMetric::Rates => frame.fps,
        FrameMetric::Average => frame.avg_ms.filter(|n| *n > 0.).map(|t| 1000. / t),
        FrameMetric::Low1 => frame.low_1,
        FrameMetric::Low01 => frame.low_01,
        FrameMetric::Mean => frame.avg_ms,
        FrameMetric::P99 => frame.p99_ms,
    };
    value.filter(|v| v.is_finite()).map_or_else(
        || "—".into(),
        |v| {
            if ms {
                format!("{} ms", decimal(v as f32, 2))
            } else {
                format!("{v:.0}")
            }
        },
    )
}

fn fps_lines(layout: &Layout, raw: &Row, stats: &Stats, source: &str, out: &mut Vec<Line>) {
    let split = stats.application.fps.is_some() || stats.displayed.fps.is_some();
    let classified = stats.application.fps.is_some();
    let primary = if stats.displayed.fps.is_some() {
        &stats.displayed
    } else if classified {
        &stats.application
    } else {
        &stats.presented
    };
    let columns = split && layout.frames.contains(&FrameMetric::Rates);
    let mut label = if columns {
        source.to_owned()
    } else if has_data(stats) {
        format!("FPS · {source}")
    } else {
        raw.source
            .map_or_else(|| "FPS".into(), |s| format!("FPS · {s}"))
    };
    if stats.generated == Some(true) {
        label.push_str(" · FG");
    }
    if columns {
        let (first, name) = if !classified && stats.presented.fps.is_some() {
            (&stats.presented, "Present")
        } else {
            (&stats.application, t!("osd.render"))
        };
        out.push(pair(&label, name, t!("osd.display")));
        for &m in &layout.frames {
            let title = if m == FrameMetric::Rates {
                "FPS"
            } else {
                metric_label(m)
            };
            out.push(pair(title, value(first, m), value(&stats.displayed, m)));
        }
    } else {
        let text = if primary.fps.is_some() {
            value(primary, FrameMetric::Rates)
        } else {
            raw.value.clone()
        };
        let mut line = Line::new(label, text, CHAT);
        if layout.charts && primary.times_ms.is_empty() {
            line.plot = Plot::Chart(raw.history.clone());
        }
        out.push(line);
        for &m in &layout.frames {
            if m != FrameMetric::Rates {
                out.push(Line::new(metric_label(m), value(primary, m), CHAT));
            }
        }
    }
    if layout.charts && !primary.times_ms.is_empty() {
        // Show the last 60 real frame intervals. Keep the plot in milliseconds
        // so a long frame is visibly a peak even with a high average FPS.
        let times = &primary.times_ms[primary.times_ms.len().saturating_sub(60)..];
        let top = times.iter().copied().fold(16.67_f64, f64::max);
        let mut line = Line::new(
            t!("osd.frame"),
            format!("{} ms", decimal(*times.last().unwrap() as f32, 1)),
            ACCENT,
        );
        line.plot = Plot::Chart(times.iter().map(|n| Some((n / top) as f32)).collect());
        out.push(line);
    }
}

pub(super) fn lines(
    layout: &Layout,
    rows: &[Row],
    usage: &Usage,
    traces: &Traces,
    stats: &Stats,
    source: &str,
) -> Vec<Line> {
    let mut out = Vec::new();
    if let Some(raw) = rows.iter().find(|r| r.metric == Metric::Fps) {
        fps_lines(layout, raw, stats, source, &mut out);
    }
    let mut heading = false;
    let mut system = Vec::new();
    for m in rows.iter().filter(|r| r.metric != Metric::Fps) {
        let key = match m.metric {
            Metric::CpuLoad => Some(("CPU", 0)),
            Metric::GpuLoad => Some(("GPU", 1)),
            Metric::Ram => Some(("RAM", 2)),
            Metric::GpuMemory => Some(("VRAM", 3)),
            _ => None,
        };
        let mut line = Line::new(
            m.label,
            &m.value,
            if m.value == "—" { TEXT_DIM } else { CHAT },
        );
        if layout.charts {
            line.plot = Plot::Chart(m.history.clone());
        }
        if let Some((short, i)) = key {
            let from =
                |r| resource(r, usage, m.metric, layout.memory_gb).unwrap_or_else(|| "—".into());
            let pc = if layout.scope == Scope::Pc && !(layout.memory_gb && i >= 2) {
                m.value.clone()
            } else {
                from(usage.pc)
            };
            match layout.scope {
                Scope::Pc => line.value = pc,
                Scope::Game => {
                    line = Line::new(
                        format!("{} · {short}", t!("osd.game")),
                        from(usage.game),
                        GOOD,
                    );
                    if layout.charts {
                        line.plot = Plot::Chart(traces.values[i].clone());
                    }
                }
                Scope::Both => {
                    if !heading {
                        out.push(pair("", t!("osd.game"), "PC"));
                        heading = true;
                    }
                    line = pair(short, from(usage.game), pc);
                }
            }
        } else if layout.scope == Scope::Both {
            system.push(line);
            continue;
        }
        out.push(line);
    }
    out.extend(system);
    out
}

pub(super) fn example(layout: &Layout) -> Vec<Line> {
    let rows = osd_metrics::example(&layout.metrics);
    let demo = |rate: f64| Series {
        fps: Some(rate),
        low_1: Some(rate * 0.77),
        low_01: Some(rate * 0.62),
        p99_ms: Some(1200. / rate),
        avg_ms: Some(1000. / rate),
        times_ms: (0..60)
            .map(|i| (1000. + (i as f64 * 1.7).sin() * 140.) / rate)
            .collect(),
    };
    let stats = Stats {
        application: demo(72.),
        displayed: demo(144.),
        generated: Some(true),
        ..Default::default()
    };
    let usage = Usage {
        total_ram: Some(32000000000),
        total_vram: Some(16000000000),
        pc: Resources {
            ram: Some(16320000000),
            vram: Some(6720000000),
            cpu: Some(34.),
            gpu: Some(78.),
        },
        game: Resources {
            ram: Some(6120000000),
            vram: Some(5340000000),
            cpu: Some(22.),
            gpu: Some(74.),
        },
        ..Default::default()
    };
    lines(
        layout,
        &rows,
        &usage,
        &Traces::default(),
        &stats,
        "PresentMon",
    )
}
