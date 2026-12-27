//! Lokalne API huba dla innych programów, np. Stream Decka, Home Assistanta
//! i skryptów. Domyślnie wyłączone. Każdy program ma własną zgodę i klucz,
//! a hub trzyma tylko skrót klucza.

mod access;
mod sdk;
pub use sdk::owns_lighting;
mod http;

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

pub use access::{Access, Pairing, Program, Programs};
use access::{Pairings, new_token};
use http::{Request, Response, respond};
use serde::Deserialize;
use serde_json::{Value, json};

pub const PORT: u16 = 47325;
const MAX_CONNECTIONS: usize = 32;
/// Tyle poleceń na sekundę wystarcza suwakowi, a pętla bez przerwy nie
/// zatrzyma okna.
const MAX_CALLS: u32 = 30;
const QUIET: Duration = Duration::from_secs(20);

/// Zmiana wspólnego RGB. Pominięte pola zostają bez zmian.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RgbChange {
    pub enabled: Option<bool>,
    pub effect: Option<String>,
    pub colour: Option<crate::config::Rgb>,
    pub accent: Option<crate::config::Rgb>,
    pub background: Option<crate::config::Rgb>,
    pub brightness: Option<f32>,
    pub speed: Option<f32>,
    pub intensity: Option<f32>,
    /// Po tylu sekundach wraca poprzedni wygląd. Zero zostawia nowy.
    pub seconds: u16,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// Nazwa, którą użytkownik wpisuje w regule.
    pub event: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Devices,
    Rgb,
    ChangeRgb(RgbChange),
    SessionLighting {
        owner: usize,
        change: Option<RgbChange>,
    },
    Batteries,
    GameProfiles,
    Effects,
    Scenes,
    UseScene {
        id: u32,
        seconds: u16,
    },
    Event {
        program: String,
        event: Event,
    },
}

/// Dlaczego polecenie się nie udało. Tekst jest dla autora programu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotFound,
    Invalid(&'static str),
    Busy,
}

/// Okno huba odpowiada na polecenia, bo tylko ono zna urządzenia.
pub type Handler = dyn Fn(Call) -> Result<Value, Refusal> + Send + Sync;

struct Shared {
    programs: Mutex<Programs>,
    pairings: Mutex<Pairings>,
    streams: Mutex<Vec<(u32, SyncSender<String>)>>,
    sdk: Mutex<HashMap<usize, sdk::Client>>,
    #[cfg(test)]
    sdk_test: sdk::Pause,
    calls: Mutex<HashMap<u32, (Instant, u32)>>,
    connections: AtomicUsize,
    stopped: AtomicBool,
    lan: bool,
    handler: Box<Handler>,
    /// Nowa prośba o dostęp, żeby hub ją od razu pokazał.
    asked: Box<dyn Fn() + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Działający serwer. Porzucony kończy pracę i rozłącza wszystkich.
pub struct Server {
    shared: Arc<Shared>,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        lock(&self.shared.streams).clear();
        sdk::disconnect(&self.shared, None);
        // Budzi wątek, który czeka na połączenie.
        let _ = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_millis(200),
        );
    }
}

impl Server {
    pub fn start(
        programs: Programs,
        port: u16,
        handler: Box<Handler>,
        asked: Box<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        let lan = programs.lan;
        let address = if lan {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let listener = TcpListener::bind((address, port))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            programs: Mutex::new(programs),
            pairings: Mutex::default(),
            streams: Mutex::default(),
            sdk: Mutex::default(),
            #[cfg(test)]
            sdk_test: Default::default(),
            calls: Mutex::default(),
            connections: AtomicUsize::new(0),
            stopped: AtomicBool::new(false),
            lan,
            handler,
            asked,
        });
        let state = shared.clone();
        thread::Builder::new()
            .name("NGineHub API".into())
            .spawn(move || accept(&listener, &state))?;
        Ok(Self { shared, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn programs(&self) -> Programs {
        lock(&self.shared.programs).clone()
    }

    /// Prośby, które czekają na decyzję użytkownika.
    pub fn waiting(&self) -> Vec<Pairing> {
        lock(&self.shared.pairings).waiting(Instant::now())
    }

    /// Program odbierze klucz sam. `None`, gdy prośba wygasła.
    pub fn decide(&self, id: &str, allow: bool) -> Option<Programs> {
        let mut pairings = lock(&self.shared.pairings);
        let pairing = pairings.decide(id, allow, Instant::now())?;
        let mut programs = lock(&self.shared.programs);
        if let Some(token) = &pairing.token {
            programs.add(&pairing.name, pairing.access, token)?;
        }
        Some(programs.clone())
    }

    /// Klucz do ręcznego wklejenia, np. w Home Assistancie.
    pub fn add(&self, name: &str, access: Access) -> Option<(String, Programs)> {
        let token = new_token().ok()?;
        let mut programs = lock(&self.shared.programs);
        programs.add(name, access, &token)?;
        Some((token, programs.clone()))
    }

    pub fn remove(&self, id: u32) -> Programs {
        lock(&self.shared.streams).retain(|(program, _)| *program != id);
        let mut programs = lock(&self.shared.programs);
        programs.list.retain(|program| program.id != id);
        sdk::disconnect(&self.shared, Some(id));
        programs.clone()
    }

    /// Wysyła zdarzenie do wszystkich, którzy słuchają. Kto nie nadąża,
    /// zostaje rozłączony, bo zgubiony stan jest gorszy niż ponowne połączenie.
    pub fn publish(&self, event: &str, data: &Value) {
        let text = format!("event: {event}\ndata: {data}\n\n");
        lock(&self.shared.streams).retain(|(_, stream)| stream.try_send(text.clone()).is_ok());
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        let near = stream
            .peer_addr()
            .is_ok_and(|peer| is_near(peer.ip(), shared.lan));
        if !near || shared.connections.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            continue;
        }
        shared.connections.fetch_add(1, Ordering::SeqCst);
        let state = shared.clone();
        thread::spawn(move || {
            let _ = serve(stream, &state);
            state.connections.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// Komputer użytkownika, a z jego zgodą także sieć domowa. Nigdy internet.
fn is_near(address: IpAddr, lan: bool) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_loopback() || (lan && (address.is_private() || address.is_link_local()))
        }
        IpAddr::V6(address) => address.is_loopback(),
    }
}

fn serve(stream: TcpStream, shared: &Shared) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let request = match Request::read(&stream) {
        Ok(request) => request,
        Err(refusal) => return respond(&stream, &refusal),
    };
    if !request.is_direct() {
        // Strona WWW nie może sterować hubem, nawet gdy zna jego adres.
        return respond(
            &stream,
            &Response::error(403, "requests from websites are refused"),
        );
    }
    match answer(&request, shared) {
        Answer::Reply(response) => respond(&stream, &response),
        Answer::Sdk(program) => sdk::serve(stream, shared, program),
        Answer::Stream(program) => follow(&stream, shared, program),
    }
}

enum Answer {
    Sdk(Program),
    Reply(Response),
    Stream(u32),
}

fn answer(request: &Request, shared: &Shared) -> Answer {
    let reply = match route(request, shared) {
        Ok(Answer::Reply(response)) => response,
        Ok(stream) => return stream,
        Err(response) => response,
    };
    Answer::Reply(reply)
}

fn route(request: &Request, shared: &Shared) -> Result<Answer, Response> {
    let path: Vec<_> = request.path.trim_matches('/').split('/').collect();
    let method = request.method.as_str();
    match (method, path.as_slice()) {
        ("GET", ["v1"]) => {
            let info = json!({"name": "NGineHub", "version": env!("CARGO_PKG_VERSION"), "api": 1});
            return Ok(Answer::Reply(Response::ok(info)));
        }
        ("POST", ["v1", "pair"]) => return pair(request, shared).map(Answer::Reply),
        ("GET", ["v1", "pair", id]) => {
            let state = lock(&shared.pairings).collect(id, Instant::now());
            let state = state.ok_or(Response::error(404, "unknown or expired request"))?;
            return Ok(Answer::Reply(Response::ok(state)));
        }
        _ => {}
    }
    let program = request
        .token
        .as_deref()
        .and_then(|token| lock(&shared.programs).find(token))
        .ok_or(Response::error(401, "missing or unknown key"))?;
    if !has_time(shared, program.id) {
        return Err(Response::error(429, "too many requests"));
    }
    if program.access.sdk() {
        if method == "POST" && path.as_slice() == ["v1", "sdk"] && request.upgrade {
            return Ok(Answer::Sdk(program));
        }
        return Err(Response::error(403, "key restricted to SDK session"));
    }
    let call = match (method, path.as_slice()) {
        ("GET", ["v1", "stream"]) => return Ok(Answer::Stream(program.id)),
        ("GET", ["v1", "devices"]) => Call::Devices,
        ("GET", ["v1", "effects"]) => Call::Effects,
        ("GET", ["v1", "scenes"]) => Call::Scenes,
        ("GET", ["v1", "rgb"]) => Call::Rgb,
        ("POST" | "PATCH", ["v1", "rgb"]) => Call::ChangeRgb(request.json()?),
        ("POST", ["v1", "scenes", id]) => {
            #[derive(Default, Deserialize)]
            #[serde(deny_unknown_fields, default)]
            struct Options {
                seconds: u16,
            }
            let id = id
                .parse()
                .map_err(|_| Response::error(404, "unknown scene"))?;
            let Options { seconds } = request.optional_json()?;
            Call::UseScene { id, seconds }
        }
        ("POST", ["v1", "events"]) => {
            let event: Event = request.json()?;
            let short = |text: &str, limit| text.chars().count() <= limit;
            let named = !event.event.trim().is_empty() && short(&event.event, 60);
            if !named || !short(&event.title, 80) || !short(&event.text, 300) {
                return Err(Response::error(
                    400,
                    "event 1-60, title 80, text 300 characters",
                ));
            }
            Call::Event {
                program: program.name.clone(),
                event,
            }
        }
        _ => return Err(Response::error(404, "unknown address or method")),
    };
    let reads = matches!(
        call,
        Call::Devices | Call::Rgb | Call::Effects | Call::Scenes
    );
    if !reads && program.access != Access::Control {
        return Err(Response::error(403, "this key can only read"));
    }
    match (shared.handler)(call) {
        Ok(value) => Ok(Answer::Reply(Response::ok(value))),
        Err(Refusal::NotFound) => Err(Response::error(404, "not found")),
        Err(Refusal::Invalid(why)) => Err(Response::error(400, why)),
        Err(Refusal::Busy) => Err(Response::error(503, "hub is busy")),
    }
}

fn pair(request: &Request, shared: &Shared) -> Result<Response, Response> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Ask {
        name: String,
        #[serde(default)]
        access: Access,
    }
    let ask: Ask = request.json()?;
    let added = lock(&shared.pairings).ask(&ask.name, ask.access, Instant::now());
    let pairing = match added {
        Ok(Some(pairing)) => pairing,
        Ok(None) => {
            return Err(Response::error(
                429,
                "wait for the open requests or fix the name",
            ));
        }
        Err(_) => return Err(Response::error(503, "no random source")),
    };
    (shared.asked)();
    Ok(Response::ok(
        json!({"id": pairing.id, "code": pairing.code}),
    ))
}

fn has_time(shared: &Shared, program: u32) -> bool {
    let mut calls = lock(&shared.calls);
    let now = Instant::now();
    let (since, count) = calls.entry(program).or_insert((now, 0));
    if now - *since >= Duration::from_secs(1) {
        (*since, *count) = (now, 0);
    }
    *count += 1;
    *count <= MAX_CALLS
}

/// Zdarzenia na żywo jako `text/event-stream`.
fn follow(stream: &TcpStream, shared: &Shared, program: u32) -> io::Result<()> {
    let (sender, events): (_, Receiver<String>) = sync_channel(64);
    http::open_stream(stream)?;
    lock(&shared.streams).push((program, sender));
    loop {
        let text = match events.recv_timeout(QUIET) {
            Ok(text) => text,
            // Komentarz wykrywa zerwane połączenie.
            Err(RecvTimeoutError::Timeout) => ":\n\n".into(),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        io::Write::write_all(&mut { stream }, text.as_bytes())?;
    }
}

#[cfg(test)]
mod tests;
