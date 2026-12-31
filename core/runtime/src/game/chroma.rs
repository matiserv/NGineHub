//! Chroma REST and WebSocket application messages, documented at
//! <https://assets.razerzone.com/dev_portal/REST/html/pages.html> and
//! <https://assets.razerzone.com/dev_portal/websocket/html/pages.html>.
//! Legacy client: <https://github.com/razerofficial/UnityChromaSDK/tree/master/Assets/ChromaSDK/SDK>
//! A session, an effect definition and a displayed frame are distinct.
use super::{Frame, Input, Payload, Source, identity::sdk_title};
use crate::config::Rgb;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[cfg(windows)]
pub mod trust;
mod websocket;
pub use websocket::WebSocket;

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_SESSIONS: usize = 8;
const MAX_EFFECTS: usize = 1024;
const MAX_BATCH: usize = 128;
const KEY_MASK: u64 = 0x0100_0000;
const DESKTOP: &str = "EB96AB11-E327-4BC0-B3E3-862BBB963B5D";

/// USB HID usage at each RZKEY coordinate. Column zero contains macro keys.
/// https://assets.razerzone.com/dev_portal/docs/namespace_chroma_s_d_k_1_1_keyboard.html
pub(super) fn hid_position(hid: u8) -> Option<(usize, usize)> {
    #[rustfmt::skip]
    const ROWS: [[u8; 22]; 6] = [
        [0, 41,  0, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72,  0,  0,  0,  0],
        [0, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 83, 84, 85, 86],
        [0, 43, 20, 26,  8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 95, 96, 97, 87],
        [0, 57,  4, 22,  7,  9, 10, 11, 13, 14, 15, 51, 52, 50, 40,  0,  0,  0, 92, 93, 94,  0],
        [0,225,100, 29, 27,  6, 25,  5, 17, 16, 54, 55, 56,  0,229,  0, 82,  0, 89, 90, 91, 88],
        [0,224,227,226,  0,  0,  0, 44,  0,  0,  0,230,240,101,228, 80, 81, 79,  0, 98, 99,  0],
    ];
    const POSITIONS: [Option<(u8, u8)>; 256] = {
        let mut positions = [None; 256];
        let mut i = 0;
        while i < 22 * 6 {
            let id = ROWS[i / 22][i % 22];
            if id != 0 {
                positions[id as usize] = Some(((i % 22) as u8, (i / 22) as u8));
            }
            i += 1;
        }
        positions
    };
    POSITIONS[hid as usize].map(|(x, y)| (usize::from(x), usize::from(y)))
}

#[derive(Default)]
pub struct Chroma {
    sessions: HashMap<u64, Session>,
}

struct Session {
    game: String,
    last: Instant,
    tick: u64,
    next: u32,
    effects: HashMap<String, Effect>,
    primary: Option<Surface>,
}

#[derive(Clone)]
struct Effect {
    surface: Surface,
    frame: Frame,
}

// Games usually send several surfaces in succession. The shared canvas shows
// one stable surface per session instead of alternating between device classes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Surface {
    Headset,
    Mousepad,
    Keypad,
    Mouse,
    Device,
    Link,
    Desktop,
    Keyboard,
}

impl Surface {
    fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "keyboard" => Self::Keyboard,
            "chromalink" => Self::Link,
            "mouse" => Self::Mouse,
            "keypad" => Self::Keypad,
            "mousepad" => Self::Mousepad,
            "headset" => Self::Headset,
            _ => bail!("unsupported Chroma surface"),
        })
    }

    fn endpoint(name: &str) -> Result<Self> {
        let Some(id) = name.strip_prefix("devid=") else {
            return Self::parse(name);
        };
        Self::device(id)
    }

    fn device(id: &str) -> Result<Self> {
        // The API addresses a logical device by GUID. This never selects a
        // physical device or changes how NGineHub routes the shared game frame.
        ensure!(
            id.len() == 36
                && id.bytes().enumerate().all(|(i, b)| match i {
                    8 | 13 | 18 | 23 => b == b'-',
                    _ => b.is_ascii_hexdigit(),
                }),
            "invalid Chroma device ID"
        );
        Ok(if id.eq_ignore_ascii_case(DESKTOP) {
            Self::Desktop
        } else {
            Self::Device
        })
    }

    fn decode(path: &str, body: &Value) -> Result<Effect> {
        let Some((name, command)) = path.split_once('/') else {
            return Self::endpoint(path)?.effect(body);
        };
        // The original Unity REST client sends just the parameter in the body
        // and selects the effect by URL, including a bodyless /none.
        let surface = Self::parse(name)?;
        match command {
            "none" if body.is_null() => surface.render("CHROMA_NONE", body),
            "static" => surface.render("CHROMA_STATIC", body),
            "custom" => surface.render("CHROMA_CUSTOM", body),
            "custom2" if surface == Self::Mouse => surface.render("CHROMA_CUSTOM2", body),
            _ => bail!("unsupported Chroma command"),
        }
    }

    fn effect(self, body: &Value) -> Result<Effect> {
        ensure!(body.get("effects").is_none(), "unexpected Chroma batch");
        let kind = body["effect"].as_str().context("missing Chroma effect")?;
        let param = &body["param"];
        self.render(
            kind,
            if kind == "CHROMA_STATIC" {
                &param["color"]
            } else {
                param
            },
        )
    }

    fn render(self, kind: &str, param: &Value) -> Result<Effect> {
        let frame = match (self, kind) {
            (_, "CHROMA_NONE") => Frame::new(1, 1, vec![Rgb::default()])?,
            (_, "CHROMA_STATIC") => Frame::new(1, 1, vec![rgb(color(param, false)?)])?,
            (Self::Keyboard, "CHROMA_CUSTOM") => matrix(param, 22, 6, None)?,
            (Self::Keyboard, "CHROMA_CUSTOM_KEY") => {
                matrix(&param["color"], 22, 6, Some(&param["key"]))?
            }
            (Self::Keyboard, "CHROMA_CUSTOM2") => {
                matrix(&param["color"], 24, 8, Some(&param["key"]))?
            }
            (Self::Mouse, "CHROMA_CUSTOM2") => matrix(param, 7, 9, None)?,
            (Self::Keypad, "CHROMA_CUSTOM") => matrix(param, 5, 4, None)?,
            (Self::Headset | Self::Link, "CHROMA_CUSTOM") => strip(param, 5)?,
            (Self::Mousepad, "CHROMA_CUSTOM") => {
                // Older Chroma clients use 15 LEDs, REST v4 specifies 20.
                let legacy = param.as_array().is_some_and(|v| v.len() == 15);
                strip(param, if legacy { 15 } else { 20 })?
            }
            (Self::Device, "CHROMA_CUSTOM") => device_frame(param)?,
            (Self::Desktop, "CHROMA_CUSTOM") => desktop_frame(param)?,
            _ => bail!("unsupported Chroma effect"),
        };
        Ok(Effect {
            surface: self,
            frame,
        })
    }
}

fn array(value: &Value, size: usize) -> Result<&[Value]> {
    value
        .as_array()
        .filter(|v| v.len() == size)
        .map(Vec::as_slice)
        .context("invalid Chroma geometry")
}

fn color(value: &Value, key: bool) -> Result<u64> {
    let limit = if key { KEY_MASK * 2 } else { KEY_MASK };
    value
        .as_u64()
        .filter(|&n| n < limit)
        .context("invalid Chroma color")
}

fn rgb(bgr: u64) -> Rgb {
    Rgb(bgr as u8, (bgr >> 8) as u8, (bgr >> 16) as u8)
}

fn strip(param: &Value, width: usize) -> Result<Frame> {
    let pixels = array(param, width)?
        .iter()
        .map(|value| color(value, false).map(rgb))
        .collect::<Result<_>>()?;
    Frame::new(width, 1, pixels)
}

fn device_frame(param: &Value) -> Result<Frame> {
    let values = param.as_array().context("expected Chroma array")?;
    let first = values.first().context("empty Chroma array")?;
    if let Some(row) = first.as_array() {
        ensure!(
            (1..=24).contains(&row.len()) && values.len() <= 9,
            "invalid Chroma matrix size"
        );
        matrix(param, row.len(), values.len(), None)
    } else {
        ensure!(values.len() <= 24, "invalid Chroma strip size");
        strip(param, values.len())
    }
}

// The documented desktop grid is larger than a game frame. Reduce it to the
// shared canvas by averaging contiguous cells, retaining even one-LED cues.
fn desktop_frame(param: &Value) -> Result<Frame> {
    let mut bins = [[0u16; 4]; 24 * 9];
    for (y, row) in array(param, 19)?.iter().enumerate() {
        for (x, value) in array(row, 37)?.iter().enumerate() {
            let Rgb(r, g, b) = rgb(color(value, false)?);
            let bin = &mut bins[(y * 9 / 19) * 24 + x * 24 / 37];
            bin[0] += u16::from(r);
            bin[1] += u16::from(g);
            bin[2] += u16::from(b);
            bin[3] += 1;
        }
    }
    let pixels = bins
        .into_iter()
        .map(|[r, g, b, count]| {
            let mean = |sum: u16| ((sum + count / 2) / count) as u8;
            Rgb(mean(r), mean(g), mean(b))
        })
        .collect();
    Frame::new(24, 9, pixels)
}

fn matrix(base: &Value, width: usize, height: usize, keys: Option<&Value>) -> Result<Frame> {
    let mut pixels = Vec::with_capacity(width * height);
    for row in array(base, height)? {
        for value in array(row, width)? {
            pixels.push(rgb(color(value, false)?));
        }
    }
    if let Some(keys) = keys {
        // Center the logical key grid when drawing on the extended 24x8 canvas.
        let offset = (width - 22) / 2;
        for (y, row) in array(keys, 6)?.iter().enumerate() {
            for (x, value) in array(row, 22)?.iter().enumerate() {
                let key = color(value, true)?;
                if key & KEY_MASK != 0 {
                    pixels[(y + offset) * width + x + offset] = rgb(key);
                }
            }
        }
    }
    Frame::new(width, height, pixels)
}

fn batch(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .filter(|v| (1..=MAX_BATCH).contains(&v.len()))
        .map(Vec::as_slice)
        .context("invalid Chroma batch")
}

fn response(grouped: bool, mut replies: Vec<Value>) -> Value {
    if grouped {
        json!({"results": replies})
    } else {
        replies.pop().unwrap()
    }
}

impl Session {
    fn new(body: &Value, now: Instant) -> Result<Self> {
        let title = body["title"].as_str().context("missing Chroma title")?;
        let game = sdk_title(title, 64).context("invalid Chroma title")?;
        if let Some(category) = body.get("category") {
            ensure!(
                matches!(category.as_str(), Some("game" | "application")),
                "invalid Chroma category"
            );
        }
        if let Some(devices) = body.get("device_supported") {
            let names = devices
                .as_array()
                .filter(|list| (1..=6).contains(&list.len()))
                .context("invalid Chroma devices")?;
            for name in names {
                Surface::parse(name.as_str().context("invalid Chroma device")?)?;
            }
        }
        Ok(Self {
            game,
            last: now,
            tick: 0,
            next: 1,
            effects: HashMap::new(),
            primary: None,
        })
    }

    fn input(&self, stream: u64, payload: Payload) -> Input {
        Input {
            source: Source::Chroma,
            game: self.game.clone(),
            stream,
            payload,
        }
    }

    fn activate(&mut self, effect: Effect) -> Payload {
        if self.primary.is_some_and(|current| effect.surface < current) {
            return Payload::Heartbeat;
        }
        self.primary = Some(effect.surface);
        Payload::Frame(effect.frame)
    }

    fn define(&mut self, stream: u64, name: &str, body: &Value) -> Result<Value> {
        let group = body.get("effects");
        let items = if let Some(group) = group {
            ensure!(body.get("effect").is_none(), "ambiguous Chroma effect");
            batch(group)?
        } else {
            std::slice::from_ref(body)
        };
        ensure!(
            self.effects.len() + items.len() <= MAX_EFFECTS,
            "too many Chroma effects"
        );
        let next = self
            .next
            .checked_add(items.len() as u32)
            .context("Chroma ID limit")?;
        // Validate the entire batch before allocating IDs or mutating the cache.
        let effects = if group.is_some() {
            let surface = Surface::endpoint(name)?;
            items
                .iter()
                .map(|item| surface.effect(item))
                .collect::<Result<Vec<_>>>()?
        } else {
            vec![Surface::decode(name, body)?]
        };
        let mut replies = Vec::with_capacity(items.len());
        for (n, effect) in (self.next..next).zip(effects) {
            let id = format!("{stream:08X}-0000-4000-8000-{n:012X}");
            replies.push(json!({"result": 0, "id": id}));
            self.effects.insert(id, effect);
        }
        self.next = next;
        Ok(response(group.is_some(), replies))
    }

    fn by_id(&mut self, body: &Value, delete: bool) -> Result<(Value, Option<Effect>)> {
        // Unity's EffectIdentifierInput serializes the unused side as null.
        let group = body.get("ids").filter(|ids| !ids.is_null());
        let items = if let Some(group) = group {
            ensure!(body["id"].is_null(), "ambiguous Chroma ID");
            batch(group)?
        } else {
            std::slice::from_ref(&body["id"])
        };
        let mut ids = Vec::with_capacity(items.len());
        for item in items {
            let id = item
                .as_str()
                .filter(|id| id.len() == 36)
                .context("bad Chroma ID")?
                .to_ascii_uppercase();
            ensure!(self.effects.contains_key(&id), "unknown Chroma effect");
            ids.push(id);
        }
        let reply = response(group.is_some(), vec![json!({"result": 0}); ids.len()]);
        if delete {
            for id in ids {
                self.effects.remove(&id);
            }
            return Ok((reply, None));
        }
        let selected = ids
            .iter()
            .map(|id| &self.effects[id])
            .max_by_key(|e| e.surface);
        Ok((reply, selected.cloned()))
    }

    fn command(
        &mut self,
        stream: u64,
        method: &str,
        resource: &str,
        body: &Value,
    ) -> Result<(Value, Option<Payload>)> {
        let (reply, effect) = match (method, resource) {
            ("PUT", "heartbeat") => {
                self.tick = self.tick.saturating_add(1);
                (json!({"tick": self.tick}), None)
            }
            ("PUT", "effect") => self.by_id(body, false)?,
            ("DELETE", "effect") | ("PUT", "effect/remove") => self.by_id(body, true)?,
            ("POST", name) => (self.define(stream, name, body)?, None),
            ("PUT", name) => (json!({"result": 0}), Some(Surface::decode(name, body)?)),
            _ => bail!("unsupported Chroma request"),
        };
        let payload = if let Some(effect) = effect {
            Some(self.activate(effect))
        } else {
            // A session that only preloads animations never takes over lighting.
            self.primary.map(|_| Payload::Heartbeat)
        };
        Ok((reply, payload))
    }
}

impl Chroma {
    /// The listener resolves the caller once, while registering the session.
    pub fn bind_process(&mut self, stream: u64, peer: &super::identity::Process) {
        if let Some(session) = self.sessions.get_mut(&stream) {
            session.game = peer.game_key();
        }
    }

    fn register(&mut self, body: &Value, now: Instant, port: u16) -> Result<Value> {
        ensure!(
            self.sessions.len() < MAX_SESSIONS,
            "too many Chroma sessions"
        );
        let session = Session::new(body, now)?;
        // Keep the numeric identifier compatible with clients using signed int.
        let mut stream = u64::from(getrandom::u32().map_err(std::io::Error::other)? & 0x7fff_ffff);
        while stream == 0 || self.sessions.contains_key(&stream) {
            stream = stream % i32::MAX as u64 + 1;
        }
        self.sessions.insert(stream, session);
        Ok(json!({
            "sessionid": stream,
            "uri": format!("http://127.0.0.1:{port}/chromasdk/{stream}"),
        }))
    }

    pub fn request(
        &mut self,
        method: &str,
        path: &str,
        body: &Value,
        now: Instant,
        port: u16,
    ) -> Result<(Value, Option<Input>)> {
        self.sessions
            .retain(|_, s| now.saturating_duration_since(s.last) < TIMEOUT);
        let path = path.strip_suffix('/').unwrap_or(path);
        if path == "/razer/chromasdk" {
            let reply = match method {
                // Unity's REST ChromaConnectionManager requires three integers.
                "GET" => json!({"version": "4.0.0", "implementation": "NGineHub"}),
                "POST" => self.register(body, now, port)?,
                _ => bail!("unsupported Chroma request"),
            };
            return Ok((reply, None));
        }
        let path = path
            .strip_prefix("/chromasdk/")
            .context("invalid Chroma path")?;
        let (id, resource) = path.split_once('/').unwrap_or((path, ""));
        ensure!(
            id.len() <= 10 && id.bytes().all(|b| b.is_ascii_digit()),
            "bad Chroma session"
        );
        let stream = id.parse::<u64>()?;
        let session = self
            .sessions
            .get_mut(&stream)
            .context("unknown Chroma session")?;
        let close = method == "DELETE" && resource.is_empty();
        let (reply, payload) = if close {
            (json!({"result": 0}), Some(Payload::Stop))
        } else {
            session.command(stream, method, resource, body)?
        };
        session.last = session.last.max(now);
        let input = payload.map(|payload| session.input(stream, payload));
        if close {
            self.sessions.remove(&stream);
        }
        Ok((reply, input))
    }
}

#[cfg(test)]
mod tests;
