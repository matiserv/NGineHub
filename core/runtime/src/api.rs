//! Lokalne API huba dla innych programów, np. Stream Decka, Home Assistanta
//! i skryptów. Domyślnie wyłączone. Każdy program ma własną zgodę i klucz,
//! a hub trzyma tylko skrót klucza.

mod access;
mod sdk;
pub use sdk::{owns_lighting, preempt_lighting};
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
pub type GrantedHandler = dyn Fn(Call, Program) -> Result<Value, Refusal> + Send + Sync;

struct Shared {
    programs: Mutex<Programs>,
    pairings: Mutex<Pairings>,
    streams: Mutex<Vec<Subscription>>,
    sdk: Mutex<HashMap<usize, sdk::Client>>,
    #[cfg(test)]
    sdk_test: sdk::Pause,
    calls: Mutex<HashMap<u32, (Instant, u32)>>,
    connections: AtomicUsize,
    stopped: AtomicBool,
    lan: bool,
    handler: Box<GrantedHandler>,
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
    listener: Option<thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        lock(&self.shared.streams).clear();
        sdk::disconnect(&self.shared, None);
        if let Some(listener) = self.listener.take() {
            listener.thread().unpark();
            let _ = listener.join();
        }
    }
}

impl Server {
    pub fn start(
        programs: Programs,
        port: u16,
        handler: Box<Handler>,
        asked: Box<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        Self::start_guarded(
            programs,
            port,
            Box::new(move |call, _| handler(call)),
            asked,
        )
    }

    pub fn start_guarded(
        programs: Programs,
        port: u16,
        handler: Box<GrantedHandler>,
        asked: Box<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        let lan = programs.lan;
        let address = if lan {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let listener = bind_listener(address, port)?;
        listener.set_nonblocking(true)?;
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
        let listener = thread::Builder::new()
            .name("NGineHub API".into())
            .spawn(move || accept(&listener, &state))?;
        Ok(Self {
            shared,
            port,
            listener: Some(listener),
        })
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
        let mut programs = lock(&self.shared.programs);
        programs.list.retain(|program| program.id != id);
        lock(&self.shared.streams).retain(|stream| stream.program != id);
        sdk::disconnect(&self.shared, Some(id));
        programs.clone()
    }

    /// Wysyła zdarzenie do wszystkich, którzy słuchają. Kto nie nadąża,
    /// zostaje rozłączony, bo zgubiony stan jest gorszy niż ponowne połączenie.
    pub fn publish(&self, event: &str, data: &Value) {
        let text = format!("event: {event}\ndata: {data}\n\n");
        lock(&self.shared.streams).retain(|stream| stream.sender.try_send(text.clone()).is_ok());
    }
}

#[cfg(not(windows))]
fn bind_listener(address: Ipv4Addr, port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((address, port))
}

#[cfg(windows)]
fn bind_listener(address: Ipv4Addr, port: u16) -> io::Result<TcpListener> {
    use std::os::windows::io::FromRawSocket;
    use windows::Win32::Networking::WinSock::*;
    // Let std own Winsock initialisation for the lifetime of the process.
    let _init = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    // SAFETY: this listener owns the socket on every return path. Both input
    // buffers have the sizes and byte order required by their Winsock calls.
    unsafe {
        let raw = WSASocketW(
            AF_INET.0.into(),
            SOCK_STREAM.0,
            IPPROTO_TCP.0,
            None,
            0,
            WSA_FLAG_NO_HANDLE_INHERIT | WSA_FLAG_OVERLAPPED,
        )
        .map_err(io::Error::other)?;
        let listener = TcpListener::from_raw_socket(raw.0 as _);
        let mut addr = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: port.to_be(),
            ..Default::default()
        };
        addr.sin_addr.S_un.S_addr = u32::from_ne_bytes(address.octets());
        if setsockopt(
            raw,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            Some(&1_i32.to_ne_bytes()),
        ) == SOCKET_ERROR
            || bind(
                raw,
                (&raw const addr).cast(),
                size_of::<SOCKADDR_IN>() as i32,
            ) == SOCKET_ERROR
            || listen(raw, 128) == SOCKET_ERROR
        {
            return Err(io::Error::from_raw_os_error(WSAGetLastError().0));
        }
        Ok(listener)
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            thread::park_timeout(Duration::from_millis(10));
            continue;
        };
        let near = stream
            .peer_addr()
            .is_ok_and(|peer| is_near(peer.ip(), shared.lan));
        if !near
            || stream.set_nonblocking(false).is_err()
            || shared.connections.load(Ordering::SeqCst) >= MAX_CONNECTIONS
        {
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
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let request = match Request::read(sdk::FrameReader::new(
        &stream,
        Duration::from_secs(5),
        None,
    )?) {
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
    Stream(Program),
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
        ("GET", ["v1", "stream"]) => return Ok(Answer::Stream(program)),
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
    match (shared.handler)(call, program) {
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

struct Subscription {
    program: u32,
    sender: SyncSender<String>,
    ticket: Arc<()>,
}

struct Following<'a>(&'a Shared, Arc<()>);
impl Drop for Following<'_> {
    fn drop(&mut self) {
        lock(&self.0.streams).retain(|s| !Arc::ptr_eq(&s.ticket, &self.1));
    }
}

/// Zdarzenia na żywo jako `text/event-stream`.
fn follow(stream: &TcpStream, shared: &Shared, program: Program) -> io::Result<()> {
    let (sender, events): (_, Receiver<String>) = sync_channel(64);
    let ticket = Following(shared, Arc::new(()));
    {
        let programs = lock(&shared.programs);
        let mut streams = lock(&shared.streams);
        if shared.stopped.load(Ordering::SeqCst) || !programs.list.contains(&program) {
            return Ok(());
        }
        // Keep capacity for other keys, commands and SDK upgrades.
        if streams.len() >= MAX_CONNECTIONS / 2
            || streams.iter().filter(|s| s.program == program.id).count() >= 3
        {
            drop(streams);
            drop(programs);
            return respond(stream, &Response::error(429, "too many streams"));
        }
        streams.push(Subscription {
            program: program.id,
            sender,
            ticket: ticket.1.clone(),
        });
    }
    http::open_stream(stream)?;
    loop {
        let text = match events.recv_timeout(QUIET) {
            Ok(text) => text,
            // Komentarz wykrywa zerwane połączenie.
            Err(RecvTimeoutError::Timeout) => ":\n\n".into(),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if shared.stopped.load(Ordering::SeqCst) || !lock(&shared.programs).list.contains(&program)
        {
            return Ok(());
        }
        io::Write::write_all(&mut { stream }, text.as_bytes())?;
    }
}

#[cfg(test)]
mod tests;
