//! A quantity is independent of the dashboard grid and of physical pixels.
//! Keep old ScreenNGine kind names on disk so pre-existing layouts still load.
use super::{Kind, Snapshot, Widget};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    CpuLoad,
    CpuTemp,
    GpuLoad,
    GpuMemory,
    GpuTemp,
    Ram,
    Fps,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub value: f64,
    pub text: String,
    /// Only a true percentage has a natural upper bound.
    pub fraction: Option<f32>,
}

impl Metric {
    pub const ALL: [Self; 7] = [
        Self::CpuLoad,
        Self::CpuTemp,
        Self::GpuLoad,
        Self::GpuMemory,
        Self::GpuTemp,
        Self::Ram,
        Self::Fps,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::CpuLoad => crate::t!("screenui.cpu"),
            Self::GpuLoad => crate::t!("screenui.gpu"),
            Self::GpuMemory => "VRAM",
            Self::CpuTemp => "CPU °C",
            Self::GpuTemp => "GPU °C",
            Self::Ram => crate::t!("screenui.ram"),
            Self::Fps => "FPS",
        }
    }
    pub(super) fn short(self) -> &'static str {
        match self {
            Self::CpuLoad | Self::CpuTemp => "CPU",
            Self::GpuLoad | Self::GpuTemp => "GPU",
            Self::GpuMemory => "VRAM",
            Self::Ram => "RAM",
            Self::Fps => "FPS",
        }
    }
    pub fn kind(self) -> Kind {
        match self {
            Self::CpuLoad => Kind::CpuLoad,
            Self::CpuTemp => Kind::CpuTemp,
            Self::GpuLoad => Kind::GpuLoad,
            Self::GpuMemory => Kind::GpuMemory,
            Self::GpuTemp => Kind::GpuTemp,
            Self::Ram => Kind::Ram,
            Self::Fps => Kind::Fps,
        }
    }
    pub fn from_kind(kind: Kind) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.kind() == kind)
    }
}

impl Snapshot {
    /// Non-blocking. Register demand on the very same worker the compositor
    /// uses. An inactive dashboard lets the requests expire automatically.
    pub fn sample(metrics: impl IntoIterator<Item = Metric>) -> Self {
        let widgets: Vec<_> = metrics.into_iter().map(|m| Widget::new(m.kind())).collect();
        Self::read(&widgets, false, false)
    }

    pub(super) fn number(&self, metric: Metric) -> Option<f64> {
        use Metric::*;
        match metric {
            CpuLoad => self.cpu,
            CpuTemp => self.cpu_temp,
            GpuLoad => self.gpu,
            GpuMemory => self.gpu_memory,
            GpuTemp => self.gpu_temp,
            Ram => self.ram,
            Fps => self.fps,
        }
        .filter(|v| v.is_finite())
    }
    pub fn reading(&self, metric: Metric) -> Option<Reading> {
        use Metric::*;
        let value = self.number(metric)?;
        let unit = match metric {
            CpuLoad | GpuLoad | GpuMemory | Ram => "%",
            CpuTemp | GpuTemp => "°C",
            Fps => "",
        };
        let fraction = (unit == "%").then(|| (value / 100.).clamp(0., 1.) as f32);
        Some(Reading {
            value,
            text: format!("{value:.0}{unit}"),
            fraction,
        })
    }
}

/// One trace per visible measurement. Rendering a second frame of a single
/// sample must not double the apparent sampling frequency.
#[derive(Clone, Debug, Default)]
pub struct History {
    last: Option<(Metric, std::time::Instant)>,
    values: std::collections::VecDeque<f64>,
}

impl History {
    pub(crate) fn example(values: impl Iterator<Item = f64>) -> Self {
        Self {
            last: None,
            values: values.collect(),
        }
    }
    pub fn observe(&mut self, snapshot: &Snapshot, metric: Metric) {
        let Some((at, value)) = snapshot.measured[metric as usize]
            .or(snapshot.sampled)
            .zip(snapshot.number(metric))
        else {
            self.last = None;
            self.values.clear();
            return;
        };
        if let Some((old, last)) = self.last {
            if old != metric || at.saturating_duration_since(last) >= super::FRESH {
                self.values.clear();
            } else if at <= last {
                return;
            }
        }
        if self.values.len() >= 60 {
            self.values.pop_front();
        }
        self.last = Some((metric, at));
        self.values.push_back(value);
    }
    /// Baseline and span for both pixel and desktop graphs. Percentages
    /// have fixed endpoints. Temperature and FPS follow the observed range.
    pub fn scale(&self, metric: Metric) -> (f64, f64) {
        use Metric::*;
        match metric {
            CpuLoad | GpuLoad | GpuMemory | Ram => (0., 100.),
            CpuTemp | GpuTemp | Fps if !self.values.is_empty() => {
                let low = self.values.iter().copied().fold(f64::INFINITY, f64::min);
                let high = self
                    .values
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max);
                let span = (high - low).max(10.);
                let bottom = low + (high - low - span) / 2.;
                (
                    if metric == Fps {
                        bottom.max(0.)
                    } else {
                        bottom
                    },
                    span,
                )
            }
            _ => (0., 10.),
        }
    }
    pub fn values(&self) -> &std::collections::VecDeque<f64> {
        &self.values
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_never_fills_a_gap_with_made_up_values() {
        let now = std::time::Instant::now();
        let mut history = History::default();
        for i in 0..65 {
            let frame = Snapshot {
                sampled: Some(now + std::time::Duration::from_secs(i)),
                cpu: Some(i as f64),
                ..Default::default()
            };
            history.observe(&frame, Metric::CpuLoad);
            history.observe(&frame, Metric::CpuLoad);
        }
        assert_eq!(history.values().len(), 60);
        assert_eq!(history.values().front(), Some(&5.));
        history.observe(
            &Snapshot {
                sampled: Some(now + std::time::Duration::from_secs(75)),
                cpu: Some(0.),
                ..Default::default()
            },
            Metric::CpuLoad,
        );
        assert_eq!(history.values().len(), 1);
        history.observe(&Snapshot::default(), Metric::CpuLoad);
        assert!(history.values().is_empty());
    }
    #[test]
    fn both_surfaces_share_units_missing_data_and_true_zero() {
        let data = Snapshot {
            cpu: Some(0.),
            cpu_temp: Some(f64::NAN),
            gpu: Some(82.),
            gpu_temp: Some(68.),
            ram: Some(54.),
            ..Default::default()
        };
        for metric in Metric::ALL {
            let w = Widget::new(metric.kind());
            assert_eq!(Metric::from_kind(w.kind), Some(metric));
            let reading = data.reading(metric);
            assert!(
                data.value(&w)
                    .ends_with(reading.as_ref().map_or("—", |r| r.text.as_str()))
            );
        }
        assert_eq!(data.reading(Metric::CpuLoad).unwrap().fraction, Some(0.));
        assert_eq!(data.reading(Metric::GpuTemp).unwrap().fraction, None);
        assert!(data.reading(Metric::CpuTemp).is_none());
        assert!(data.reading(Metric::Fps).is_none());
    }
}
