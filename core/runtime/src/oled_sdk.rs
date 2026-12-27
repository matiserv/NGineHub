// SPDX-License-Identifier: MIT
// Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

//! OLED SDK v1. Aplikacja może na chwilę zastąpić zawartość udostępnionego
//! ekranu tekstem lub obrazem 1-bitowym. Strony, ustawienia i sterowanie
//! sprzętem pozostają w silniku. Każdy ekran przechowuje tylko ostatni obraz.
use serde::{Deserialize, Serialize};
#[cfg(any(windows, test))]
use std::sync::Arc;
#[cfg(any(windows, test))]
use std::time::{Duration, Instant};

pub const VERSION: u8 = 1;
pub const MAX_LINE: usize = 16_384;
pub const DEFAULT_TTL_MS: i64 = 2_000;
pub const MIN_TTL_MS: i64 = 100;
pub const MAX_TTL_MS: i64 = 30_000;
pub const MAX_TEXT_CHARS: usize = 256;
pub const MAX_TEXT_LINES: usize = 4;
#[cfg(any(windows, test))]
const MAX_SCREENS: usize = 16;
#[cfg(any(windows, test))]
const MAX_BYTES: usize = 4096;

fn default_ttl() -> i64 {
    DEFAULT_TTL_MS
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List {},
    Text {
        screen: String,
        text: String,
        #[serde(default = "default_ttl")]
        ttl_ms: i64,
    },
    Frame {
        screen: String,
        hex: String,
        #[serde(default = "default_ttl")]
        ttl_ms: i64,
    },
    Clear {
        screen: String,
    },
}

impl Request {
    pub fn parse(line: &[u8]) -> Result<Self, Error> {
        if line.len() > MAX_LINE {
            return Err(Error::LineTooLong);
        }
        serde_json::from_slice(line).map_err(|_| Error::InvalidRequest)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub width: usize,
    pub height: usize,
}

#[cfg(any(windows, test))]
fn identifier(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

#[cfg(any(windows, test))]
impl Screen {
    fn valid(&self) -> bool {
        identifier(&self.id)
            && !self.name.trim().is_empty()
            && self.name.len() <= 160
            && !self.name.chars().any(char::is_control)
            && (1..=512).contains(&self.width)
            && (1..=256).contains(&self.height)
            && self.width.div_ceil(8) * self.height <= MAX_BYTES
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidRequest,
    LineTooLong,
    UnknownScreen,
    InvalidTtl,
    InvalidText,
    InvalidFrame,
    Unavailable,
    Timeout,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub version: u8,
    pub ok: bool,
    pub screens: Vec<Screen>,
    pub error: Option<Error>,
}

#[cfg(windows)]
impl Reply {
    fn success(screens: Vec<Screen>) -> Self {
        Self {
            version: VERSION,
            ok: true,
            screens,
            error: None,
        }
    }

    fn fail(error: Error) -> Self {
        Self {
            version: VERSION,
            ok: false,
            screens: Vec::new(),
            error: Some(error),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    /// Kolejne wiersze od góry, najbardziej znaczący bit jest po lewej.
    Frame(Vec<u8>),
}

impl Content {
    pub fn pixel(&self, x: usize, y: usize, width: usize) -> bool {
        let Self::Frame(bytes) = self else {
            return false;
        };
        if x >= width {
            return false;
        }
        y.checked_mul(width.div_ceil(8))
            .and_then(|row| row.checked_add(x / 8))
            .and_then(|index| bytes.get(index))
            .is_some_and(|byte| byte & (0x80 >> (x % 8)) != 0)
    }

    #[cfg(any(windows, test))]
    fn text(text: String) -> Result<Self, Error> {
        if text.trim().is_empty()
            || text.chars().count() > MAX_TEXT_CHARS
            || text.split('\n').count() > MAX_TEXT_LINES
            || text.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(Error::InvalidText);
        }
        Ok(Self::Text(text))
    }

    #[cfg(any(windows, test))]
    fn frame(hex: &str, screen: &Screen) -> Result<Self, Error> {
        let stride = screen.width.div_ceil(8);
        let length = stride * screen.height;
        if hex.len() != 2 * length || !hex.is_ascii() {
            return Err(Error::InvalidFrame);
        }
        let mut bytes = Vec::with_capacity(length);
        let padding = (8 - screen.width % 8) % 8;
        let mask = (1u8 << padding) - 1;
        for pair in hex.as_bytes().as_chunks::<2>().0 {
            let digit = |b: u8| (b as char).to_digit(16).ok_or(Error::InvalidFrame);
            let byte = ((digit(pair[0])? << 4) | digit(pair[1])?) as u8;
            if (bytes.len() + 1) % stride == 0 && byte & mask != 0 {
                return Err(Error::InvalidFrame);
            }
            bytes.push(byte);
        }
        Ok(Self::Frame(bytes))
    }
}

#[cfg(any(windows, test))]
struct Slot {
    screen: Screen,
    active: Option<(Instant, Arc<Content>)>,
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct Registry(Vec<Slot>);

#[cfg(any(windows, test))]
impl Registry {
    fn set_screens(&mut self, screens: Vec<Screen>) {
        // Niejednoznaczny identyfikator mógłby kierować obraz na inny ekran.
        if screens.len() > MAX_SCREENS
            || screens
                .iter()
                .enumerate()
                .any(|(i, s)| !s.valid() || screens[..i].iter().any(|other| other.id == s.id))
        {
            self.0.clear();
            return;
        }
        if self.0.iter().map(|slot| &slot.screen).eq(&screens) {
            return;
        }
        let mut old = std::mem::take(&mut self.0);
        self.0 = screens
            .into_iter()
            .map(|screen| {
                let active = old
                    .iter_mut()
                    .find(|slot| slot.screen == screen)
                    .and_then(|slot| slot.active.take());
                Slot { screen, active }
            })
            .collect();
    }

    fn find(&mut self, id: &str) -> Result<&mut Slot, Error> {
        self.0
            .iter_mut()
            .find(|slot| slot.screen.id == id)
            .ok_or(Error::UnknownScreen)
    }

    /// Zegar monotoniczny uniezależnia wygaszenie od zmian czasu systemowego.
    /// Silnik pyta przy renderowaniu, więc nie potrzebujemy wątku zegara.
    fn content(&mut self, id: &str, now: Instant) -> Option<Arc<Content>> {
        let slot = self.find(id).ok()?;
        let (end, content) = slot.active.as_ref()?;
        if now >= *end {
            slot.active = None;
            return None;
        }
        Some(content.clone())
    }

    fn apply(&mut self, request: Request, now: Instant) -> Result<Vec<Screen>, Error> {
        let (slot, content, ttl_ms) = match request {
            Request::List {} => return Ok(self.0.iter().map(|slot| slot.screen.clone()).collect()),
            Request::Clear { screen } => {
                self.find(&screen)?.active = None;
                return Ok(Vec::new());
            }
            Request::Text {
                screen,
                text,
                ttl_ms,
            } => (self.find(&screen)?, Content::text(text)?, ttl_ms),
            Request::Frame {
                screen,
                hex,
                ttl_ms,
            } => {
                let slot = self.find(&screen)?;
                let content = Content::frame(&hex, &slot.screen)?;
                (slot, content, ttl_ms)
            }
        };
        if !(MIN_TTL_MS..=MAX_TTL_MS).contains(&ttl_ms) {
            return Err(Error::InvalidTtl);
        }
        // Podmieniamy poprzednią treść dopiero po pełnej weryfikacji żądania.
        let deadline = now + Duration::from_millis(ttl_ms as u64);
        slot.active = Some((deadline, Arc::new(content)));
        Ok(Vec::new())
    }
}

#[cfg(windows)]
pub use pipe::{Server, call};

#[cfg(windows)]
mod pipe {
    use super::*;
    use crate::sdk_pipe;
    use std::{io, sync::Mutex};

    fn path(provider: &str) -> io::Result<String> {
        if !identifier(provider) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(format!(r"\\.\pipe\nginehub-oled-v1-{provider}"))
    }

    pub fn call(provider: &str, request: &Request) -> Reply {
        let Ok(path) = path(provider) else {
            return Reply::fail(Error::InvalidRequest);
        };
        match sdk_pipe::exchange::<Reply>(&path, request, MAX_LINE) {
            Ok(reply) if reply.version == VERSION => reply,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Reply::fail(Error::Timeout),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                Reply::fail(Error::LineTooLong)
            }
            _ => Reply::fail(Error::Unavailable),
        }
    }

    pub struct Server {
        _listener: sdk_pipe::Background,
        registry: Arc<Mutex<Registry>>,
    }

    impl Server {
        pub fn start(provider: &str) -> io::Result<Self> {
            let registry = Arc::new(Mutex::new(Registry::default()));
            let shared = registry.clone();
            let listener = sdk_pipe::Background::start(
                path(provider)?,
                MAX_LINE,
                move |line| {
                    Request::parse(line)
                        .and_then(|request| shared.lock().unwrap().apply(request, Instant::now()))
                        .map_or_else(Reply::fail, Reply::success)
                },
                Reply::fail(Error::LineTooLong),
            )?;
            Ok(Self {
                _listener: listener,
                registry,
            })
        }

        /// Wyłącznie aktualnie podłączone wyświetlacze ze zgodą użytkownika.
        /// Cofnięcie zgody lub zmiana modelu kasuje poprzednią ramkę.
        pub fn set_screens(&self, screens: Vec<Screen>) {
            self.registry.lock().unwrap().set_screens(screens);
        }

        pub fn content(&self, id: &str) -> Option<Arc<Content>> {
            self.registry.lock().unwrap().content(id, Instant::now())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        [
            ("keyboard", "Apex 7 TKL", crate::oled::KEYBOARD),
            ("station", "Arctis Nova Pro", crate::oled::STATION),
        ]
        .into_iter()
        .map(|(id, name, (width, height))| Screen {
            id: id.into(),
            name: name.into(),
            width,
            height,
        })
        .collect()
    }

    fn text(id: &str, value: &str, ttl_ms: i64) -> Request {
        Request::Text {
            screen: id.into(),
            text: value.into(),
            ttl_ms,
        }
    }

    #[test]
    fn sdk_is_opt_in_even_for_an_existing_enabled_screen() {
        let display: crate::oled::Display = serde_json::from_str(r#"{"on":true}"#).unwrap();
        assert!(display.on && !display.sdk);
        assert!(!crate::oled::Display::default().sdk);
    }

    #[test]
    fn protocol_has_no_paths_hid_writes_settings_or_implicit_screen() {
        let request = br#"{"op":"text","screen":"keyboard","text":"Hello"}"#;
        assert_eq!(
            Request::parse(request),
            Ok(text("keyboard", "Hello", DEFAULT_TTL_MS))
        );
        for line in [
            r#"{"op":"text","text":"Hello"}"#,
            r#"{"op":"frame","screen":"station","hex":"ff","file":"info.bmp"}"#,
            r#"{"op":"list","sdk":true}"#,
            r#"{"op":"hid","report":[0,1]}"#,
            r#"{"op":"clear","screen":"keyboard","screen":"station"}"#,
            r#"{"op":"text","screen":"keyboard","text":"Hello","ttl_ms":null}"#,
        ] {
            assert_eq!(Request::parse(line.as_bytes()), Err(Error::InvalidRequest));
        }
        assert_eq!(
            Request::parse(&vec![b' '; MAX_LINE + 1]),
            Err(Error::LineTooLong)
        );
        assert!(!identifier(r"demo\another"));
        assert!(!identifier(".."));
    }

    #[test]
    fn frames_are_row_major_msb_first_and_validate_padding_for_each_row() {
        let screen = Screen {
            width: 9,
            height: 2,
            ..screens().remove(0)
        };
        let image = Content::frame("81804000", &screen).unwrap();
        for y in 0..2 {
            for x in 0..9 {
                assert_eq!(
                    image.pixel(x, y, 9),
                    matches!((x, y), (0 | 7 | 8, 0) | (1, 1))
                );
            }
        }
        assert!(!image.pixel(9, 0, 9));
        assert!(!image.pixel(0, usize::MAX, usize::MAX));
        for hex in ["81814000", "81804001", "gg804000", "818040", "8130é00"] {
            assert_eq!(Content::frame(hex, &screen), Err(Error::InvalidFrame));
        }
    }

    #[test]
    fn bounded_text_accepts_unicode_and_up_to_four_lines() {
        assert!(Content::text("Światło\nGröße\nÉcran\n遊戲".into()).is_ok());
        assert!(Content::text("ą".repeat(MAX_TEXT_CHARS)).is_ok());
        assert!(Content::text("ą".repeat(MAX_TEXT_CHARS + 1)).is_err());
        for invalid in ["", " \n ", "a\rb", "a\0b", "1\n2\n3\n4\n5"] {
            assert_eq!(Content::text(invalid.into()), Err(Error::InvalidText));
        }
    }

    #[test]
    fn independent_deadlines_clear_and_invalid_updates_do_not_erase_a_valid_view() {
        let mut registry = Registry::default();
        let now = Instant::now();
        assert_eq!(
            registry.apply(text("keyboard", "W", 100), now),
            Err(Error::UnknownScreen)
        );
        registry.set_screens(screens());
        assert_eq!(registry.apply(Request::List {}, now).unwrap(), screens());
        registry.apply(text("keyboard", "A", 500), now).unwrap();
        registry.apply(text("keyboard", "W", 100), now).unwrap();
        registry
            .apply(text("station", "Chat", MAX_TTL_MS), now)
            .unwrap();
        for ttl in [-1, 0, MIN_TTL_MS - 1, MAX_TTL_MS + 1, i64::MAX] {
            assert_eq!(
                registry.apply(text("keyboard", "B", ttl), now),
                Err(Error::InvalidTtl)
            );
        }
        let short = Request::Frame {
            screen: "keyboard".into(),
            hex: "ff".into(),
            ttl_ms: 100,
        };
        assert_eq!(registry.apply(short, now), Err(Error::InvalidFrame));
        let early = now + Duration::from_millis(99);
        assert_eq!(
            registry.content("keyboard", early).as_deref(),
            Some(&Content::Text("W".into()))
        );
        let end = now + Duration::from_millis(100);
        assert!(registry.content("keyboard", end).is_none());
        assert!(registry.content("station", end).is_some());
        let clear = Request::Clear {
            screen: "station".into(),
        };
        registry.apply(clear.clone(), end).unwrap();
        registry.apply(clear, end).unwrap();
        assert!(registry.content("station", end).is_none());
    }

    #[test]
    fn revocation_and_replacement_forget_content_without_touching_other_screens() {
        let mut registry = Registry::default();
        let now = Instant::now();
        registry.set_screens(screens());
        for screen in screens() {
            registry.apply(text(&screen.id, "1", 500), now).unwrap();
        }
        let mut next = screens();
        next.reverse();
        next[0].name = "Another station".into();
        registry.set_screens(next);
        assert!(registry.content("station", now).is_none());
        assert!(registry.content("keyboard", now).is_some());
        registry.set_screens(vec![]);
        registry.set_screens(screens());
        assert!(registry.content("keyboard", now).is_none());
        let duplicate = screens().remove(0);
        registry.set_screens(vec![duplicate.clone(), duplicate]);
        assert!(registry.apply(Request::List {}, now).unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn isolated_server_handles_a_full_frame_and_consecutive_clients() {
        let provider = format!("test-{}", std::process::id());
        let server = Server::start(&provider).unwrap();
        assert!(Server::start(&provider).is_err());
        assert!(call(&provider, &Request::List {}).screens.is_empty());
        server.set_screens(screens());
        assert_eq!(call(&provider, &Request::List {}).screens, screens());
        let frame = Request::Frame {
            screen: "station".into(),
            hex: "aF".repeat(1024),
            ttl_ms: 30_000,
        };
        assert!(call(&provider, &frame).ok);
        assert_eq!(
            server.content("station").as_deref(),
            Some(&Content::Frame(vec![0xaf; 1024]))
        );
        assert_eq!(
            call(&provider, &text("other", "bad", 500)).error,
            Some(Error::UnknownScreen)
        );
        assert!(server.content("keyboard").is_none());
        let clear = Request::Clear {
            screen: "station".into(),
        };
        assert!(call(&provider, &clear).ok);
        assert!(server.content("station").is_none());
    }

    /// Próba międzyjęzykowa na wirtualnych ekranach, bez włączania silników.
    #[cfg(windows)]
    #[test]
    #[ignore = "requires Python and the example OLED SDK client"]
    fn python_demo_server() {
        let server = Server::start("demo").unwrap();
        server.set_screens(screens());
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut process = std::process::Command::new("python")
            .current_dir(workspace)
            .args(["-B", "sdk/oled/test_pipe.py", "demo"])
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = process.try_wait().unwrap() {
                assert!(status.success(), "Python OLED SDK test failed: {status}");
                break;
            }
            if Instant::now() >= deadline {
                let _ = process.kill();
                let _ = process.wait();
                panic!("Python OLED SDK test timed out");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(server.content("keyboard").is_none());
        assert!(server.content("station").is_none());
    }
}
