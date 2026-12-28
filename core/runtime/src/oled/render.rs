//! Rysuje strony ekranów OLED. Używa tego silnik i podgląd w panelu.

mod bitmap;
mod change;
mod gauges;
mod picture;
mod scenes;
mod symbols;
mod text;

use std::collections::{HashMap, VecDeque};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ngine_core::oled::{
    Align, Area, Item, Kind, Live, Page, SPECTRUM, Source, SpectrumStyle, Tone,
};

pub use bitmap::Bitmap;
pub use change::{LENGTH as TRANSITION, blend};
pub(crate) use gauges::{Month, moon};
pub use picture::Picture;
pub use text::{Fonts, caption};

/// Tyle próbek pamięta wykres, po jednej na pół sekundy.
const HISTORY: usize = 128;
const HISTORY_STEP: Duration = Duration::from_millis(500);

type PictureKey = (PathBuf, Area, Tone);

/// Rysuje strony i pamięta to, co się w nich rusza.
#[derive(Default)]
pub struct Painter {
    fonts: Fonts,
    /// `None`: pliku nie da się wczytać. Nie próbujemy go czytać co klatkę.
    pictures: HashMap<PictureKey, Option<Picture>>,
    history: HashMap<Source, VecDeque<f32>>,
    sampled: Option<Duration>,
    peaks: [f32; SPECTRUM],
    drawn: Duration,
    scenes: scenes::Memory,
}

impl Painter {
    pub fn page(&mut self, area: Area, page: &Page, live: &Live, now: Duration) -> Bitmap {
        self.page_when(area, page, live, now, |_| true)
    }

    /// Old snapshots do not encode missing CPU or RAM samples. Use the
    /// provider's validity flags for both the readout and its history.
    pub(crate) fn page_when(
        &mut self,
        area: Area,
        page: &Page,
        live: &Live,
        now: Duration,
        available: impl Fn(Source) -> bool,
    ) -> Bitmap {
        self.remember_when(live, now, &available);
        let mut out = Bitmap::new(area.0, area.1);
        let low = live.spectrum.iter().take(6).max();
        let bass = low.map_or(0.0, |v| *v as f32 / 255.0);
        for item in &page.items {
            let field = if let Some(source) = item.kind.source()
                && !available(source)
            {
                let text = if matches!(item.kind, Kind::Value { label: true, .. }) {
                    format!("{} –", source.label())
                } else {
                    "–".to_owned()
                };
                self.item(
                    &Item {
                        kind: Kind::Text(text),
                        ..item.clone()
                    },
                    live,
                    now,
                )
            } else {
                self.item(item, live, now)
            };
            if let Some((field, dx, dy)) = change::stir(field, item.stir, bass, now) {
                out.stamp(&field, item.x as i32 + dx, item.y as i32 + dy, item.invert);
            }
        }
        out
    }

    pub fn has_history(&self) -> bool {
        self.sampled.is_some()
    }

    /// Dopisuje wykresom nową próbkę i opuszcza szczyty widma.
    pub fn remember(&mut self, live: &Live, now: Duration) {
        self.remember_when(live, now, |_| true);
    }

    fn remember_when(&mut self, live: &Live, now: Duration, available: impl Fn(Source) -> bool) {
        if self
            .sampled
            .is_none_or(|at| now.saturating_sub(at) >= HISTORY_STEP)
        {
            self.sampled = Some(now);
            for source in Source::ALL {
                if available(source) {
                    self.sample(source, live.level(source));
                } else {
                    self.clear_graph(source);
                }
            }
        }
        self.peaks(live, now);
    }
    pub(crate) fn peaks(&mut self, live: &Live, now: Duration) {
        let fall = now.saturating_sub(self.drawn).as_secs_f32() * 0.6;
        self.drawn = now;
        for (peak, band) in self.peaks.iter_mut().zip(&live.spectrum) {
            *peak = (*peak - fall).max(*band as f32 / 255.0);
        }
    }

    /// Dopisuje wyłącznie bieżący pomiar. ScreenNGine nie potrzebuje
    /// fikcyjnych danych ani historii pozostałych czujników.
    pub(crate) fn sample(&mut self, source: Source, value: f32) {
        let line = self.history.entry(source).or_default();
        line.push_back(value.clamp(0., 1.));
        if line.len() > HISTORY {
            line.pop_front();
        }
    }
    pub(crate) fn clear_graph(&mut self, source: Source) {
        self.history.remove(&source);
    }
    /// Element na własnym polu, więc nie wyjdzie poza swoją ramkę.
    pub(crate) fn item(&mut self, item: &Item, live: &Live, now: Duration) -> Bitmap {
        let (w, h) = (item.w.clamp(1, 256) as usize, item.h.clamp(1, 128) as usize);
        let mut out = Bitmap::new(w, h);
        let (wide, high) = (w as i32, h as i32);
        match &item.kind {
            Kind::Time { seconds, twelve } => {
                self.write(&mut out, item, &live.time.clock(*seconds, *twelve), now);
            }
            Kind::Date(style) => self.write(&mut out, item, &live.time.date(*style), now),
            Kind::Text(_) | Kind::Caption(_) | Kind::Sample => {
                self.write(&mut out, item, item.kind.caption().unwrap_or_default(), now)
            }
            Kind::Title => {
                let title = live
                    .track
                    .as_ref()
                    .map_or(ngine_core::t!("oled.track.empty"), |t| &t.title);
                self.write(&mut out, item, title, now);
            }
            Kind::Artist => {
                let artist = live.track.as_ref().map_or("", |t| &t.artist);
                self.write(&mut out, item, artist, now);
            }
            Kind::TrackTime => {
                let clock = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
                let text = live.track.as_ref().map_or(String::new(), |t| {
                    if t.length > 0.0 && w > 60 {
                        format!("{} / {}", clock(t.position), clock(t.length))
                    } else {
                        clock(t.position)
                    }
                });
                self.write(&mut out, item, &text, now);
            }
            Kind::TrackBar => {
                let done = live.track.as_ref().filter(|t| t.length > 0.0);
                let done = done.map_or(0.0, |t| t.position / t.length);
                out.bar(0, 0, wide, high, done);
            }
            Kind::Value { source, label } => {
                let mut text = live.text(*source);
                if *label {
                    text = format!("{} {text}", source.label());
                }
                self.write(&mut out, item, &text, now);
            }
            Kind::Bar(source) => out.bar(0, 0, wide, high, live.level(*source)),
            Kind::Ring(source) => self.ring(&mut out, live.level(*source), &live.text(*source)),
            Kind::Gauge(source) => {
                let (value, text) = (live.level(*source), live.text(*source));
                gauges::dial(&mut self.fonts, &mut out, value, &text);
            }
            Kind::Column(source) => gauges::column(&mut out, live.level(*source)),
            Kind::Cells(source) => gauges::cells(&mut out, live.level(*source)),
            Kind::Graph(source) => self.graph(&mut out, *source),
            Kind::Battery => battery(&mut out, live, now),
            Kind::Spectrum(style) => self.spectrum(&mut out, live, *style),
            Kind::Analog { seconds } => analog(&mut out, live, *seconds),
            Kind::Binary => binary(&mut out, live),
            Kind::Motion(scene) => self
                .scenes
                .draw(&mut out, *scene, live, now, &mut self.fonts),
            Kind::Image { path, tone } => {
                if let Some(picture) = self.picture(path, (w, h), *tone) {
                    return picture.at(now).clone();
                }
                out.frame(0, 0, wide, high);
                let small = Item {
                    align: Align::Center,
                    ..Item::default()
                };
                self.write(&mut out, &small, ngine_core::t!("oled.image.empty"), now);
            }
            Kind::Symbol(symbol) => symbols::draw(&mut out, *symbol),
            Kind::Frame => out.frame(0, 0, wide, high),
            Kind::Line => out.fill(0, 0, wide, high, true),
        }
        out
    }

    pub(crate) fn calendar(&mut self, area: Area, month: Month) -> Bitmap {
        gauges::calendar(&mut self.fonts, area, month)
    }

    /// Napis w polu. Za długi przewija się w kółko.
    fn write(&mut self, out: &mut Bitmap, item: &Item, text: &str, now: Duration) {
        let drawn = self.fonts.render(text, item.font, item.size);
        let (width, room) = (drawn.width() as i32, out.width() as i32);
        let top = (out.height() as i32 - drawn.height() as i32) / 2;
        // Duże pismo ma odstęp po ostatniej literze, więc piksel nadmiaru
        // jeszcze niczego nie ucina.
        if width > room + 2 {
            let gap = 20;
            let shift = (now.as_millis() / 45 % (width + gap) as u128) as i32;
            out.stamp(&drawn, -shift, top, false);
            out.stamp(&drawn, width + gap - shift, top, false);
            return;
        }
        let left = match item.align {
            Align::Left => 0,
            Align::Center => (room - width) / 2,
            Align::Right => room - width,
        };
        out.stamp(&drawn, left, top, false);
    }

    fn ring(&mut self, out: &mut Bitmap, value: f32, text: &str) {
        let (w, h) = (out.width() as f32, out.height() as f32);
        let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
        let outer = w.min(h) / 2.0;
        let thick = (outer * 0.24).max(2.0);
        for y in 0..out.height() {
            for x in 0..out.width() {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let r = dx.hypot(dy);
                // Od godziny dwunastej zgodnie z ruchem wskazówek.
                let turn = (dy.atan2(dx) + FRAC_PI_2).rem_euclid(TAU) / TAU;
                let full = r <= outer && r > outer - thick && turn < value;
                let rim = r <= outer && r > outer - 1.0;
                out.set(x, y, full || rim);
            }
        }
        // Procent wewnątrz, jeśli się mieści.
        let label = text.trim_end_matches('%');
        let drawn = gauges::number(&mut self.fonts, label, outer);
        if (drawn.width() as f32) < (outer - thick) * 2.0 {
            let x = (out.width() as i32 - drawn.width() as i32 + 1) / 2;
            let y = (out.height() as i32 - drawn.height() as i32 + 1) / 2;
            out.stamp(&drawn, x, y, false);
        }
    }

    fn graph(&self, out: &mut Bitmap, source: Source) {
        let (w, h) = (out.width() as i32, out.height() as i32);
        let Some(line) = self.history.get(&source) else {
            return;
        };
        for x in 0..w {
            // Najnowsza próbka stoi przy prawej krawędzi.
            let back = (w - 1 - x) as usize;
            let Some(value) = line.len().checked_sub(back + 1).map(|n| line[n]) else {
                continue;
            };
            let top = h - 1 - ((h - 1) as f32 * value).round() as i32;
            out.plot(x, top, true);
            for y in top + 1..h {
                // Szachownica wygląda jak szarość.
                out.plot(x, y, (x + y) % 2 == 0);
            }
        }
    }

    fn spectrum(&self, out: &mut Bitmap, live: &Live, style: SpectrumStyle) {
        let (w, h) = (out.width() as f32, out.height() as f32);
        // Wąskie pole dostaje mniej słupków, żeby każdy miał choć 2 piksele.
        let bars = SPECTRUM.min((w / 3.0) as usize).max(1);
        let step = w / bars as f32;
        let level = |values: &dyn Fn(usize) -> f32, bar: usize| {
            let span = bar * SPECTRUM / bars..((bar + 1) * SPECTRUM / bars);
            span.map(values).fold(0.0, f32::max)
        };
        let now = |n: usize| live.spectrum.get(n).map_or(0.0, |v| *v as f32 / 255.0);
        if style == SpectrumStyle::Circle {
            return sun(out, now);
        }
        let peak = |n: usize| self.peaks[n];
        let mut last = None;
        for bar in 0..bars {
            let value = level(&now, bar);
            let x = (bar as f32 * step).round() as i32;
            let width = ((step - 1.0).round() as i32).max(1);
            let tall = (value * h).round() as i32;
            let floor = h as i32;
            match style {
                SpectrumStyle::Bars => out.fill(x, floor - tall.max(1), width, tall.max(1), true),
                SpectrumStyle::Peaks => {
                    let tall = (value * (h - 2.0)).round() as i32;
                    out.fill(x, floor - tall, width, tall, true);
                    let top = (level(&peak, bar) * (h - 2.0)).round() as i32;
                    out.fill(x, floor - top - 2, width, 1, true);
                }
                SpectrumStyle::Mirror => {
                    let half = (value * h / 2.0).round().max(1.0) as i32;
                    out.fill(x, floor / 2 - half, width, half * 2, true);
                }
                SpectrumStyle::Dots => {
                    for y in (0..tall).step_by(3) {
                        out.fill(x, floor - 2 - y, width, 2, true);
                    }
                }
                SpectrumStyle::Blocks => {
                    let block = (h as i32 / 10).max(3);
                    for n in 0..(value * h / block as f32).round() as i32 {
                        out.fill(x, floor - (n + 1) * block + 1, width, block - 1, true);
                    }
                }
                SpectrumStyle::Circle => {}
                SpectrumStyle::Line | SpectrumStyle::Area => {
                    let at = (x as f32 + step / 2.0, (h - 1.0) * (1.0 - value));
                    if let Some(last) = last.replace(at) {
                        out.line(last, at);
                        if style == SpectrumStyle::Area {
                            shadow(out, last, at);
                        }
                    }
                }
            }
        }
    }

    fn picture(&mut self, path: &Path, area: Area, tone: Tone) -> Option<&Picture> {
        if path.as_os_str().is_empty() {
            return None;
        }
        let key = (path.to_path_buf(), area, tone);
        if !self.pictures.contains_key(&key) {
            // Zmiana rozmiaru w edytorze tworzy nowe wersje, stare są zbędne.
            if self.pictures.len() > 24 {
                self.pictures.clear();
            }
            let picture = Picture::load(path, area, tone).ok();
            self.pictures.insert(key.clone(), picture);
        }
        self.pictures.get(&key)?.as_ref()
    }
}

/// Szachownica pod odcinkiem linii.
fn shadow(out: &mut Bitmap, from: (f32, f32), to: (f32, f32)) {
    for x in from.0 as i32..=to.0 as i32 {
        let part = (x as f32 - from.0) / (to.0 - from.0).max(1.0);
        let top = from.1 + (to.1 - from.1) * part;
        for y in top.round() as i32 + 1..out.height() as i32 {
            if (x + y) % 2 == 0 {
                out.plot(x, y, true);
            }
        }
    }
}

/// Promienie widma wokół koła, które rośnie z basem.
fn sun(out: &mut Bitmap, level: impl Fn(usize) -> f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
    let bass = (0..6).map(&level).fold(0.0, f32::max);
    let core = w.min(h) * (0.17 + 0.05 * bass);
    // Lewa połowa odbija prawą, więc bas jest u góry, a soprany na dole.
    for ray in 0..SPECTRUM * 2 {
        let n = if ray < SPECTRUM {
            ray
        } else {
            SPECTRUM * 2 - 1 - ray
        };
        let angle = (ray as f32 + 0.5) / (SPECTRUM * 2) as f32 * TAU - FRAC_PI_2;
        let at = |r: f32| (cx + angle.cos() * r, cy + angle.sin() * r);
        let reach = core + 1.0 + level(n) * (w.min(h) / 2.0 - core) * 1.4;
        out.line(at(core), at(reach));
    }
}

/// Sześć kolumn: cyfry godziny, minuty i sekundy, od góry 8, 4, 2 i 1.
fn binary(out: &mut Bitmap, live: &Live) {
    let (w, h) = (out.width() as i32, out.height() as i32);
    let time = &live.time;
    let digits = [time.hour, time.minute, time.second].map(|n| [n / 10, n % 10]);
    let step = ((w - 6) / 6).min(h / 4).max(1);
    let side = (step - 2).max(1);
    let left = (w - step * 6 - 6) / 2;
    for (n, digit) in digits.iter().flatten().enumerate() {
        // Pary cyfr stoją bliżej siebie niż godziny, minuty i sekundy.
        let x = left + n as i32 * step + n as i32 / 2 * 3;
        for bit in 0..4 {
            let y = (h - step * 4) / 2 + (3 - bit) * step;
            if digit >> bit & 1 == 1 {
                out.fill(x, y, side, side, true);
            } else {
                out.plot(x + side / 2, y + side / 2, true);
            }
        }
    }
}

fn battery(out: &mut Bitmap, live: &Live, now: Duration) {
    let (w, h) = (out.width() as i32, out.height() as i32);
    let level = live.battery.unwrap_or(0) as f32 / 8.0;
    out.frame(0, 0, w - 2, h);
    out.fill(w - 2, h / 3, 2, (h - 2 * (h / 3)).max(1), true);
    let mut shown = level;
    if live.charging {
        // Ładowanie widać jako rosnące wypełnienie.
        let phase = (now.as_millis() % 1500) as f32 / 1500.0;
        shown = level + (1.0 - level) * phase;
    }
    let inner = ((w - 6) as f32 * shown).round() as i32;
    let blink = level <= 0.13 && !live.charging && now.as_millis() % 1000 < 500;
    if !blink {
        out.fill(2, 2, inner, h - 4, true);
    }
}

fn analog(out: &mut Bitmap, live: &Live, seconds: bool) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
    let radius = w.min(h) / 2.0 - 0.5;
    let at = |turn: f32, r: f32| {
        let angle = turn * TAU - FRAC_PI_2;
        (cx + angle.cos() * r, cy + angle.sin() * r)
    };
    for step in 0..240 {
        let (x, y) = at(step as f32 / 240.0, radius);
        out.plot(x.round() as i32, y.round() as i32, true);
    }
    for hour in 0..12 {
        let turn = hour as f32 / 12.0;
        let depth = if hour % 3 == 0 { 0.8 } else { 0.9 };
        out.line(at(turn, radius * depth), at(turn, radius));
    }
    let time = &live.time;
    let minute = (time.minute as f32 + time.second as f32 / 60.0) / 60.0;
    let hour = (time.hour as f32 % 12.0 + minute) / 12.0;
    out.line((cx, cy), at(hour, radius * 0.5));
    // Druga kreska obok pogrubia wskazówkę godzinową.
    let end = at(hour, radius * 0.5);
    out.line((cx + 1.0, cy), (end.0 + 1.0, end.1));
    out.line((cx, cy), at(minute, radius * 0.78));
    if seconds {
        let (x, y) = at(time.second as f32 / 60.0, radius * 0.88);
        out.fill(x.round() as i32 - 1, y.round() as i32 - 1, 2, 2, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::oled::{KEYBOARD, STATION, Scene, templates};

    /// Obrazy do obejrzenia: `cargo test -p ngine-core arkusz -- --ignored`.
    #[test]
    #[ignore]
    fn arkusz() {
        let mut painter = Painter::default();
        let live = Live::example();
        for (area, file) in [
            (STATION, "arkusz-stacja.pbm"),
            (KEYBOARD, "arkusz-klawiatura.pbm"),
        ] {
            let pages = templates(area);
            let scenes = Scene::ALL.map(|(scene, _)| Page {
                name: String::new(),
                items: vec![ngine_core::oled::scene(scene, area.1)],
            });
            let all: Vec<_> = pages.iter().chain(&scenes).collect();
            let rows = all.len().div_ceil(5);
            let mut sheet = Bitmap::new(5 * (area.0 + 6), rows * (area.1 + 6));
            for (n, page) in all.iter().enumerate() {
                let image = painter.page(area, page, &live, Duration::from_millis(7300));
                let (x, y) = (n % 5 * (area.0 + 6), n / 5 * (area.1 + 6));
                sheet.frame(x as i32, y as i32, area.0 as i32 + 2, area.1 as i32 + 2);
                sheet.stamp(&image, x as i32 + 1, y as i32 + 1, false);
            }
            let mut text = format!("P1\n{} {}\n", sheet.width(), sheet.height());
            for y in 0..sheet.height() {
                text.extend((0..sheet.width()).map(|x| if sheet.get(x, y) { '0' } else { '1' }));
                text.push('\n');
            }
            let folder = std::env::var("ARKUSZ").unwrap_or_else(|_| ".".into());
            std::fs::write(Path::new(&folder).join(file), text).unwrap();
        }
    }

    /// Koszt jednej klatki: `cargo test -p ngine-core koszt -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn koszt() {
        let live = Live::example();
        let scenes = Scene::ALL.map(|(scene, name)| Page {
            name: format!("* {name}"),
            items: vec![ngine_core::oled::scene(scene, 64)],
        });
        for page in templates(STATION).iter().chain(&scenes) {
            let mut painter = Painter::default();
            painter.page(STATION, page, &live, Duration::ZERO);
            let start = std::time::Instant::now();
            for n in 0..100u64 {
                painter.page(STATION, page, &live, Duration::from_millis(n * 40));
            }
            println!(
                "{:>7.0} us  {}",
                start.elapsed().as_secs_f64() * 1e4,
                page.name
            );
        }
    }

    #[test]
    fn localized_captions_and_empty_media_are_in_the_rendered_pixels() {
        let lang = ngine_core::i18n::language() as usize;
        let mut painter = Painter::default();
        for area in [KEYBOARD, STATION] {
            let render = |p: &mut Painter, kind| {
                p.page(
                    area,
                    &Page {
                        name: String::new(),
                        items: vec![Item {
                            kind,
                            ..Default::default()
                        }],
                    },
                    &Live::default(),
                    Duration::ZERO,
                )
            };
            for (kind, text) in [
                (
                    Kind::Caption(Source::Game),
                    ["Gra", "Game", "Spiel", "Jeu"][lang],
                ),
                (
                    Kind::Caption(Source::Day),
                    ["Doba", "Day", "Tag", "Jour"][lang],
                ),
                (Kind::Sample, ngine_core::t!("oled.template.sample")),
                (
                    Kind::Title,
                    [
                        "Nic nie gra",
                        "Nothing playing",
                        "Keine Wiedergabe",
                        "Aucune lecture",
                    ][lang],
                ),
            ] {
                let actual = render(&mut painter, kind);
                assert!(actual.lit() > 10);
                assert_eq!(actual, render(&mut painter, Kind::Text(text.into())));
            }
            let mut image = Bitmap::new(128, 12);
            image.frame(0, 0, 128, 12);
            let placeholder = [
                "Wybierz obraz",
                "Choose image",
                "Bild wählen",
                "Choisir une image",
            ][lang];
            painter.write(
                &mut image,
                &Item {
                    align: Align::Center,
                    ..Default::default()
                },
                placeholder,
                Duration::ZERO,
            );
            let actual = painter.item(
                &Item {
                    kind: Kind::Image {
                        path: PathBuf::new(),
                        tone: Tone::Dither,
                    },
                    ..Default::default()
                },
                &Live::default(),
                Duration::ZERO,
            );
            assert_eq!(actual, image);
        }
    }

    #[test]
    fn every_template_draws_something_on_both_screens() {
        for area in [STATION, KEYBOARD] {
            for page in templates(area) {
                let mut painter = Painter::default();
                let out = painter.page(area, &page, &Live::example(), Duration::ZERO);
                assert_eq!((out.width(), out.height()), area);
                assert!(out.lit() > 40, "{} {area:?}", page.name);
            }
        }
    }

    #[test]
    fn nothing_leaves_its_field() {
        let mut painter = Painter::default();
        let long = "Bardzo długi napis, który się nie mieści";
        for kind in [
            Kind::Text(long.into()),
            Kind::Bar(Source::Cpu),
            Kind::Ring(Source::Cpu),
            Kind::Gauge(Source::Cpu),
            Kind::Column(Source::Cpu),
            Kind::Cells(Source::Cpu),
            Kind::Spectrum(SpectrumStyle::Peaks),
            Kind::Analog { seconds: true },
            Kind::Battery,
            Kind::Binary,
            Kind::Motion(Scene::Cat),
            Kind::Motion(Scene::Stars),
            Kind::Spectrum(SpectrumStyle::Circle),
        ] {
            let page = Page {
                name: String::new(),
                items: vec![Item {
                    kind: kind.clone(),
                    x: 20,
                    y: 10,
                    w: 40,
                    h: 20,
                    size: 30,
                    ..Default::default()
                }],
            };
            let out = painter.page(STATION, &page, &Live::example(), Duration::ZERO);
            for y in 0..64 {
                for x in 0..128 {
                    let inside = (20..60).contains(&x) && (10..30).contains(&y);
                    assert!(inside || !out.get(x, y), "{kind:?} {x} {y}");
                }
            }
        }
    }

    #[test]
    fn extreme_fields_never_panic() {
        let mut painter = Painter::default();
        for page in templates(STATION) {
            for (w, h) in [
                (1, 1),
                (2, 3),
                (128, 1),
                (1, 64),
                (0, 0),
                (u16::MAX, u16::MAX),
            ] {
                let mut page = page.clone();
                for item in &mut page.items {
                    (item.x, item.y, item.w, item.h, item.size) = (-50, 70, w, h, 255);
                }
                painter.page(STATION, &page, &Live::example(), Duration::from_secs(3));
                painter.page(STATION, &page, &Live::default(), Duration::from_secs(3));
            }
        }
    }

    #[test]
    fn long_titles_scroll_and_short_ones_stay() {
        let mut painter = Painter::default();
        let page = &templates(STATION)[4];
        let mut live = Live::example();
        // Tłumaczenie przykładowego tytułu może wymagać przewijania.
        let track = live.track.as_mut().unwrap();
        track.title = "ABC".into();
        track.artist = "XYZ".into();
        let mut at = |live: &Live, ms| painter.page(STATION, page, live, Duration::from_millis(ms));
        assert_eq!(at(&live, 0), at(&live, 900));
        live.track.as_mut().unwrap().title = "Bardzo długi tytuł, który się nie mieści".into();
        assert_ne!(at(&live, 0), at(&live, 900));
    }

    #[test]
    fn graph_moves_with_time() {
        let mut painter = Painter::default();
        let page = &templates(STATION)[9];
        let mut live = Live::example();
        painter.page(STATION, page, &live, Duration::ZERO);
        live.stats.download = 9e7;
        let early = painter.page(STATION, page, &live, Duration::from_millis(100));
        let later = painter.page(STATION, page, &live, Duration::from_millis(700));
        assert_ne!(early, later);
    }
}
