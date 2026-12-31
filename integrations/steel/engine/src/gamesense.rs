//! Serwer zgodny z GameSense: gry wysyłają zdarzenia, a my rysujemy je na
//! klawiaturze, myszy i ekranach.

pub(crate) mod league;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use ngine_core::game::{self, Frame, Input, Payload, Report, Router, Source};
use ngine_core::screen::playback::{Line, Overlay};
use serde_json::{Value, json};
use steelngine_core::config::Rgb;
use steelngine_core::effects::ZONES;
use steelngine_core::keys::KEYS;
use steelngine_core::oled::Area;
use tiny_http::{Method, Request, Response, Server};

mod lighting;
mod signals;
use signals::{Counter, Meter, Signals};

const BODY_LIMIT: u64 = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(15);
/// Chroni przed programem, który rejestruje gry bez końca.
const MAX_GAMES: usize = 64;

#[derive(Default)]
pub struct GameSense {
    /// Aktywacja przez wspólne RGB nie jest zgodą na lokalne nadpisanie
    /// klawiszy, ekranów ani myszy, zwłaszcza tych usuniętych z mapy.
    pub shared_only: bool,
    games: HashMap<String, Game>,
    pub router: Router,
    pub moments: ngine_core::moments::feed::Source,
}

struct Game {
    title: Option<String>,
    timeout: Duration,
    /// Ostatni znak życia.
    seen: Option<Instant>,
    events: HashMap<String, Event>,
    signals: Signals,
    sequence: u64,
    animated: bool,
}

#[derive(Default)]
struct Event {
    meter: Meter,
    handlers: Vec<Value>,
    context_colors: bool,
    value_optional: bool,
    value: Option<f32>,
    range: Option<(f32, f32)>,
    /// Ordering within a batch matters when two handlers address the same LED.
    sequence: u64,
    frame: Value,
    picture: Option<Frame>,
    /// Kiedy przyszła ta wartość: od tego liczy się miganie i klatki ekranu.
    since: Option<Instant>,
}

impl Default for Game {
    fn default() -> Self {
        Self {
            title: None,
            timeout: TIMEOUT,
            seen: None,
            events: HashMap::new(),
            signals: Signals::default(),
            sequence: 0,
            animated: false,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct GameLights {
    pub keys: HashMap<u8, Rgb>,
    pub zones: [Option<Rgb>; ZONES],
}

impl GameSense {
    /// Only newly committed IDs can reach the recording feed. Duplicate and
    /// standby acknowledgements can refer to an older event from another SDK.
    fn forward_clips(&mut self, name: &str, before: u64, ids: &[u64], evidence: &[Option<u64>]) {
        if self.moments.sdk_session(name).is_none() {
            return;
        }
        let feed = &mut self.moments.feed;
        feed.begin(name, self.router.session(), ngine_core::moments::tick_ms());
        for event in self.router.events_after(before) {
            if let Some(i) = ids.iter().position(|&id| id == event.event_id)
                && let Some(age) = evidence.get(i).copied().flatten()
            {
                feed.append(event.event_id, &event.topic, age);
            }
        }
    }

    #[cfg(test)]
    fn handle(&mut self, path: &str, body: &Value, now: Instant) -> Result<bool> {
        self.handle_from(path, body, now, false)
    }

    /// Obsługuje jedno żądanie gry. `true`, gdy trzeba odświeżyć urządzenia.
    fn handle_from(&mut self, path: &str, body: &Value, now: Instant, bound: bool) -> Result<bool> {
        if path == "/supports_multiple_game_events" {
            return Ok(false);
        }
        let declared = text(body, "game").context("brak pola game")?;
        ensure!(game::valid_name(declared), "invalid game");
        // Use the same key as the router, including when Windows cannot
        // resolve the caller and the SDK supplies the fallback name.
        let key = game::game_key(declared);
        let name = key.as_str();
        let known = self.games.contains_key(name);
        // Each new process incarnation gets a separate slot. Reclaim a stale
        // process when the registry fills, retaining live bindings and metadata.
        if !known && self.games.len() >= MAX_GAMES {
            let expired = self
                .games
                .iter()
                .filter(|(_, g)| !g.is_active(now))
                .min_by_key(|(_, g)| g.seen)
                .map(|(key, _)| key.clone())
                .context("za dużo gier")?;
            self.games.remove(&expired);
        }
        match path {
            "/game_event" | "/multiple_game_events" => {
                let batch = if path == "/game_event" {
                    std::slice::from_ref(body)
                } else {
                    body["events"]
                        .as_array()
                        .context("brak pola events")?
                        .as_slice()
                };
                ensure!((1..=256).contains(&batch.len()), "invalid batch size");
                let mut updates = Vec::with_capacity(batch.len());
                let mut actions = Vec::new();
                let clip_session = bound.then(|| self.moments.sdk_session(name)).flatten();
                let mut eligible = Vec::new();
                let mut observed = false;
                let mut added = std::collections::HashSet::new();
                let old = self.games.get(name);
                let mut signals = old
                    .filter(|g| g.is_active(now))
                    .map(|g| g.signals)
                    .unwrap_or_default();
                for item in batch {
                    let mut picture = None;
                    let topic = text(item, "event")
                        .filter(|v| game::valid_name(v))
                        .context("brak pola event")?;
                    if !old.is_some_and(|g| g.events.contains_key(topic)) {
                        added.insert(topic);
                    }
                    let mut data = game_object(&item["data"])?;
                    let display_only = old
                        .and_then(|game| game.events.get(topic))
                        .is_some_and(|event| event.context_colors);
                    let mut counter = Counter::None;
                    let pulse = if display_only {
                        None
                    } else {
                        signals.observe(topic, &data, clip_session, &mut counter)
                    };
                    observed |= counter != Counter::None;
                    if let Some(action) = data["frame"].get("ngine") {
                        let report =
                            serde_json::from_value::<Report>(action.clone())?.normalized()?;
                        let keyed = !matches!(report, Report::Pulse { .. });
                        observed |= keyed;
                        eligible.push(keyed.then_some(0));
                        actions.push(report);
                    } else if let Some(pulse) = pulse {
                        eligible.push((counter == Counter::Advanced).then_some(0));
                        actions.push(pulse);
                    }
                    if let Some(pixels) = data["frame"]["bitmap"].as_array()
                        && pixels.len() == 132
                    {
                        let colors = pixels
                            .iter()
                            .map(|v| serde_json::from_value::<Rgb>(v.clone()))
                            .collect::<Result<Vec<_>, _>>()?;
                        picture = Some(Frame::new(22, 6, colors)?);
                        data["frame"]["bitmap"].take();
                    }
                    updates.push((topic, data, picture));
                }
                ensure!(
                    old.map_or(0, |g| g.events.len()) + added.len() <= 256,
                    "za dużo zdarzeń"
                );
                let timeout = old.map_or(TIMEOUT, |g| g.timeout);
                let input = |payload| Input {
                    game: name.into(),
                    source: Source::GameSense,
                    stream: 0,
                    payload,
                };
                self.router.ingest(
                    input(Payload::Update {
                        level: None,
                        frame: None,
                    }),
                    now,
                    timeout,
                )?;
                if (!actions.is_empty() || observed)
                    && self.router.accepts_action(name, Source::GameSense, now)
                {
                    let before = self.router.latest_event_id();
                    let ids = self.router.reports(name, Source::GameSense, actions, now)?;
                    if observed && clip_session.is_some() {
                        self.forward_clips(name, before, &ids, &eligible);
                    }
                }
                let game = self.games.entry(name.into()).or_default();
                for (topic, data, picture) in updates {
                    game.event(topic, data, picture, now);
                }
                game.signals = signals;
                game.publish(&mut self.router, name, now)?;
            }
            "/game_heartbeat" => {
                let game = self.games.entry(name.into()).or_default();
                game.touch(now);
                self.router.ingest(
                    Input {
                        game: name.into(),
                        source: Source::GameSense,
                        stream: 0,
                        payload: Payload::Heartbeat,
                    },
                    now,
                    game.timeout,
                )?;
            }
            "/game_metadata" => {
                let game = self.games.entry(name.into()).or_default();
                game.title = text(body, "game_display_name").map(str::to_string);
                if let Some(ms) = body["deinitialize_timer_length_ms"].as_u64() {
                    game.timeout = Duration::from_millis(ms.clamp(1000, 60_000));
                }
            }
            "/register_game_event" | "/bind_game_event" => {
                let topic = text(body, "event")
                    .filter(|v| game::valid_name(v))
                    .context("brak pola event")?;
                let handlers = body["handlers"]
                    .as_array()
                    .map(|list| list.iter().map(game_object).collect::<Result<Vec<_>>>())
                    .transpose()?;
                let game = self.games.entry(name.into()).or_default();
                ensure!(
                    game.events.contains_key(topic) || game.events.len() < 256,
                    "za dużo zdarzeń"
                );
                let event = game.events.entry(topic.into()).or_default();
                // Some clients first register their metadata, then send just
                // the handler list. Keep the previously advertised range/icon.
                if event.meter == Meter::Generic || body.get("icon_id").is_some() {
                    event.meter.register(topic, body["icon_id"].as_u64());
                }
                if let Some(max) = number(&body["max_value"]) {
                    let min = number(&body["min_value"]).unwrap_or(0.);
                    event.range =
                        (max.is_finite() && min.is_finite() && max > min).then_some((min, max));
                }
                if let Some(optional) = body["value_optional"].as_bool() {
                    event.value_optional = optional;
                }
                if let Some(handlers) = handlers {
                    event.context_colors = handlers.iter().any(|handler| {
                        matches!(
                            text(handler, "mode"),
                            Some("bitmap" | "partial-bitmap" | "context-color")
                        )
                    });
                    event.handlers = handlers;
                }
                if event.since.is_some() {
                    game.publish(&mut self.router, name, now)?;
                }
            }
            "/remove_game_event" => {
                let event = text(body, "event").context("brak pola event")?;
                if let Some(game) = self.games.get_mut(name) {
                    game.events.remove(event);
                    game.signals.forget(event);
                    game.publish(&mut self.router, name, now)?;
                }
            }
            "/remove_game" | "/stop_game" => {
                self.router.ingest(
                    Input {
                        game: name.into(),
                        source: Source::GameSense,
                        stream: 0,
                        payload: Payload::Stop,
                    },
                    now,
                    TIMEOUT,
                )?;
                if path == "/remove_game" {
                    self.games.remove(name);
                } else if let Some(game) = self.games.get_mut(name) {
                    game.seen = None;
                    for event in game.events.values_mut() {
                        event.since = None;
                    }
                }
            }
            _ => return Err(anyhow!("nieznany adres {path}")),
        }
        if declared != name
            && let Some(game) = self.games.get_mut(name)
        {
            game.title.get_or_insert_with(|| declared.trim().to_owned());
        }
        Ok(true)
    }

    fn active(&self, now: Instant) -> impl Iterator<Item = &Game> {
        self.router
            .local_gamesense(now)
            .and_then(|name| self.games.get(name))
            .filter(|game| game.is_active(now))
            .into_iter()
    }

    pub fn titles(&self, now: Instant) -> Vec<String> {
        let mut titles: Vec<String> = self
            .games
            .iter()
            .filter(|(_, game)| game.is_active(now))
            .map(|(name, game)| game.title.clone().unwrap_or_else(|| name.clone()))
            .collect();
        titles.sort();
        titles
    }

    #[cfg(test)]
    pub fn level(&self, now: Instant) -> Option<(f32, Duration)> {
        self.router.level(now)
    }

    pub fn clear(&mut self) {
        self.games.clear();
        self.router.remove(Source::GameSense, Instant::now());
    }

    /// `None`, gdy żadna gra nic nie wysyła.
    pub fn lights(&self, now: Instant) -> Option<GameLights> {
        if self.shared_only {
            return None;
        }
        self.active(now).next().map(|game| game.scene(now).local())
    }

    /// Ekran najświeższego zdarzenia, które ma coś do pokazania.
    pub fn screen(&self, area: Area, now: Instant) -> Option<Overlay> {
        if self.shared_only {
            return None;
        }
        let mut events: Vec<(&Event, Instant)> = self
            .active(now)
            .flat_map(|game| game.events.values())
            .filter_map(|event| Some((event, event.since?)))
            .collect();
        // Events in a single batch share an Instant. Use the same arrival
        // order as the RGB compositor instead of the hash map iteration order.
        events.sort_unstable_by_key(|(event, since)| std::cmp::Reverse((*since, event.sequence)));
        events.iter().find_map(|(event, since)| {
            event
                .handlers
                .iter()
                .filter(|handler| text(handler, "mode") == Some("screen"))
                .find_map(|handler| event.overlay(handler, area, now - *since))
        })
    }
}

impl Game {
    fn level(&self) -> Option<f32> {
        let (_, _, level) = self
            .events
            .values()
            .filter_map(|event| {
                event.since?;
                let value = event.value.filter(|v| v.is_finite())?;
                let (min, max) = event.range.unwrap_or((0., 100.));
                let health = event.meter == Meter::Health;
                if matches!(event.meter, Meter::Action | Meter::Auxiliary)
                    || (event.meter == Meter::Generic
                        && (event.picture.is_some() || event.context_colors))
                {
                    return None;
                }
                Some((
                    health,
                    event.sequence,
                    ((value - min) / (max - min)).clamp(0., 1.),
                ))
            })
            .max_by_key(|(health, sequence, _)| (*health, *sequence))?;
        Some(level)
    }

    fn is_active(&self, now: Instant) -> bool {
        self.seen.is_some_and(|seen| now - seen < self.timeout)
    }

    fn touch(&mut self, now: Instant) {
        if !self.is_active(now) {
            self.signals = Signals::default();
            self.animated = false;
            for event in self.events.values_mut() {
                event.since = None;
            }
        }
        self.seen = Some(now);
    }

    fn event(&mut self, name: &str, mut data: Value, picture: Option<Frame>, now: Instant) {
        let value = number(&data["value"]);
        self.touch(now);
        let event = self.events.entry(name.into()).or_insert_with(|| Event {
            meter: Meter::for_name(name),
            ..Event::default()
        });
        if event.value_optional || value != event.value || event.since.is_none() {
            event.since = Some(now);
        }
        self.sequence += 1;
        event.sequence = self.sequence;
        event.value = value;
        event.frame = data["frame"].take();
        event.picture = picture;
    }
}

impl Event {
    fn paint(&self, handler: &Value, mode: &str, age: Duration, out: &mut lighting::Scene) {
        let value = self.value.unwrap_or(0.0);
        let color = if mode == "context-color" {
            text(handler, "context-frame-key").and_then(|key| static_color(&self.frame[key]))
        } else if value == 0.0 && static_color(&handler["color"]).is_some() {
            // Stały kolor przy zerze oznacza zgaszone.
            Some(Rgb::default())
        } else {
            color_at(&handler["color"], value)
        };
        let Some(mut color) = color else { return };
        let rate = &handler["rate"];
        let frequency = in_range(&rate["frequency"], "frequency", value).unwrap_or(0.0);
        let limit = in_range(&rate["repeat_limit"], "repeat_limit", value).unwrap_or(0.0);
        out.animated |= frequency > 0. && (limit <= 0. || age.as_secs_f32() * frequency < limit);
        if !flash_is_lit(frequency, limit, age) {
            color = Rgb::default();
        }

        let keys = keys_of(handler);
        let lit = match mode {
            "percent" => value.clamp(0.0, 100.0) / 100.0 * keys.len() as f32,
            "count" => value.max(0.0).floor(),
            _ => keys.len() as f32,
        };
        for (n, hid) in keys.into_iter().enumerate() {
            // Ostatni zapalony klawisz świeci częściowo.
            let share = (lit - n as f32).clamp(0.0, 1.0);
            out.lights.keys.insert(hid, color.scale(share));
        }
        out.zone(handler, color);
    }

    fn overlay(&self, handler: &Value, area: Area, age: Duration) -> Option<Overlay> {
        let size = format!("{}x{}", area.0, area.1);
        let device = text(handler, "device-type")?;
        if device != "screened" && device != format!("screened-{size}") {
            return None;
        }
        let frames = self.frames(&handler["datas"])?;
        let frame = current_frame(frames, age)?;
        let image = match &self.frame[format!("image-data-{size}")] {
            Value::Null => &frame["image-data"],
            image => image,
        };
        if let Some(bytes) = image.as_array().filter(|b| b.len() == area.0 * area.1 / 8) {
            let bytes = bytes.iter().map(|b| number(b).unwrap_or(0.0) as u8);
            return Some(Overlay::Rows(bytes.collect()));
        }
        let lines = match frame["lines"].as_array() {
            Some(lines) => lines.iter().collect(),
            None => vec![frame],
        };
        let lines: Vec<Line> = lines.into_iter().filter_map(|l| self.line(l)).collect();
        (!lines.is_empty()).then_some(Overlay::Lines(lines))
    }

    /// Lista klatek, wprost albo wybrana zakresem wartości.
    fn frames<'a>(&self, datas: &'a Value) -> Option<&'a [Value]> {
        let list = datas.as_array()?;
        if list.first()?.get("datas").is_none() {
            return Some(list);
        }
        let value = self.value.unwrap_or(0.0);
        let range = list.iter().find(|range| contains(range, value))?;
        range["datas"].as_array().map(Vec::as_slice)
    }

    fn line(&self, line: &Value) -> Option<Line> {
        let value = self.accessor(line);
        if line["has-progress-bar"].as_bool() == Some(true) {
            let percent = value.trim().parse::<f32>().ok()?;
            return percent.is_finite().then_some(Line::Bar(percent / 100.0));
        }
        if line["has-text"].as_bool() == Some(false) {
            return None;
        }
        let around = |key| text(line, key).unwrap_or_default();
        Some(Line::Text {
            text: format!("{}{value}{}", around("prefix"), around("suffix")),
            bold: line["bold"].as_bool() == Some(true),
            wrap: line["wrap"].as_u64().unwrap_or(0).min(4) as usize,
        })
    }

    /// Wartość wstawiana do linii.
    fn accessor(&self, line: &Value) -> String {
        let plain = |value: &Value| match value {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let own = || self.value.map_or(String::new(), |v| v.to_string());
        if let Some(arg) = text(line, "arg") {
            // Pełny GoLisp nie jest potrzebny: gry używają tylko tych postaci.
            let arg = arg.trim();
            return match arg.strip_prefix('(').and_then(|a| a.split_once(':')) {
                Some((key, rest)) if rest.trim() == "(context-frame: self))" => {
                    plain(&self.frame[key.trim()])
                }
                Some(("value", rest)) if rest.trim() == "self)" => own(),
                _ => String::new(),
            };
        }
        match text(line, "context-frame-key") {
            Some(key) => plain(&self.frame[key]),
            None => own(),
        }
    }
}

/// Klatka, która ma być widoczna po czasie `age`.
fn current_frame(frames: &[Value], age: Duration) -> Option<&Value> {
    let last = frames.last()?;
    let lengths: Vec<u128> = frames
        .iter()
        .map(|f| f["length-millis"].as_u64().unwrap_or(0) as u128)
        .collect();
    let total: u128 = lengths.iter().sum();
    let loops = match &last["repeats"] {
        Value::Bool(true) => u128::MAX,
        Value::Number(n) if n.as_u64() == Some(0) => u128::MAX,
        Value::Number(n) => n.as_u64().unwrap_or(1) as u128,
        _ => 1,
    };
    let mut left = age.as_millis();
    if total > 0 && !lengths.contains(&0) {
        if left / total >= loops {
            return None;
        }
        left %= total;
    }
    for (frame, length) in frames.iter().zip(lengths) {
        // Klatka bez długości zostaje do następnego zdarzenia.
        if length == 0 || left < length {
            return Some(frame);
        }
        left -= length;
    }
    None
}

fn flash_is_lit(frequency: f32, limit: f32, age: Duration) -> bool {
    let turns = age.as_secs_f32() * frequency;
    frequency <= 0.0 || (limit > 0.0 && turns >= limit) || turns.fract() < 0.5
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// GameSense accepts both objects and JSON-encoded objects in event data
/// and handler lists. Decode only once before mutating live state.
fn game_object(raw: &Value) -> Result<Value> {
    let value = match raw {
        Value::String(s) => serde_json::from_str::<Value>(s)?,
        object => object.clone(),
    };
    ensure!(value.is_object(), "invalid GameSense object");
    Ok(value)
}

fn number(value: &Value) -> Option<f32> {
    match value {
        Value::Bool(on) => Some(*on as u8 as f32),
        other => other.as_f64().map(|v| v as f32),
    }
}

fn contains(range: &Value, value: f32) -> bool {
    number(&range["low"]).is_some_and(|low| value >= low)
        && number(&range["high"]).is_some_and(|high| value <= high)
}

fn static_color(color: &Value) -> Option<Rgb> {
    let part = |key| number(color.get(key)?).map(|v| v.clamp(0.0, 255.0) as u8);
    Some(Rgb(part("red")?, part("green")?, part("blue")?))
}

fn color_at(color: &Value, value: f32) -> Option<Rgb> {
    if let Some(ranges) = color.as_array() {
        let range = ranges.iter().find(|range| contains(range, value))?;
        return color_at(&range["color"], value);
    }
    if let Some(gradient) = color.get("gradient") {
        let (zero, hundred) = (
            static_color(&gradient["zero"])?,
            static_color(&gradient["hundred"])?,
        );
        return Some(zero.mix(hundred, value / 100.0));
    }
    static_color(color)
}

/// Liczba podana wprost albo zakresami wartości.
fn in_range(spec: &Value, key: &str, value: f32) -> Option<f32> {
    match spec.as_array() {
        Some(ranges) => {
            let range = ranges.iter().find(|range| contains(range, value))?;
            in_range(&range[key], key, value)
        }
        None => number(spec),
    }
}

/// Klawisze, których dotyczy opis, w kolejności zapalania.
fn keys_of(handler: &Value) -> Vec<u8> {
    let device = text(handler, "device-type").unwrap_or_default();
    if !matches!(device, "rgb-per-key-zones" | "keyboard") {
        return Vec::new();
    }
    if let Some(keys) = handler["custom-zone-keys"].as_array() {
        return keys
            .iter()
            .filter_map(|key| key.as_u64()?.try_into().ok())
            .collect();
    }
    text(handler, "zone").map(named_keys).unwrap_or_default()
}

fn named_keys(zone: &str) -> Vec<u8> {
    let single = |hid: u8| vec![hid];
    if let Some(digit) = zone.strip_prefix("keyboard-") {
        return match digit.parse::<u8>() {
            Ok(0) => single(39),
            Ok(n @ 1..=9) => single(29 + n),
            _ => Vec::new(),
        };
    }
    if let Some(Ok(n @ 1..=12)) = zone.strip_prefix('f').map(str::parse::<u8>) {
        return single(57 + n);
    }
    if let Some(Ok(n @ 0..=9)) = zone.strip_prefix("keypad-").map(str::parse::<u8>) {
        return single(if n == 0 { 98 } else { 88 + n });
    }
    if let [letter @ b'a'..=b'z'] = zone.as_bytes() {
        return single(letter - b'a' + 4);
    }
    let main = |hid: &u8| !matches!(hid, 58..=99);
    match zone {
        "function-keys" => (58..=69).collect(),
        "number-keys" => (30..=39).collect(),
        "q-row" => vec![20, 26, 8, 21, 23, 28, 24, 12, 18, 19],
        "a-row" => vec![4, 22, 7, 9, 10, 11, 13, 14, 15, 51],
        "z-row" => vec![29, 27, 6, 25, 5, 17, 16, 54, 55, 56],
        "main-keyboard" => KEYS.iter().map(|k| k.hid).filter(main).collect(),
        "all" => KEYS.iter().map(|k| k.hid).collect(),
        "nav-cluster" => (70..=78).collect(),
        "arrows" => (79..=82).collect(),
        "keypad" => (83..=99).collect(),
        "keypad-nums" => (89..=97).collect(),
        "keypad-num-lock" => single(83),
        "keypad-divide" => single(84),
        "keypad-times" => single(85),
        "keypad-minus" => single(86),
        "keypad-plus" => single(87),
        "keypad-enter" => single(88),
        "keypad-period" => single(99),
        "return" => single(40),
        "escape" => single(41),
        "backspace" => single(42),
        "tab" => single(43),
        "spacebar" => single(44),
        "caps" => single(57),
        "dash" => single(45),
        "equal" => single(46),
        "l-bracket" => single(47),
        "r-bracket" => single(48),
        "backslash" => single(49),
        "pound" => single(50),
        "semicolon" => single(51),
        "quote" => single(52),
        "backquote" => single(53),
        "comma" => single(54),
        "period" => single(55),
        "slash" => single(56),
        "printscreen" => single(70),
        "scrolllock" => single(71),
        "pause" => single(72),
        "insert" => single(73),
        "home" => single(74),
        "pageup" => single(75),
        "delete" => single(76),
        "end" => single(77),
        "pagedown" => single(78),
        "rightarrow" => single(79),
        "leftarrow" => single(80),
        "downarrow" => single(81),
        "uparrow" => single(82),
        "l-ctrl" => single(224),
        "l-shift" => single(225),
        "l-alt" => single(226),
        "l-win" => single(227),
        "r-ctrl" => single(228),
        "r-shift" => single(229),
        "r-alt" => single(230),
        "r-win" => single(231),
        "ss-key" => single(240),
        "win-menu" => single(101),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod regression;
mod server;
pub(crate) use server::Servers;
#[cfg(test)]
use server::start;

pub fn properties_path() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from("C:/ProgramData"), PathBuf::from)
        .join("SteelSeries/SteelSeries Engine 3/coreProps.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::oled::{KEYBOARD, STATION};

    struct Bench {
        games: GameSense,
        start: Instant,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                games: GameSense::default(),
                start: Instant::now(),
            }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn bind(&mut self, event: &str, handler: Value) {
            let body = json!({"game": "GRA", "event": event, "handlers": [handler]});
            self.games
                .handle("/bind_game_event", &body, self.start)
                .unwrap();
        }

        fn send(&mut self, event: &str, data: Value, ms: u64) {
            let body = json!({"game": "GRA", "event": event, "data": data});
            let at = self.at(ms);
            self.games.handle("/game_event", &body, at).unwrap();
        }

        fn key(&self, hid: u8, ms: u64) -> Option<Rgb> {
            self.games.lights(self.at(ms))?.keys.get(&hid).copied()
        }
    }

    #[test]
    fn shared_game_uses_registered_range_priority_heartbeat_and_stop() {
        let mut bench = Bench::new();
        bench
            .games
            .handle(
                "/register_game_event",
                &json!({
                    "game": "GRA", "event":"HEALTH", "min_value": 20, "max_value": 220
                }),
                bench.start,
            )
            .unwrap();
        bench.send("HEALTH", json!({"value": 70}), 0);
        bench.send("AMMO", json!({"value": 95}), 100);
        assert_eq!(bench.games.level(bench.at(200)).unwrap().0, 0.25);
        let game = json!({"game": "GRA"});
        bench
            .games
            .handle("/game_heartbeat", &game, bench.at(14_000))
            .unwrap();
        assert_eq!(
            bench.games.level(bench.at(16_000)),
            Some((0.25, Duration::from_secs(13)))
        );
        assert!(bench.games.level(bench.at(29_000)).is_none());
        bench
            .games
            .handle("/game_heartbeat", &game, bench.at(29_001))
            .unwrap();
        assert!(bench.games.level(bench.at(29_002)).is_none());
        bench.games.shared_only = true;
        assert!(bench.games.lights(bench.at(29_003)).is_none());
        bench.send("AMMO", json!({"value": 45}), 30_000);
        assert_eq!(bench.games.level(bench.at(30_001)).unwrap().0, 0.45);
        bench
            .games
            .handle("/stop_game", &game, bench.at(31_000))
            .unwrap();
        assert!(bench.games.level(bench.at(31_001)).is_none());
    }

    fn red() -> Value {
        json!({"red": 200, "green": 0, "blue": 0})
    }

    #[test]
    fn arbitrary_game_uses_its_own_handler_names_in_shared_rgb() {
        let mut bench = Bench::new();
        bench.games.shared_only = true;
        let game = format!("CUSTOM_CLIENT_{}", std::process::id());
        let gold = json!({"red":180,"green":140,"blue":10});
        for (topic, handler) in [
            (
                "Z_BEACON",
                json!({"device-type":"rgb-per-key-zones",
                "custom-zone-keys":[26,4,22,7], "mode":"count","color":red()}),
            ),
            (
                "A_OVERLAY",
                json!({"device-type":"keyboard","zone":"w",
                "mode":"context-color","context-frame-key":"beacon"}),
            ),
            (
                "DEATH",
                json!({"device-type":"keyboard","zone":"keypad-minus",
                "mode":"context-color","context-frame-key":"team"}),
            ),
        ] {
            let body = json!({"game":game, "event":topic, "handlers":[handler]});
            bench
                .games
                .handle("/bind_game_event", &body, bench.start)
                .unwrap();
        }
        let events = json!({"game":game,"events":[
            {"event":"Z_BEACON","data":{"value":2}},
            {"event":"A_OVERLAY","data":{"frame":{"beacon":gold}}},
            {"event":"DEATH","data":{"frame":{"team":gold}}}
        ]});
        bench
            .games
            .handle("/multiple_game_events", &events, bench.start)
            .unwrap();
        let (source, frame) = bench.games.router.lighting(bench.start).unwrap();
        assert_eq!(source, Source::GameSense);
        assert_eq!(frame.pixel(3, 2), Rgb(180, 140, 10)); // W, last handler wins
        assert_eq!(frame.pixel(2, 3), Rgb(200, 0, 0)); // A
        assert_eq!(frame.pixel(3, 3), Rgb::default()); // S
        assert_eq!(frame.pixel(21, 1), Rgb(180, 140, 10)); // keypad minus
        assert!(bench.games.lights(bench.start).is_none());
        assert_eq!(bench.games.router.events_after(0).count(), 0);
    }

    #[test]
    fn known_resources_do_not_replace_custom_health_in_any_game() {
        let mut bench = Bench::new();
        bench.send("PLAYER_MANA_PERCENT", json!({"value":99}), 0);
        bench.send("BREATH-PERCENT", json!({"value":52}), 1);
        assert_eq!(bench.games.level(bench.at(1)), None);
        bench
            .games
            .handle(
                "/register_game_event",
                &json!({
                    "game":"GRA","event":"SHIELD_CORE","min_value":-20,"max_value":180,"icon_id":1
                }),
                bench.at(2),
            )
            .unwrap();
        bench.bind(
            "SHIELD_CORE",
            json!({"device-type":"screened", "mode":"screen"}),
        );
        bench.send("SHIELD_CORE", json!({"value":30}), 3);
        bench.send("FUEL_X", json!({"value":82}), 4);
        assert_eq!(bench.games.level(bench.at(4)).unwrap().0, 0.25);
        assert!(bench.games.router.lighting(bench.at(4)).is_none());
        assert_eq!(bench.games.router.events_after(0).count(), 0);
    }

    #[test]
    fn fixed_zone_and_peripheral_handlers_work_without_keyboard_or_bitmap() {
        for (device, zone) in [
            ("rgb-zoned-device", "one"),
            ("rgb-1-zone", "one"),
            ("rgb-2-zone", "two"),
            ("rgb-12-zone", "twelve"),
            ("rgb-24-zone", "twenty-four"),
            ("rgb-103-zone", "one-hundred-three"),
            ("mouse", "wheel"),
            ("headset", "earcups"),
            ("indicator", "one"),
        ] {
            let mut bench = Bench::new();
            bench.bind(
                "PULSE",
                json!({"device-type":device,"zone":zone,"mode":"color","color":red()}),
            );
            bench.send("PULSE", json!({"value":1}), 0);
            assert_eq!(
                bench
                    .games
                    .router
                    .lighting(bench.start)
                    .unwrap()
                    .1
                    .pixel(0, 0),
                Rgb(200, 0, 0),
                "{device}"
            );
            bench.send("PULSE", json!({"value":0}), 1);
            assert_eq!(
                bench
                    .games
                    .router
                    .lighting(bench.at(1))
                    .unwrap()
                    .1
                    .pixel(0, 0),
                Rgb::default()
            );
        }
    }

    #[test]
    fn shared_handler_animations_stop_without_extending_the_lease() {
        let mut bench = Bench::new();
        bench.bind(
            "POWER",
            json!({"device-type":"mouse","zone":"logo","mode":"color",
            "color":red(),"rate":{"frequency":2,"repeat_limit":2}}),
        );
        bench.send("POWER", json!({"value":1}), 0);
        for (ms, rgb, animated) in [
            (0, Rgb(200, 0, 0), true),
            (300, Rgb::default(), true),
            (1050, Rgb(200, 0, 0), false),
        ] {
            let at = bench.at(ms);
            bench.games.refresh_lighting(at);
            assert_eq!(bench.games.has_animated_lighting(at), animated);
            assert_eq!(bench.games.router.lighting(at).unwrap().1.pixel(0, 0), rgb);
        }
        assert!(bench.games.router.lighting(bench.at(15_000)).is_none());
        assert_eq!(bench.games.router.events_after(0).count(), 0);
    }

    #[test]
    fn percent_fills_function_keys_with_a_partial_last_one() {
        let mut bench = Bench::new();
        bench.bind(
            "HEALTH",
            json!({"device-type": "rgb-per-key-zones", "zone": "function-keys",
                   "mode": "percent", "color": red()}),
        );
        bench.send("HEALTH", json!({"value": 54}), 0);
        // 54% z 12 klawiszy to 6,48.
        assert_eq!(bench.key(58 + 5, 1), Some(Rgb(200, 0, 0)));
        assert_eq!(bench.key(58 + 6, 1), Some(Rgb(96, 0, 0)));
        assert_eq!(bench.key(58 + 7, 1), Some(Rgb(0, 0, 0)));
    }

    #[test]
    fn colors_follow_ranges_and_gradients() {
        let mut bench = Bench::new();
        bench.bind(
            "AMMO",
            json!({"device-type": "rgb-per-key-zones", "custom-zone-keys": [26], "mode": "color",
                   "color": [
                     {"low": 0, "high": 10, "color": red()},
                     {"low": 11, "high": 100, "color": {"gradient": {
                        "zero": red(), "hundred": {"red": 0, "green": 200, "blue": 0}}}}]}),
        );
        for (value, expected) in [(0, Rgb(200, 0, 0)), (50, Rgb(100, 100, 0))] {
            bench.send("AMMO", json!({"value": value}), 0);
            assert_eq!(bench.key(26, 1), Some(expected));
        }
    }

    #[test]
    fn flashing_stops_after_its_limit() {
        let mut bench = Bench::new();
        bench.bind(
            "HIT",
            json!({"device-type": "mouse", "zone": "logo", "mode": "color", "color": red(),
                   "rate": {"frequency": 2, "repeat_limit": 3}}),
        );
        bench.send("HIT", json!({"value": 1}), 0);
        let logo = |ms| bench.games.lights(bench.at(ms)).unwrap().zones[9].unwrap();
        assert_eq!(logo(100), Rgb(200, 0, 0));
        assert_eq!(logo(300), Rgb(0, 0, 0));
        assert_eq!(logo(1800), Rgb(200, 0, 0));
    }

    #[test]
    fn game_goes_dark_after_its_timeout_unless_it_beats() {
        let mut bench = Bench::new();
        bench.send("X", json!({"value": 1}), 0);
        assert!(bench.games.lights(bench.at(14_000)).is_some());
        assert!(bench.games.lights(bench.at(15_500)).is_none());
        let later = bench.at(14_000);
        bench
            .games
            .handle("/game_heartbeat", &json!({"game": "GRA"}), later)
            .unwrap();
        assert!(bench.games.lights(bench.at(28_000)).is_some());
        assert_eq!(bench.games.titles(bench.at(28_000)), ["GRA"]);
    }

    #[test]
    fn partial_bitmap_leaves_excluded_events_alone() {
        let mut bench = Bench::new();
        bench.bind(
            "TLO",
            json!({"device-type": "rgb-per-key-zones", "mode": "partial-bitmap",
                   "excluded-events": ["ZYCIE"]}),
        );
        bench.bind(
            "ZYCIE",
            json!({"device-type": "rgb-per-key-zones", "zone": "function-keys",
                   "mode": "color", "color": red()}),
        );
        let bitmap = vec![[1, 2, 3]; 132];
        bench.send("TLO", json!({"value": 1, "frame": {"bitmap": bitmap}}), 0);
        assert_eq!(bench.key(4, 1), Some(Rgb(1, 2, 3)));
        assert_eq!(bench.key(58, 1), None);
        let frame = bench.games.router.lighting(bench.at(1)).unwrap().1;
        assert_eq!(frame.pixel(2, 3), Rgb(1, 2, 3));
        assert_eq!(frame.pixel(2, 0), Rgb::default());
        bench.send("ZYCIE", json!({"value": 1}), 0);
        assert_eq!(bench.key(58, 1), Some(Rgb(200, 0, 0)));
        let frame = bench.games.router.lighting(bench.at(1)).unwrap().1;
        assert_eq!(frame.pixel(2, 0), Rgb(200, 0, 0));
        assert_eq!(frame.pixel(21, 5), Rgb(1, 2, 3));
    }

    #[test]
    fn screens_show_text_images_and_expire() {
        let mut bench = Bench::new();
        bench.bind(
            "KILL",
            json!({"device-type": "screened", "zone": "one", "mode": "screen", "datas": [
                {"has-text": true, "suffix": " kills", "length-millis": 500},
                {"lines": [{"arg": "(textvalue: (context-frame: self))"},
                           {"has-progress-bar": true}], "length-millis": 500}]}),
        );
        bench.send(
            "KILL",
            json!({"value": 15, "frame": {"textvalue": "tekst"}}),
            0,
        );
        let first = bench
            .games
            .screen(KEYBOARD, bench.at(100))
            .unwrap()
            .bitmap(KEYBOARD);
        let second = bench
            .games
            .screen(KEYBOARD, bench.at(600))
            .unwrap()
            .bitmap(KEYBOARD);
        assert!(first != second && first.lit() != 0);
        assert!(bench.games.screen(STATION, bench.at(600)).is_some());
        assert!(bench.games.screen(KEYBOARD, bench.at(1100)).is_none());

        bench.bind(
            "OBRAZ",
            json!({"device-type": "screened-128x40", "mode": "screen",
                   "datas": [{"has-text": false, "image-data": vec![255; 640]}]}),
        );
        bench.send("OBRAZ", json!({"value": 1}), 2000);
        assert!(
            bench
                .games
                .screen(KEYBOARD, bench.at(2001))
                .unwrap()
                .bitmap(KEYBOARD)
                .get(127, 39)
        );
        assert!(bench.games.screen(STATION, bench.at(2001)).is_none());
    }

    #[test]
    fn broken_requests_are_errors_not_crashes() {
        let mut games = GameSense::default();
        let now = Instant::now();
        for (path, body) in [
            ("/game_event", json!(null)),
            ("/game_event", json!({"game": "A"})),
            ("/multiple_game_events", json!({"game": "A", "events": 5})),
            ("/nieznane", json!({"game": "A"})),
        ] {
            assert!(games.handle(path, &body, now).is_err(), "{path}");
        }
    }

    /// Cała droga: plik z adresem, HTTP, zdarzenie, sprzątanie.
    #[test]
    fn server_answers_like_gg_and_cleans_up() {
        use std::io::{Read, Write};
        let folder = std::env::temp_dir().join(format!("steelngine-gs-{}", std::process::id()));
        let file = folder.join("coreProps.json");
        fs::create_dir_all(&folder).unwrap();
        fs::write(&file, "{\"address\":\"oryginał\"}").unwrap();

        let games = Arc::new(Mutex::new(GameSense::default()));
        let running = start(games.clone(), &file, || {}).unwrap();
        let written: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let address = written["address"].as_str().unwrap().to_string();
        let post = |headers: &str, body: &str| {
            let mut stream = std::net::TcpStream::connect(&address).unwrap();
            write!(
                stream,
                "POST /game_event HTTP/1.1\r\nHost: {address}\r\n{headers}Content-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        };
        let event = r#"{"game":"GRA","event":"X","data":{"value":7}}"#;
        assert!(post("Origin: https://strona.example\r\n", event).starts_with("HTTP/1.1 400"));
        assert!(games.lock().unwrap().titles(Instant::now()).is_empty());
        assert!(post("", event).starts_with("HTTP/1.1 200"));
        assert_eq!(games.lock().unwrap().titles(Instant::now()), ["GRA"]);

        let (level, _) = games.lock().unwrap().level(Instant::now()).unwrap();
        assert_eq!(level, 0.07);

        drop(running);
        assert!(fs::read_to_string(&file).unwrap().contains("oryginał"));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }
}
