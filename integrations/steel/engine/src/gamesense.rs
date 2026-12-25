//! Serwer zgodny z GameSense: gry wysyłają zdarzenia, a my rysujemy je na
//! klawiaturze, myszy i ekranach.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use ngine_oled::{Bitmap, caption};
use serde_json::{Value, json};
use steelngine_core::config::Rgb;
use steelngine_core::effects::ZONES;
use steelngine_core::keys::KEYS;
use steelngine_core::oled::Area;
use tiny_http::{Method, Request, Response, Server};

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
}

struct Game {
    title: Option<String>,
    timeout: Duration,
    /// Ostatni znak życia.
    seen: Option<Instant>,
    events: HashMap<String, Event>,
}

#[derive(Default)]
struct Event {
    handlers: Vec<Value>,
    value_optional: bool,
    value: Option<f32>,
    range: Option<(f32, f32)>,
    received: Option<Instant>,
    frame: Value,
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
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct GameLights {
    pub keys: HashMap<u8, Rgb>,
    pub zones: [Option<Rgb>; ZONES],
}

impl GameSense {
    /// Obsługuje jedno żądanie gry. `true`, gdy trzeba odświeżyć urządzenia.
    fn handle(&mut self, path: &str, body: &Value, now: Instant) -> Result<bool> {
        if path == "/supports_multiple_game_events" {
            return Ok(false);
        }
        let name = text(body, "game").context("brak pola game")?;
        let known = self.games.contains_key(name);
        ensure!(known || self.games.len() < MAX_GAMES, "za dużo gier");
        match path {
            "/game_event" => {
                let game = self.games.entry(name.into()).or_default();
                game.event(body, now)?;
            }
            "/multiple_game_events" => {
                let game = self.games.entry(name.into()).or_default();
                for event in body["events"].as_array().context("brak pola events")? {
                    game.event(event, now)?;
                }
            }
            "/game_heartbeat" => {
                self.games.entry(name.into()).or_default().touch(now);
            }
            "/game_metadata" => {
                let game = self.games.entry(name.into()).or_default();
                game.title = text(body, "game_display_name").map(str::to_string);
                if let Some(ms) = body["deinitialize_timer_length_ms"].as_u64() {
                    game.timeout = Duration::from_millis(ms.clamp(1000, 60_000));
                }
            }
            "/register_game_event" | "/bind_game_event" => {
                let event = text(body, "event").context("brak pola event")?;
                let game = self.games.entry(name.into()).or_default();
                ensure!(
                    game.events.contains_key(event) || game.events.len() < 256,
                    "za dużo zdarzeń"
                );
                let event = game.events.entry(event.into()).or_default();
                if let Some(max) = number(&body["max_value"]) {
                    let min = number(&body["min_value"]).unwrap_or(0.);
                    event.range =
                        (max.is_finite() && min.is_finite() && max > min).then_some((min, max));
                }
                event.value_optional = body["value_optional"].as_bool().unwrap_or(false);
                if let Some(handlers) = body["handlers"].as_array() {
                    event.handlers = handlers.clone();
                }
            }
            "/remove_game_event" => {
                let event = text(body, "event").context("brak pola event")?;
                if let Some(game) = self.games.get_mut(name) {
                    game.events.remove(event);
                }
            }
            "/remove_game" => {
                self.games.remove(name);
            }
            "/stop_game" => {
                if let Some(game) = self.games.get_mut(name) {
                    game.seen = None;
                    for event in game.events.values_mut() {
                        event.received = None;
                        event.since = None;
                    }
                }
            }
            _ => return Err(anyhow!("nieznany adres {path}")),
        }
        Ok(true)
    }

    fn active(&self, now: Instant) -> impl Iterator<Item = &Game> {
        self.games.values().filter(move |game| game.is_active(now))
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

    /// Ostatnia aktywna gra. Zdrowie ma pierwszeństwo przed np. liczbą
    /// nabojów. Zdarzenia ekranów bez wartości liczbowej nie sterują RGB.
    pub fn level(&self, now: Instant) -> Option<(f32, Duration)> {
        let game = self.active(now).max_by_key(|game| game.seen)?;
        let remaining = game
            .timeout
            .saturating_sub(now.saturating_duration_since(game.seen?));
        let (_, _, _, level) = game
            .events
            .iter()
            .filter_map(|(name, event)| {
                let value = event.value.filter(|v| v.is_finite())?;
                let (min, max) = event.range.unwrap_or((0., 100.));
                let health = matches!(
                    name.as_str(),
                    "HEALTH" | "HP" | "PLAYER_HEALTH" | "PLAYER-HEALTH"
                );
                Some((
                    health,
                    event.received?,
                    name,
                    ((value - min) / (max - min)).clamp(0., 1.),
                ))
            })
            .max_by_key(|(health, time, name, _)| (*health, *time, *name))?;
        Some((level, remaining))
    }

    pub fn clear(&mut self) {
        self.games.clear();
    }

    /// `None`, gdy żadna gra nic nie wysyła.
    pub fn lights(&self, now: Instant) -> Option<GameLights> {
        if self.shared_only {
            return None;
        }
        let mut out: Option<GameLights> = None;
        for game in self.active(now) {
            let lights = out.get_or_insert_default();
            // Najpierw tła całej klawiatury, potem to, co ma leżeć na nich.
            for background in [true, false] {
                for event in game.events.values() {
                    let Some(since) = event.since else { continue };
                    for handler in &event.handlers {
                        let mode = text(handler, "mode").unwrap_or("color");
                        let bitmap = matches!(mode, "bitmap" | "partial-bitmap");
                        if bitmap != background {
                            continue;
                        }
                        if bitmap {
                            game.paint_bitmap(event, handler, lights);
                        } else if mode != "screen" {
                            event.paint(handler, mode, now - since, lights);
                        }
                    }
                }
            }
        }
        out
    }

    /// Ekran najświeższego zdarzenia, które ma coś do pokazania.
    pub fn screen(&self, area: Area, now: Instant) -> Option<Bitmap> {
        if self.shared_only {
            return None;
        }
        let mut events: Vec<(&Event, Instant)> = self
            .active(now)
            .flat_map(|game| game.events.values())
            .filter_map(|event| Some((event, event.since?)))
            .collect();
        events.sort_by_key(|(_, since)| std::cmp::Reverse(*since));
        events.iter().find_map(|(event, since)| {
            event
                .handlers
                .iter()
                .filter(|handler| text(handler, "mode") == Some("screen"))
                .find_map(|handler| event.draw(handler, area, now - *since))
        })
    }
}

impl Game {
    fn is_active(&self, now: Instant) -> bool {
        self.seen.is_some_and(|seen| now - seen < self.timeout)
    }

    fn touch(&mut self, now: Instant) {
        if !self.is_active(now) {
            for event in self.events.values_mut() {
                event.received = None;
                event.since = None;
            }
        }
        self.seen = Some(now);
    }

    fn event(&mut self, body: &Value, now: Instant) -> Result<()> {
        let name = text(body, "event").context("brak pola event")?;
        // Dokumentacja dopuszcza też obiekt zapisany jako napis.
        let data = match &body["data"] {
            Value::String(text) => serde_json::from_str(text)?,
            data => data.clone(),
        };
        let value = number(&data["value"]);
        self.touch(now);
        ensure!(
            self.events.contains_key(name) || self.events.len() < 256,
            "za dużo zdarzeń"
        );
        let event = self.events.entry(name.into()).or_default();
        if event.value_optional || value != event.value || event.since.is_none() {
            event.since = Some(now);
        }
        event.received = Some(now);
        event.value = value;
        event.frame = data["frame"].clone();
        Ok(())
    }

    /// 132 kolory: 22 kolumny na 6 rzędów pełnej klawiatury.
    fn paint_bitmap(&self, event: &Event, handler: &Value, out: &mut GameLights) {
        let Some(bitmap) = event.frame["bitmap"].as_array() else {
            return;
        };
        let excluded = match &event.frame["excluded-events"] {
            Value::Null => &handler["excluded-events"],
            list => list,
        };
        let skipped: Vec<u8> = excluded
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|name| self.events.get(name.as_str()?))
            .flat_map(|event| event.handlers.iter().flat_map(keys_of))
            .collect();
        for key in KEYS.iter().filter(|key| !skipped.contains(&key.hid)) {
            let at = key.row as usize * 22 + key.x as usize;
            if let Some([r, g, b]) = bitmap.get(at).and_then(Value::as_array).map(Vec::as_slice) {
                let part = |v: &Value| number(v).unwrap_or(0.0) as u8;
                out.keys.insert(key.hid, Rgb(part(r), part(g), part(b)));
            }
        }
    }
}

impl Event {
    fn paint(&self, handler: &Value, mode: &str, age: Duration, out: &mut GameLights) {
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
            out.keys.insert(hid, color.scale(share));
        }
        if let Some(zone) = zone_of(handler) {
            out.zones[zone] = Some(color);
        }
    }

    fn draw(&self, handler: &Value, area: Area, age: Duration) -> Option<Bitmap> {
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
            return Some(Bitmap::from_rows(area, bytes));
        }
        let lines = match frame["lines"].as_array() {
            Some(lines) => lines.iter().collect(),
            None => vec![frame],
        };
        let lines: Vec<Line> = lines.into_iter().filter_map(|l| self.line(l)).collect();
        (!lines.is_empty()).then(|| draw_lines(area, &lines))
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
            let percent = value.trim().parse::<f32>().unwrap_or(0.0);
            return Some(Line::Bar(percent / 100.0));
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

enum Line {
    Text {
        text: String,
        bold: bool,
        wrap: usize,
    },
    Bar(f32),
}

fn draw_lines((width, height): Area, lines: &[Line]) -> Bitmap {
    let mut rows = Vec::new();
    for line in lines {
        match line {
            Line::Bar(value) => rows.push((None, *value)),
            Line::Text { text, bold, wrap } => {
                let columns = width / if *bold { 7 } else { 6 };
                let letters: Vec<char> = text.chars().collect();
                let mut parts: Vec<String> = letters
                    .chunks(columns)
                    .take(wrap + 1)
                    .map(|part| part.iter().collect())
                    .collect();
                if parts.is_empty() {
                    parts.push(String::new());
                }
                rows.extend(parts.into_iter().map(|part| (Some((part, *bold)), 0.0)));
            }
        }
    }
    let step = (height / rows.len().max(1)).clamp(10, 18);
    let top = height.saturating_sub(step * rows.len()) / 2;
    let mut out = Bitmap::new(width, height);
    for (n, (text, value)) in rows.into_iter().enumerate() {
        let y = top + n * step;
        match text {
            Some((text, bold)) => out.stamp(&caption(&text, bold), 0, y as i32, false),
            None => {
                let tall = step.min(12) as i32 - 2;
                out.bar(0, y as i32 + 1, width as i32, tall, value);
            }
        }
    }
    out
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
    if let [letter @ b'a'..=b'z'] = zone.as_bytes() {
        return single(letter - b'a' + 4);
    }
    let main = |hid: &u8| !matches!(hid, 58..=69 | 73..=82);
    match zone {
        "function-keys" => (58..=69).collect(),
        "number-keys" => (30..=39).collect(),
        "q-row" => vec![20, 26, 8, 21, 23, 28, 24, 12, 18, 19],
        "a-row" => vec![4, 22, 7, 9, 10, 11, 13, 14, 15, 51],
        "z-row" => vec![29, 27, 6, 25, 5, 17, 16, 54, 55, 56],
        "main-keyboard" => KEYS.iter().map(|k| k.hid).filter(main).collect(),
        "all" => KEYS.iter().map(|k| k.hid).collect(),
        "nav-cluster" => (73..=78).collect(),
        "arrows" => (79..=82).collect(),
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
        "semicolon" => single(51),
        "quote" => single(52),
        "backquote" => single(53),
        "comma" => single(54),
        "period" => single(55),
        "slash" => single(56),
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
        _ => Vec::new(),
    }
}

/// Strefa myszy, której dotyczy opis.
fn zone_of(handler: &Value) -> Option<usize> {
    const NUMBERS: [&str; ZONES] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let device = text(handler, "device-type")?;
    if !matches!(device, "mouse" | "rgb-zoned-device" | "rgb-10-zone") {
        return None;
    }
    match text(handler, "zone")? {
        "wheel" => Some(0),
        "logo" | "base" => Some(ZONES - 1),
        zone => NUMBERS.iter().position(|n| *n == zone),
    }
}

/// Działający serwer. Po zatrzymaniu przywraca plik z adresem serwera GG.
pub struct Running {
    server: Arc<Server>,
    thread: Option<JoinHandle<()>>,
    address_file: AddressFile,
}

pub fn start(
    games: Arc<Mutex<GameSense>>,
    properties: &Path,
    changed: impl Fn() + Send + 'static,
) -> Result<Running> {
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow!("{e}"))?;
    let server = Arc::new(server);
    let port = server.server_addr().to_ip().context("brak adresu")?.port();
    let address_file = AddressFile::replace(properties, port)?;
    let listening = server.clone();
    let thread = thread::spawn(move || {
        for request in listening.incoming_requests() {
            if serve(&games, request) {
                changed();
            }
        }
    });
    Ok(Running {
        server,
        thread: Some(thread),
        address_file,
    })
}

fn serve(games: &Mutex<GameSense>, mut request: Request) -> bool {
    // Gry nie wysyłają nagłówka Origin, a strony w przeglądarce zawsze.
    let from_page = request.headers().iter().any(|h| h.field.equiv("Origin"));
    let result = if from_page || *request.method() != Method::Post {
        Err(anyhow!("tylko POST z gry"))
    } else {
        use std::io::Read;
        let mut body = Vec::new();
        let read = request
            .as_reader()
            .take(BODY_LIMIT)
            .read_to_end(&mut body)
            .map_err(anyhow::Error::from);
        read.and_then(|_| {
            let json = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body)?
            };
            let path = request.url().trim_end_matches('/').to_string();
            games.lock().unwrap().handle(&path, &json, Instant::now())
        })
    };
    let (status, answer) = match &result {
        Ok(_) => (200, json!({})),
        Err(error) => (400, json!({ "error": error.to_string() })),
    };
    let _ = request.respond(Response::from_string(answer.to_string()).with_status_code(status));
    result.unwrap_or(false)
}

impl Drop for Running {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.address_file.restore();
    }
}

/// Plik `coreProps.json`, w którym gry szukają adresu serwera.
struct AddressFile {
    path: PathBuf,
    original: Option<String>,
    ours: String,
}

impl AddressFile {
    fn replace(path: &Path, port: u16) -> Result<Self> {
        let backup = path.with_file_name("coreProps.przed-steelngine.json");
        let mut original = fs::read_to_string(path).ok();
        // Po awarii w pliku leży nasz stary adres, a prawdziwa treść w kopii.
        if original
            .as_ref()
            .is_some_and(|t| t.contains("\"steelngine\""))
        {
            original = fs::read_to_string(&backup).ok();
        } else if let Some(text) = &original {
            fs::write(&backup, text).context("nie mogę zapisać kopii coreProps.json")?;
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let ours =
            json!({ "address": format!("127.0.0.1:{port}"), "steelngine": true }).to_string();
        fs::write(path, &ours).context("nie mogę zapisać coreProps.json")?;
        Ok(Self {
            path: path.into(),
            original,
            ours,
        })
    }

    fn restore(&self) {
        // Gdy w międzyczasie wstało GG, plik jest już jego.
        if fs::read_to_string(&self.path).is_ok_and(|text| text == self.ours) {
            let _ = match &self.original {
                Some(text) => fs::write(&self.path, text),
                None => fs::remove_file(&self.path),
            };
        }
        let _ = fs::remove_file(self.path.with_file_name("coreProps.przed-steelngine.json"));
    }
}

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
        bench.send("ZYCIE", json!({"value": 1}), 0);
        assert_eq!(bench.key(58, 1), Some(Rgb(200, 0, 0)));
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
        let first = bench.games.screen(KEYBOARD, bench.at(100)).unwrap();
        let second = bench.games.screen(KEYBOARD, bench.at(600)).unwrap();
        assert!(first != second && first != Bitmap::new(128, 40));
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
                "POST /game_event HTTP/1.1\r\nHost: x\r\n{headers}Content-Length: {}\r\n\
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
