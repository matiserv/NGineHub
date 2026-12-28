//! Elementy sterowane przez wspólną migawkę działającego silnika.
//! Dostawca nie przekazuje kontrolek, dowolnego kodu ani adresów plików.
use super::{Kind, Layout};
use crate::oled::{self, Source, SpectrumStyle, Symbol};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    Caption(Source),
    Value(Source, bool),
    Bar(Source),
    Ring(Source),
    Gauge(Source),
    Column(Source),
    Cells(Source),
    Graph(Source),
    Spectrum(SpectrumStyle),
    Battery,
    Symbol(Symbol),
    Frame,
    Line,
}

impl Instrument {
    pub fn label(self) -> &'static str {
        match self {
            Self::Caption(source) => source.name(),
            Self::Value(..) => crate::t!("oled.item.value"),
            Self::Bar(_) => crate::t!("oled.item.bar"),
            Self::Ring(_) => crate::t!("oled.item.ring"),
            Self::Gauge(_) => crate::t!("oled.item.gauge"),
            Self::Column(_) => crate::t!("oled.item.column"),
            Self::Cells(_) => crate::t!("oled.item.cells"),
            Self::Graph(_) => crate::t!("oled.item.graph"),
            Self::Spectrum(_) => crate::t!("oled.item.spectrum"),
            Self::Battery => crate::t!("oled.item.battery"),
            Self::Symbol(_) => crate::t!("oled.item.symbol"),
            Self::Frame => crate::t!("oled.item.frame"),
            Self::Line => crate::t!("oled.spectrum.line"),
        }
    }
    pub(super) fn element(self) -> oled::Kind {
        match self {
            Self::Caption(source) => oled::Kind::Caption(source),
            Self::Value(source, label) => oled::Kind::Value { source, label },
            Self::Bar(source) => oled::Kind::Bar(source),
            Self::Ring(source) => oled::Kind::Ring(source),
            Self::Gauge(source) => oled::Kind::Gauge(source),
            Self::Column(source) => oled::Kind::Column(source),
            Self::Cells(source) => oled::Kind::Cells(source),
            Self::Graph(source) => oled::Kind::Graph(source),
            Self::Spectrum(style) => oled::Kind::Spectrum(style),
            Self::Battery => oled::Kind::Battery,
            Self::Symbol(symbol) => oled::Kind::Symbol(symbol),
            Self::Frame => oled::Kind::Frame,
            Self::Line => oled::Kind::Line,
        }
    }
    /// Dane wskaźnika. `None`: element nie ma źródła do wyboru.
    pub fn source(self) -> Option<Source> {
        match self {
            Self::Caption(_) => None,
            _ => self.element().source(),
        }
    }

    /// Ten sam element z innymi danymi.
    pub fn with_source(self, source: Source) -> Self {
        match self {
            Self::Caption(_) => Self::Caption(source),
            Self::Value(_, label) => Self::Value(source, label),
            Self::Bar(_) => Self::Bar(source),
            Self::Ring(_) => Self::Ring(source),
            Self::Gauge(_) => Self::Gauge(source),
            Self::Column(_) => Self::Column(source),
            Self::Cells(_) => Self::Cells(source),
            Self::Graph(_) => Self::Graph(source),
            Self::Spectrum(_) | Self::Battery | Self::Symbol(_) | Self::Frame | Self::Line => self,
        }
    }

    pub(crate) fn local(self) -> Option<Kind> {
        match self.element().source()? {
            Source::Cpu => Some(Kind::CpuLoad),
            Source::Memory => Some(Kind::Ram),
            Source::Gpu => Some(Kind::GpuLoad),
            Source::GpuMemory => Some(Kind::GpuMemory),
            Source::GpuTemp => Some(Kind::GpuTemp),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Demand {
    pub music: bool,
    pub stats: bool,
    pub gpu: bool,
    pub sound: bool,
    pub keys: bool,
    pub animated: bool,
}

impl Layout {
    /// Tylko aktywna strona zgłasza zapotrzebowanie na dane.
    pub fn demand(&self) -> Demand {
        let mut demand = Demand::default();
        for widget in &self.widgets {
            match widget.kind {
                Kind::Track | Kind::Artist | Kind::TrackTime | Kind::TrackBar => {
                    demand.music = true
                }
                Kind::CpuGraph | Kind::CpuLoad | Kind::Ram => demand.stats = true,
                Kind::GpuLoad | Kind::GpuMemory | Kind::GpuTemp => {
                    demand.stats = true;
                    demand.gpu = true;
                }
                Kind::Motion(scene) => {
                    demand.animated = true;
                    demand.keys |= scene == oled::Scene::Cat;
                }
                Kind::Aurora | Kind::Media | Kind::Rgb => demand.animated = true,
                Kind::Instrument(item) => {
                    let kind = item.element();
                    demand.stats |= kind.needs_stats();
                    demand.gpu |= kind.needs_gpu();
                    demand.keys |= kind.source() == Some(Source::Typing);
                    demand.sound |= matches!(item, Instrument::Spectrum(_));
                    demand.animated |= demand.sound || matches!(item, Instrument::Battery);
                }
                _ => {}
            }
        }
        demand
    }
}

/// Dostępność źródeł, których silnik używa już przy generowaniu Live.
/// Czas dotyczy ostatniego zakończonego pomiaru, nie odświeżenia ekranu.
#[derive(Clone, Copy, Default)]
pub struct Feeds {
    /// The engine consumes core telemetry directly. Read independent fields
    /// before the all-or-none conversion to the old OLED Stats structure.
    pub shared_stats: bool,
    pub stats: Option<Instant>,
    pub music: Option<Instant>,
    pub mix: bool,
    pub mic: bool,
    pub keys: bool,
}

impl Feeds {
    pub(crate) fn fresh(at: Option<Instant>) -> bool {
        at.is_some_and(|t| t.elapsed() < crate::telemetry::FRESH)
    }
    pub(super) fn available(self, live: &oled::Live, source: Source) -> bool {
        match source {
            Source::Game | Source::Chat => self.mix,
            Source::Mic => self.mic,
            Source::Typing => self.keys,
            Source::Battery => live.battery.is_some(),
            Source::Spare => live.spare.is_some(),
            Source::Minute | Source::Day | Source::Year => true,
            Source::Gpu | Source::GpuTemp | Source::GpuMemory => {
                Self::fresh(self.stats) && live.stats.gpu.is_some()
            }
            _ => Self::fresh(self.stats),
        }
    }
}
