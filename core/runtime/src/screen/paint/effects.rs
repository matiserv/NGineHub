//! Czas i historia należą do jednego renderera, nie do widżetu. Zmiana
//! klatki unieważnia wyłącznie obszar odpowiedniej warstwy.
use super::{Kind, Rect, RgbImage, telemetry};
use crate::oled::{
    self, Source,
    render::{self, Month, Painter},
};
use crate::screen::{Feeds, Instrument};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Effects {
    painter: Painter,
    data: oled::Live,
    feeds: Feeds,
    external: bool,
    graphs: std::collections::HashMap<Source, Instant>,
    origin: Option<Instant>,
    /// Galeria widżetów: przykładowe dane zamiast czujników i dźwięku.
    example: bool,
    history: std::collections::HashMap<telemetry::Metric, telemetry::History>,
    pub(super) keys: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Graphic {
    Instrument(Instrument, u64),
    Battery(crate::device::Battery),
    Motion(oled::Scene, u64, oled::Time, u32),
    Clock { analog: bool, time: oled::Time },
    Calendar(Month),
    Moon(u8),
    Graph(telemetry::Metric, Instant),
    Progress(u32, u32),
    Gradient,
    Aurora(u64),
}

impl Effects {
    pub(super) fn prepare(
        &mut self,
        source: Option<(&oled::Live, Feeds)>,
        snapshot: &telemetry::Snapshot,
        sound: bool,
    ) {
        self.external = source.is_some();
        if let Some((live, feeds)) = source {
            self.feeds = feeds;
            self.data.time = live.time;
            self.data.mix = live.mix;
            self.data.stats = live.stats;
            self.data.mic_level = live.mic_level;
            self.data.mic_muted = live.mic_muted;
            self.data.battery = live.battery;
            self.data.spare = live.spare;
            self.data.charging = live.charging;
            self.data.pace = live.pace;
            self.data.spectrum.clone_from(&live.spectrum);
        } else {
            self.feeds = Feeds::default();
            let mut spectrum = std::mem::take(&mut self.data.spectrum);
            spectrum.clear();
            self.data = oled::Live {
                spectrum,
                time: telemetry::clock().unwrap_or_default(),
                ..Default::default()
            };
            if sound {
                crate::spectrum::bands_into(&mut self.data.spectrum);
            }
        }
        if !self.external || self.feeds.shared_stats {
            if let Some(cpu) = snapshot.cpu {
                self.data.stats.cpu = (cpu / 100.) as f32;
            }
            if let Some(ram) = snapshot.ram {
                self.data.stats.memory = (ram / 100.) as f32;
            }
            if snapshot.gpu.is_some()
                || snapshot.gpu_temp.is_some()
                || snapshot.gpu_memory.is_some()
            {
                self.data.stats.gpu = Some(oled::Gpu {
                    load: (snapshot.gpu.unwrap_or_default() / 100.) as f32,
                    memory: (snapshot.gpu_memory.unwrap_or_default() / 100.) as f32,
                    temperature: snapshot.gpu_temp.unwrap_or_default() as u32,
                });
            }
        }
    }

    /// Dane galerii. Wykresy mają od razu pełną historię.
    pub(super) fn prepare_example(&mut self, live: &oled::Live) {
        let tick = self.tick(Instant::now());
        self.keys = tick as u32 / 5;
        self.data.clone_from(live);
        for (n, band) in self.data.spectrum.iter_mut().enumerate() {
            let wave = (tick as f32 * (0.11 + n as f32 % 5. * 0.02) + n as f32).sin();
            *band = (f32::from(*band) * (0.75 + 0.25 * wave)) as u8;
        }
        if std::mem::replace(&mut self.example, true) {
            return;
        }
        for source in Source::ALL {
            for n in 0..128 {
                self.painter.sample(source, example_level(n));
            }
        }
        for metric in telemetry::Metric::ALL {
            let levels = (0..60).map(|n| f64::from(example_level(n)) * 100.);
            self.history
                .insert(metric, telemetry::History::example(levels));
        }
    }

    fn available(&self, source: Source, snapshot: &telemetry::Snapshot) -> bool {
        if self.example {
            return true;
        }
        match source {
            Source::Cpu => snapshot.cpu.is_some(),
            Source::Memory => snapshot.ram.is_some(),
            Source::Gpu => snapshot.gpu.is_some(),
            Source::GpuTemp => snapshot.gpu_temp.is_some(),
            Source::GpuMemory => snapshot.gpu_memory.is_some(),
            _ if self.external => self.feeds.available(&self.data, source),
            Source::Minute | Source::Day | Source::Year => true,
            _ => false,
        }
    }

    fn tick(&mut self, now: Instant) -> u64 {
        // Limituje przeliczanie animacji nawet przy częstym odświeżaniu UI.
        (now.saturating_duration_since(*self.origin.get_or_insert(now))
            .as_millis()
            / 40) as u64
    }

    pub(super) fn graph_metric(kind: Kind) -> Option<telemetry::Metric> {
        match kind {
            Kind::CpuGraph => Some(telemetry::Metric::CpuLoad),
            Kind::Instrument(item @ Instrument::Graph(_)) => {
                telemetry::Metric::from_kind(item.local()?)
            }
            _ => None,
        }
    }

    /// Podpis albo wartość jako zwykły tekst. `None`: brak pomiaru.
    pub(super) fn reading(&self, item: Instrument, data: &telemetry::Snapshot) -> Option<String> {
        match item {
            Instrument::Caption(source) => Some(source.label().to_owned()),
            Instrument::Value(source, label) if self.available(source, data) => {
                let value = self.data.text(source);
                Some(if label {
                    format!("{} {value}", source.label())
                } else {
                    value
                })
            }
            _ => None,
        }
    }

    pub(super) fn graphic(
        &mut self,
        kind: Kind,
        data: &telemetry::Snapshot,
        now: Instant,
    ) -> Option<Graphic> {
        if let Some(metric) = Self::graph_metric(kind) {
            let history = self.history.entry(metric).or_default();
            if !self.example {
                history.observe(data, metric);
            }
            // The compositor uses a labelled value until there is a real interval.
            return (history.values().len() >= 2).then_some(Graphic::Graph(metric, data.sampled?));
        }
        Some(match kind {
            Kind::Instrument(item) => {
                if let Some(source) = item.element().source() {
                    if !self.available(source, data) {
                        self.graphs.remove(&source);
                        self.painter.clear_graph(source);
                        return None;
                    }
                    if !self.example && matches!(item, Instrument::Graph(_)) {
                        let at = if item.element().needs_stats() {
                            data.sampled?
                        } else {
                            now
                        };
                        let last = self.graphs.get(&source);
                        if last.is_none_or(|t| {
                            at.saturating_duration_since(*t) >= Duration::from_millis(500)
                        }) {
                            if last.is_some_and(|t| {
                                at.saturating_duration_since(*t) >= Duration::from_secs(5)
                            }) {
                                self.painter.clear_graph(source);
                            }
                            self.painter.sample(source, self.data.level(source));
                            self.graphs.insert(source, at);
                        }
                    }
                }
                let tick = match item {
                    Instrument::Battery if self.data.battery.is_none() => return None,
                    Instrument::Spectrum(_) if self.data.spectrum.is_empty() => return None,
                    Instrument::Line | Instrument::Frame | Instrument::Symbol(_) => 0,
                    _ => self.tick(now),
                };
                Graphic::Instrument(item, tick)
            }
            Kind::Motion(scene) => {
                let time = if scene == oled::Scene::Bounce {
                    telemetry::clock()?
                } else {
                    oled::Time::default()
                };
                let keys = if scene == oled::Scene::Cat {
                    self.keys
                } else {
                    0
                };
                Graphic::Motion(scene, self.tick(now), time, keys)
            }
            Kind::Analog | Kind::Binary => Graphic::Clock {
                analog: kind == Kind::Analog,
                time: telemetry::clock()?,
            },
            Kind::Calendar => Graphic::Calendar(telemetry::month()?),
            Kind::Moon => Graphic::Moon(telemetry::moon()),
            Kind::TrackBar => Graphic::Progress(data.position?, data.length.filter(|n| *n > 0)?),
            Kind::Gradient => Graphic::Gradient,
            Kind::Aurora => Graphic::Aurora(self.tick(now)),
            _ => return None,
        })
    }

    pub(super) fn draw(
        &mut self,
        effect: Graphic,
        ink: [u8; 3],
        canvas: &mut RgbImage,
        area: Rect,
        clip: Rect,
    ) {
        let mut live = oled::Live::default();
        let mut elapsed = Duration::ZERO;
        // Zachowaj proporcje na dużych ekranach LCD i ogranicz koszt scen
        // pikselowych do ich natywnej rozdzielczości logicznej.
        let max_width = if matches!(effect, Graphic::Instrument(Instrument::Graph(_), _)) {
            128.
        } else {
            256.
        };
        let scale = (area.w as f32 / max_width)
            .max(area.h as f32 / 128.)
            .max(1.);
        let dimension = |n: u32| (n as f32 / scale).round().max(1.) as u16;
        let (w, h) = (dimension(area.w), dimension(area.h));
        let whole = (usize::from(w), usize::from(h));
        let kind = match effect {
            Graphic::Calendar(month) => {
                let mask = self.painter.calendar(whole, month);
                return stamp(&mask, ink, canvas, area, clip);
            }
            Graphic::Moon(phase) => {
                let mask = render::moon(whole, f32::from(phase) / 64.);
                return stamp(&mask, ink, canvas, area, clip);
            }
            Graphic::Instrument(instrument, tick) => {
                elapsed = Duration::from_millis(tick.saturating_mul(40));
                if matches!(instrument, Instrument::Spectrum(_)) {
                    self.painter.peaks(&self.data, elapsed);
                }
                instrument.element()
            }
            Graphic::Battery(battery) => {
                live.battery = Some(battery.percent);
                live.charging = battery.charging.unwrap_or(false);
                oled::Kind::Battery
            }
            Graphic::Gradient => return color(canvas, area, clip, ink, None),
            Graphic::Aurora(tick) => return color(canvas, area, clip, ink, Some(tick)),
            Graphic::Motion(scene, tick, time, keys) => {
                live.time = time;
                live.keys = keys;
                elapsed = Duration::from_millis(tick.saturating_mul(40));
                oled::Kind::Motion(scene)
            }
            Graphic::Clock { analog, time } => {
                live.time = time;
                if analog {
                    oled::Kind::Analog { seconds: true }
                } else {
                    oled::Kind::Binary
                }
            }
            Graphic::Graph(metric, _) => {
                let Some(history) = self.history.get(&metric) else {
                    return;
                };
                let samples = history.values();
                if samples.len() < 2 {
                    return;
                }
                let (bottom, span) = history.scale(metric);
                let y = |v: f64| {
                    ((1. - ((v - bottom) / span).clamp(0., 1.)) * f64::from(area.h - 1)).round()
                        as u32
                };
                let height_at = |x: u32| {
                    let pos =
                        f64::from(x) * (samples.len() - 1) as f64 / f64::from((area.w - 1).max(1));
                    let i = pos.floor() as usize;
                    let a = samples[i];
                    let b = samples.get(i + 1).copied().unwrap_or(a);
                    y(a + (b - a) * pos.fract())
                };
                for x in clip.x..clip.x + clip.w {
                    let u = x - area.x;
                    let first = area.y + height_at(u.saturating_sub(1));
                    let last = area.y + height_at(u);
                    let top = first.min(last).max(clip.y);
                    let end = (first.max(last) + (area.h / 20).clamp(1, 4)).min(clip.y + clip.h);
                    for row in top..end {
                        canvas.get_pixel_mut(x, row).0 = ink;
                    }
                }
                return;
            }
            Graphic::Progress(position, length) => {
                live.track = Some(oled::Track {
                    position: position as f32,
                    length: length as f32,
                    ..Default::default()
                });
                oled::Kind::TrackBar
            }
        };
        let mut item = oled::Item {
            kind,
            w,
            h,
            ..Default::default()
        };
        if let oled::Kind::Value { source, label } = item.kind
            && let Some(size) = value_size(source, label, w, h)
        {
            (item.size, item.align) = (size, oled::Align::Center);
        }
        let input = if matches!(effect, Graphic::Instrument(..)) {
            &self.data
        } else {
            &live
        };
        let mask = self.painter.item(&item, input, elapsed);
        stamp(&mask, ink, canvas, area, clip);
    }
}

/// Powiększa jednobitowy obraz do pola widżetu.
fn stamp(mask: &render::Bitmap, ink: [u8; 3], canvas: &mut RgbImage, area: Rect, clip: Rect) {
    clip.pixels(canvas, |x, y, dst| {
        let x = (x - area.x) as usize * mask.width() / area.w as usize;
        let y = (y - area.y) as usize * mask.height() / area.h as usize;
        if mask.get(x, y) {
            *dst = ink;
        }
    });
}

/// Największe pismo, w którym mieści się każda wartość źródła. Zależy od
/// najdłuższego napisu, więc liczba nie zmienia rozmiaru razem z odczytem.
/// Małe pola ze starszych projektów zachowują zwykłe pismo.
fn value_size(source: Source, label: bool, w: u16, h: u16) -> Option<u8> {
    let longest = match source {
        Source::Download | Source::Upload => 5,
        _ => 4,
    } + if label {
        source.label().chars().count() as u16 + 1
    } else {
        0
    };
    [(20, 10), (15, 9), (13, 7)]
        .into_iter()
        .find(|(tall, wide)| h > *tall && w >= wide * longest)
        .map(|(tall, _)| tall as u8)
}

/// Spokojna fala z jednym szczytem, podobna do prawdziwego obciążenia.
fn example_level(n: usize) -> f32 {
    let x = n as f32 * 0.17;
    let bump = (-(x % 7. - 4.).powi(2)).exp() * 0.35;
    0.35 + 0.13 * x.sin() + 0.08 * (x * 2.7).sin() + bump
}

/// Zorza wykorzystuje dwa pasma o różnych częstotliwościach. Trygonometria
/// jest liczona raz na kolumnę, bez tworzenia kolejnego bufora całej klatki.
fn color(canvas: &mut RgbImage, area: Rect, clip: Rect, base: [u8; 3], tick: Option<u64>) {
    let [r, g, b] = base;
    let second = if r.abs_diff(g).max(b.abs_diff(g)) < 24 {
        [68, 100, 235]
    } else {
        [b, r, g]
    };
    let mix = |a: [u8; 3], b: [u8; 3], weight: f32| {
        let weight = weight.clamp(0., 1.);
        std::array::from_fn(|i| {
            (f32::from(a[i]) * (1. - weight) + f32::from(b[i]) * weight).round() as u8
        })
    };
    if let Some(tick) = tick {
        let t = (tick % 90_000) as f32 * 0.04;
        let bands: Vec<_> = (clip.x..clip.x + clip.w)
            .map(|x| {
                let u = (x - area.x) as f32 / area.w as f32;
                let veil =
                    0.5 + (u * 5. + t * 0.48).sin() * 0.16 + (u * 15. - t * 0.7).sin() * 0.05;
                let hue = 0.42 + (u * 6. + t * 0.34).cos() * 0.4;
                (veil, mix(base, second, hue))
            })
            .collect();
        clip.pixels(canvas, |x, y, dst| {
            let (veil, hue) = bands[(x - clip.x) as usize];
            let dy = (y - area.y) as f32 / area.h as f32 - veil;
            let k = if dy < 0. { 2.0 } else { 6.5 };
            let glow = (1. - dy.abs() * k).max(0.);
            *dst = mix([3, 5, 18], hue, glow * glow);
        });
    } else {
        let extent = (area.w + area.h - 2).max(1) as f32;
        clip.pixels(canvas, |x, y, dst| {
            *dst = mix(base, second, ((x - area.x) + (y - area.y)) as f32 / extent);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_temperature_needs_neither_vram_nor_gpu_load() {
        let data = telemetry::Snapshot {
            gpu_temp: Some(67.),
            ..Default::default()
        };
        let mut fx = Effects::default();
        fx.prepare(
            Some((
                &oled::Live::default(),
                Feeds {
                    shared_stats: true,
                    ..Default::default()
                },
            )),
            &data,
            false,
        );
        assert!(fx.available(Source::GpuTemp, &data));
        assert!(!fx.available(Source::Gpu, &data));
        assert!(!fx.available(Source::GpuMemory, &data));
        assert_eq!(fx.data.stats.gpu.unwrap().temperature, 67);
    }
    #[test]
    fn imported_graphs_keep_vram_separate_and_temperatures_above_one_hundred() {
        use telemetry::Metric;
        let mut fx = Effects::default();
        let now = Instant::now();
        let vram = Kind::Instrument(Instrument::Graph(Source::GpuMemory));
        let temp = Kind::Instrument(Instrument::Graph(Source::GpuTemp));
        let mut data = telemetry::Snapshot {
            gpu: Some(12.),
            gpu_memory: Some(74.),
            gpu_temp: Some(101.),
            sampled: Some(now),
            ..Default::default()
        };
        for kind in [vram, temp] {
            assert!(fx.graphic(kind, &data, now).is_none());
        }
        let next = now + Duration::from_secs(1);
        data.sampled = Some(next);
        data.gpu_temp = Some(105.);
        assert!(matches!(
            fx.graphic(vram, &data, next),
            Some(Graphic::Graph(Metric::GpuMemory, _))
        ));
        assert_eq!(fx.history[&Metric::GpuMemory].values().back(), Some(&74.));
        assert!(fx.graphic(temp, &data, next).is_some());
        assert_eq!(
            fx.history[&Metric::GpuTemp].scale(Metric::GpuTemp),
            (98., 10.)
        );
        data.gpu_memory = None;
        assert!(fx.graphic(vram, &data, next).is_none());
        assert_eq!(
            data.value(&super::super::Widget::new(Kind::GpuMemory)),
            "VRAM —"
        );
    }
    #[test]
    fn missing_progress_has_no_empty_bar_and_zero_is_valid() {
        let mut fx = Effects::default();
        let now = Instant::now();
        let mut snapshot = telemetry::Snapshot::default();
        assert!(fx.graphic(Kind::TrackBar, &snapshot, now).is_none());
        snapshot.position = Some(0);
        snapshot.length = Some(125);
        assert!(matches!(
            fx.graphic(Kind::TrackBar, &snapshot, now),
            Some(Graphic::Progress(0, 125))
        ));
    }

    #[test]
    fn only_a_new_cpu_sample_advances_the_graph_and_missing_clears_it() {
        let mut fx = Effects::default();
        let now = Instant::now();
        let mut snapshot = telemetry::Snapshot {
            cpu: Some(100.),
            sampled: Some(now),
            ..Default::default()
        };
        let area = Rect {
            x: 0,
            y: 0,
            w: 8,
            h: 4,
        };
        let paint = |fx: &mut Effects, snapshot: &telemetry::Snapshot| {
            let effect = fx.graphic(Kind::CpuGraph, snapshot, now)?;
            let mut canvas = RgbImage::new(area.w, area.h);
            fx.draw(effect, [255; 3], &mut canvas, area, area);
            Some(canvas)
        };
        let initial = paint(&mut fx, &snapshot);
        assert_eq!(paint(&mut fx, &snapshot), initial);
        assert!(initial.is_none());
        snapshot.sampled = Some(now + Duration::from_secs(1));
        let plot = paint(&mut fx, &snapshot).unwrap();
        for x in 0..area.w {
            assert_eq!(plot.get_pixel(x, 0).0, [255; 3]);
        }
        assert!(
            fx.graphic(Kind::CpuGraph, &telemetry::Snapshot::default(), now)
                .is_none()
        );
        assert_eq!(paint(&mut fx, &snapshot), initial);
    }

    #[test]
    fn animation_uses_elapsed_time_and_never_escapes_the_round_mask() {
        let mut fx = Effects::default();
        let now = Instant::now();
        let snapshot = telemetry::Snapshot::default();
        let mut step = |ms| {
            fx.graphic(Kind::Aurora, &snapshot, now + Duration::from_millis(ms))
                .unwrap()
        };
        assert!(step(0) == step(39));
        assert!(step(40) != step(0));
        let area = Rect {
            x: 0,
            y: 0,
            w: 64,
            h: 64,
        };
        let mut frame = RgbImage::new(64, 64);
        fx.draw(Graphic::Aurora(0), [130, 255, 190], &mut frame, area, area);
        let mut next = frame.clone();
        fx.draw(Graphic::Aurora(50), [130, 255, 190], &mut next, area, area);
        assert_ne!(frame, next);
        let display = crate::screen::Display {
            width: 64,
            height: 64,
            round: true,
            mono: false,
        };
        let result = super::super::finish(frame, &Default::default(), display, (0, 0));
        assert_eq!(&result.rgb[..3], &[0; 3]);
    }
}
