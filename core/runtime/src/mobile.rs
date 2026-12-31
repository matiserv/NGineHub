//! Opt-in HTTPS for the standalone NgineApp. Only the Hub starts a
//! listener. This never enables, proxies or authenticates to HTTP v1.
mod endpoint;
mod identity;
pub mod model;
mod pairing;
mod requests;
mod transfer;
pub use transfer::encode;
#[cfg(test)]
mod tests;

pub use identity::{configure, configured};
pub use pairing::{Access, Invite, Pending, Phone, qr};
pub use requests::{Action, Call, Request};

use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io,
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub const PORT: u16 = 47326;
const MAX_CONNECTIONS: usize = 12;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

fn allowed(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip == Ipv4Addr::LOCALHOST
}

/// The user chooses one interface. Rebinding after a DHCP change is explicit.
pub fn addresses() -> Vec<Ipv4Addr> {
    let mut list = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|nic| nic.is_oper_up())
        .filter_map(|nic| match nic.ip() {
            IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        })
        .collect::<Vec<_>>();
    list.sort_unstable();
    list.dedup();
    list
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(&mut result, "{b:02x}").unwrap();
    }
    result
}

pub struct Server {
    address: SocketAddrV4,
    fingerprint: String,
    service: Arc<Service>,
    worker: Option<JoinHandle<()>>,
    _owner: File,
}

/// Access changes actively terminate existing streams and invalidate a queued
/// request, even if an identical policy is subsequently restored.
struct Lease {
    socket: TcpStream,
    live: AtomicBool,
    phone_id: std::sync::OnceLock<String>,
}

impl Lease {
    fn cancel(&self) {
        self.live.store(false, Ordering::Release);
        let _ = self.socket.shutdown(Shutdown::Both);
    }
    fn active(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
}

struct Session {
    pairing: pairing::Registry,
    receipts: requests::Receipts,
    uploads: transfer::Uploads,
    grants: std::collections::HashMap<String, Arc<Mutex<std::time::Instant>>>,
    history: std::collections::HashMap<String, Arc<Mutex<transfer::History>>>,
    connections: Vec<Weak<Lease>>,
}

impl Session {
    fn invalidate(&mut self, phone_id: &str) {
        for lease in self.connections.iter().filter_map(Weak::upgrade) {
            if lease.phone_id.get().is_some_and(|id| id == phone_id) {
                lease.cancel()
            }
        }
        self.receipts.forget(phone_id);
        self.uploads.clear(phone_id);
        self.history.remove(phone_id);
        self.grants.remove(phone_id);
    }
}

struct Service {
    tx: async_channel::Sender<Request>,
    state: Mutex<Session>,
    running: AtomicBool,
}

impl Service {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.state.lock().unwrap()
    }
    fn accept(
        self: &Arc<Self>,
        socket: TcpStream,
        tls: Arc<rustls::ServerConfig>,
    ) -> io::Result<()> {
        // On Winsock the accepted socket inherits FIONBIO from the listener.
        // A worker drives blocking TLS with bounded read/write deadlines.
        socket.set_nonblocking(false)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(6)))?;
        socket.set_write_timeout(Some(Duration::from_secs(8)))?;
        let lease = Arc::new(Lease {
            socket: socket.try_clone()?,
            live: AtomicBool::new(true),
            phone_id: Default::default(),
        });
        {
            let mut session = self.lock();
            session.connections.retain(|entry| entry.strong_count() > 0);
            if !self.running.load(Ordering::Acquire) || session.connections.len() >= MAX_CONNECTIONS
            {
                return Ok(());
            }
            session.connections.push(Arc::downgrade(&lease));
        }
        let service = self.clone();
        thread::Builder::new()
            .name("mobile-https".into())
            .spawn(move || {
                let _ = endpoint::serve(socket, tls, &service, &lease);
                lease.cancel();
            })?;
        Ok(())
    }
}

impl Server {
    pub fn start(ip: Ipv4Addr, tx: async_channel::Sender<Request>) -> io::Result<Self> {
        Self::open(SocketAddrV4::new(ip, PORT), tx, &identity::directory()?)
    }

    fn open(
        address: SocketAddrV4,
        tx: async_channel::Sender<Request>,
        dir: &Path,
    ) -> io::Result<Self> {
        if !allowed(*address.ip()) || tx.capacity().is_none() {
            return Err(invalid());
        }
        fs::create_dir_all(dir)?;
        let owner = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("server.lock"))?;
        owner.try_lock()?;
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let address = SocketAddrV4::new(*address.ip(), listener.local_addr()?.port());
        let identity = identity::Identity::open(dir)?;
        let service = Arc::new(Service {
            tx,
            state: Mutex::new(Session {
                pairing: pairing::Registry::open(dir, &identity.fingerprint)?,
                receipts: Default::default(),
                uploads: Default::default(),
                grants: Default::default(),
                history: Default::default(),
                connections: Vec::new(),
            }),
            running: AtomicBool::new(true),
        });
        let task = service.clone();
        let worker = thread::Builder::new()
            .name("mobile-listener".into())
            .spawn(move || {
                let mut last_clean = std::time::Instant::now();
                while task.running.load(Ordering::Acquire) {
                    if last_clean.elapsed() >= Duration::from_secs(10) {
                        task.lock().uploads.expire();
                        last_clean = std::time::Instant::now();
                    }
                    match listener.accept() {
                        Ok((socket, std::net::SocketAddr::V4(peer))) if allowed(*peer.ip()) => {
                            let _ = task.accept(socket, identity.config.clone());
                        }
                        Ok(_) => {}
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::park_timeout(Duration::from_millis(32))
                        }
                        Err(_) => thread::park_timeout(Duration::from_millis(150)),
                    }
                }
            })?;
        Ok(Self {
            address,
            fingerprint: identity.fingerprint,
            service,
            worker: Some(worker),
            _owner: owner,
        })
    }
    pub fn address(&self) -> SocketAddrV4 {
        self.address
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.service.running.store(false, Ordering::Release);
        self.service.lock().grants.clear();
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
        let mut state = self.service.lock();
        for lease in state
            .connections
            .drain(..)
            .filter_map(|entry| entry.upgrade())
        {
            lease.cancel()
        }
        state.pairing.cancel();
    }
}
