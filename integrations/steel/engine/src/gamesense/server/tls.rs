//! Two local TLS listeners. All transports publish through the same game
//! router. Only loopback clients can connect. Web clients require an explicit loopback origin.
use super::*;
use game::chroma::trust;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use tungstenite::{Message, handshake::server as ws, protocol::WebSocketConfig};

mod https;
mod identity;
#[cfg(test)]
mod tests;

const LIMIT: usize = 12;
const TIMEOUT_IO: Duration = Duration::from_secs(5);
const ROOT: &str = "/razer/chromasdk";
type Tls = StreamOwned<ServerConnection, Socket>;

// Closing a duplicate Winsock handle need not interrupt an already pending
// blocking read. Bound the time to stop even during a half-finished handshake.
struct Socket {
    tcp: TcpStream,
    stopping: Arc<AtomicBool>,
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        while !self.stopping.load(Ordering::Acquire) {
            match self.tcp.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) && start.elapsed() < TIMEOUT_IO =>
                {
                    continue;
                }
                result => return result,
            }
        }
        Err(io::ErrorKind::ConnectionAborted.into())
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.stopping.load(Ordering::Acquire) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        self.tcp.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(super) struct Listeners {
    config: Option<Arc<ServerConfig>>,
    https: Option<Listener>,
    wss: Option<Listener>,
    retry: Option<Instant>,
}

impl Listeners {
    pub(super) fn update(
        &mut self,
        games: &Arc<Mutex<GameSense>>,
        changed: impl Fn() + Send + Sync + 'static,
    ) {
        let now = Instant::now();
        if self.https.is_some() && self.wss.is_some() || self.retry.is_some_and(|at| now < at) {
            return;
        }
        self.retry = Some(now + Duration::from_secs(30));
        if self.config.is_none() {
            match identity::load() {
                Ok(config) => self.config = Some(config),
                Err(_) => {
                    ngine_core::trace::error("Chroma TLS", "local identity unavailable");
                    return;
                }
            }
        }
        let config = self.config.as_ref().unwrap();
        let changed: Notify = Arc::new(changed);
        for (port, slot) in [(54236, &mut self.https), (13339, &mut self.wss)] {
            if slot.is_some() {
                continue;
            }
            let rest = (port == 54236).then(|| Arc::new(Mutex::new(Chroma::default())));
            match Listener::start(
                port,
                Worker {
                    games: games.clone(),
                    changed: changed.clone(),
                    config: config.clone(),
                    rest,
                    origin: browser::configured(),
                },
            ) {
                Ok(listener) => *slot = Some(listener),
                Err(e) => ngine_core::trace::error("Chroma TLS", format_args!("port {port}: {e}")),
            }
        }
    }

    pub(super) fn available(&self) -> bool {
        self.https.is_some() || self.wss.is_some()
    }
}

struct Listener {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    #[cfg(test)]
    port: u16,
}

impl Listener {
    fn start(port: u16, worker: Worker) -> Result<Self> {
        let server = TcpListener::bind(("127.0.0.1", port))?;
        let port = server.local_addr()?.port();
        server.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let handle = thread::Builder::new()
            .name(format!("rgb-tls-{port}"))
            .spawn(move || {
                let mut active: Vec<JoinHandle<()>> = Vec::new();
                while !stopping.load(Ordering::Acquire) {
                    active.retain(|handle| !handle.is_finished());
                    match server.accept() {
                        Ok((socket, _)) if active.len() < LIMIT => {
                            let socket = Socket {
                                tcp: socket,
                                stopping: stopping.clone(),
                            };
                            let client = worker.clone();
                            if let Ok(handle) = thread::Builder::new()
                                .name("rgb-tls-client".into())
                                .spawn(move || {
                                    let _ = client.run(socket, port);
                                })
                            {
                                active.push(handle);
                            }
                        }
                        Ok(_) => thread::park_timeout(Duration::from_millis(5)),
                        Err(_) => thread::park_timeout(Duration::from_millis(15)),
                    }
                }
                for handle in active {
                    let _ = handle.join();
                }
            })?;
        Ok(Self {
            stop,
            worker: Some(handle),
            #[cfg(test)]
            port,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

#[derive(Clone)]
struct Worker {
    config: Arc<ServerConfig>,
    games: Arc<Mutex<GameSense>>,
    changed: Notify,
    origin: Option<String>,
    // One session registry across all HTTPS requests, including reconnects.
    rest: Option<Arc<Mutex<Chroma>>>,
}

/// Names that lead to this computer. `chromasdk.io` is 127.0.0.1 in public DNS.
fn named(host: &str) -> bool {
    ["localhost", trust::HOST]
        .iter()
        .any(|name| host.eq_ignore_ascii_case(name))
}

fn local(host: &str, port: u16) -> bool {
    host.rsplit_once(':').is_some_and(|(name, given)| {
        given == port.to_string() && (named(name) || name == "127.0.0.1")
    })
}

impl Worker {
    fn run(&self, mut socket: Socket, port: u16) -> Result<()> {
        // Winsock inherits FIONBIO from the listener. Only accept() is polled.
        socket.tcp.set_nonblocking(false)?;
        socket
            .tcp
            .set_read_timeout(Some(Duration::from_millis(250)))?;
        socket.tcp.set_write_timeout(Some(Duration::from_secs(1)))?;
        socket.tcp.set_nodelay(true)?;
        let mut tls = ServerConnection::new(self.config.clone())?;
        let start = Instant::now();
        while tls.is_handshaking() {
            ensure!(start.elapsed() < TIMEOUT_IO, "handshake timeout");
            tls.complete_io(&mut socket)?;
        }
        ensure!(tls.server_name().is_none_or(named), "unknown TLS host");
        let peer = game::identity::client(socket.tcp.peer_addr()?, port);
        let mut stream = StreamOwned::new(tls, socket);
        let result = if let Some(rest) = &self.rest {
            self.https(&mut stream, port, peer.as_ref(), rest)
        } else {
            self.websocket(&mut stream, port, peer.as_ref())
        };
        stream.conn.send_close_notify();
        let _ = stream.flush();
        result
    }

    fn send(
        &self,
        input: Input,
        action: Option<Report>,
        peer: Option<&game::identity::Process>,
    ) -> Result<()> {
        let tag = action.map(|tag| (tag, peer.is_some_and(|p| p.game_key() == input.game)));
        ingest(&self.games, input, TIMEOUT, tag)?;
        (self.changed)();
        Ok(())
    }

    fn websocket(
        &self,
        stream: &mut Tls,
        port: u16,
        peer: Option<&game::identity::Process>,
    ) -> Result<()> {
        let config = WebSocketConfig::default()
            .read_buffer_size(8192)
            .write_buffer_size(0)
            .max_message_size(Some(BODY_LIMIT as usize))
            .max_frame_size(Some(BODY_LIMIT as usize));
        let mut browser = false;
        #[allow(clippy::result_large_err)]
        let check = |req: &ws::Request, reply: ws::Response| {
            browser = req.headers().contains_key("origin");
            let host = req.headers().get("host").and_then(|v| v.to_str().ok());
            if !host.is_some_and(|h| local(h, port))
                || req.headers().get_all("host").iter().count() != 1
                || req.headers().get_all("origin").iter().count() > 1
                || req
                    .headers()
                    .get("origin")
                    .is_some_and(|v| !v.to_str().is_ok_and(|s| Some(s) == self.origin.as_deref()))
                || req.uri().to_string().trim_end_matches('/') != ROOT
            {
                let mut denied = ws::ErrorResponse::new(None);
                *denied.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
                Err(denied)
            } else {
                Ok(reply)
            }
        };
        let mut ws = tungstenite::accept_hdr_with_config(stream, check, Some(config))
            .map_err(|_| anyhow!("invalid WebSocket handshake"))?;
        let mut client = game::chroma::WebSocket::default();
        let publish = |mut input: Input, action| {
            if let Some(process) = peer {
                input.game = process.game_key();
            }
            self.send(input, action, peer)
        };
        // Always release the live lease, including on malformed or truncated frames.
        let result = (|| -> Result<()> {
            let mut waiting = false;
            loop {
                let message = match ws.read() {
                    Ok(msg) => msg,
                    Err(tungstenite::Error::Io(e))
                        if !waiting
                            && matches!(
                                e.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                            ) =>
                    {
                        ws.send(Message::Ping(Default::default()))?;
                        waiting = true;
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                };
                waiting = false;
                match message {
                    Message::Text(json) => {
                        let parsed = serde_json::from_str(&json)
                            .map_err(anyhow::Error::from)
                            .and_then(|mut body| {
                                let action = tagged_report(&mut body, !browser)?;
                                let (response, input) = client.request(&body, Instant::now())?;
                                Ok((response, input, action))
                            });
                        let response = match parsed {
                            Ok((response, input, action)) => {
                                if let Some(input) = input {
                                    publish(input, action)?;
                                }
                                response
                            }
                            Err(_) => json!({"result":87}),
                        };
                        ws.send(Message::text(response.to_string()))?;
                    }
                    Message::Close(_) => {
                        let _ = ws.flush();
                        return Ok(());
                    }
                    Message::Pong(_) | Message::Ping(_) => {
                        if let Some(input) = client.heartbeat() {
                            publish(input, None)?;
                        }
                        ws.flush()?;
                    }
                    _ => {
                        let _ = ws.close(None);
                        return Ok(());
                    }
                }
            }
        })();
        if let Some(stop) = client.close() {
            let _ = publish(stop, None);
        }
        result
    }
}
