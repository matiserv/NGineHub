//! Local LGS LED transport. Only the first server to create the name may
//! listen. No SDK files are installed and no existing service is contacted.
use super::{
    Input, Payload, Source,
    identity::{self, Process},
    logitech::{Decoder, INIT},
};
use anyhow::{Result, ensure};
use std::{
    cell::UnsafeCell,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, WAIT_FAILED,
            WAIT_OBJECT_0,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe,
                GetNamedPipeClientProcessId, GetNamedPipeClientSessionId, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE,
            },
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
    },
    core::HSTRING,
};

const CLIENTS: u32 = 8;
const HEADER: usize = 8;
const MAX_PACKET: usize = HEADER + 5120;
const BURST: usize = 64;
const HEARTBEAT: Duration = Duration::from_secs(1);
const REFRESH: Duration = Duration::from_secs(4);
const PARTIAL_TIMEOUT: Duration = Duration::from_secs(5);
static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
type Publish = dyn Fn(Input, Option<Process>);

pub struct Listener {
    stop: Arc<OwnedHandle>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: both this listener and the worker own a reference to the event.
        let _ = unsafe { SetEvent(raw(&self.stop)) };
        if let Some(worker) = self.worker.take()
            && worker.thread().id() != thread::current().id()
        {
            let _ = worker.join();
        }
    }
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn event() -> Result<OwnedHandle> {
    // SAFETY: the unnamed manual-reset event is owned by this handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None)?.0) })
}

fn our_session() -> Result<u32> {
    let mut id = 0;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut id)? };
    Ok(id)
}

pub fn start(publish: impl Fn(Input, Option<Process>) + Send + 'static) -> Result<Listener> {
    named(&session_path()?, publish)
}

/// The console-session endpoint used by Logitech LED SDK clients.
pub fn session_path() -> Result<String> {
    let session = unsafe { WTSGetActiveConsoleSessionId() };
    ensure!(
        session != u32::MAX && session == our_session()?,
        "no local console session"
    );
    Ok(format!(r"\\.\pipe\LGS_LED_SDK-{session:08x}"))
}

/// Bind synchronously, including all instances. A competing listener fails
/// before its worker starts. Drop outside any lock acquired by publish.
pub fn named(
    path: &str,
    publish: impl Fn(Input, Option<Process>) + Send + 'static,
) -> Result<Listener> {
    ensure!(
        path.starts_with(r"\\.\pipe\") && !path.contains('\0'),
        "invalid local pipe name"
    );
    let session = our_session()?;
    let name = HSTRING::from(path);
    let handles = (0..CLIENTS)
        .map(|i| Pipe::open(&name, i == 0))
        .collect::<Result<Vec<_>>>()?;
    let stop = Arc::new(event()?);
    let ending = stop.clone();
    let worker = thread::Builder::new()
        .name("lgs-led".into())
        .spawn(move || {
            let mut pipes: Vec<_> = handles.into_iter().map(Pipe::new).collect();
            let mut signals = vec![raw(&ending)];
            signals.extend(pipes.iter().map(|p| raw(&p.event)));
            loop {
                let mut wait = INFINITE;
                for pipe in &mut pipes {
                    match pipe.tick(session, &publish) {
                        Ok(delay) => wait = wait.min(delay),
                        Err(_) => {
                            pipe.disconnect(&publish);
                            wait = 0;
                        }
                    }
                }
                // Idle listeners sleep until a connect, read or shutdown. When
                // clients are active each gets the same bounded turn, even if
                // another client's lower-index event is always ready.
                // SAFETY: each handle lives until after this worker loop.
                let result = unsafe { WaitForMultipleObjects(&signals, false, wait) };
                if result == WAIT_OBJECT_0 || result == WAIT_FAILED {
                    break;
                }
            }
            for pipe in &mut pipes {
                pipe.disconnect(&publish);
            }
        })?;
    Ok(Listener {
        stop,
        worker: Some(worker),
    })
}

struct Pipe {
    handle: OwnedHandle,
    event: OwnedHandle,
    // One operation per pipe. Keep its addresses stable while Windows owns
    // the read buffer, including when a partial command times out.
    transfer: Box<UnsafeCell<Transfer>>,
    pending: bool,
    client: Option<Client>,
}

struct Transfer {
    operation: OVERLAPPED,
    packet: [u8; MAX_PACKET],
}

impl Pipe {
    fn open(name: &HSTRING, first: bool) -> Result<(OwnedHandle, OwnedHandle)> {
        let mut access = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        if first {
            access |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        // SAFETY: the name remains valid throughout the call.
        let raw = unsafe {
            CreateNamedPipeW(
                name,
                access,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
                CLIENTS,
                MAX_PACKET as u32,
                MAX_PACKET as u32,
                0,
                None,
            )
        };
        if raw.is_invalid() {
            return Err(io::Error::last_os_error().into());
        }
        Ok((unsafe { OwnedHandle::from_raw_handle(raw.0) }, event()?))
    }

    fn new((handle, event): (OwnedHandle, OwnedHandle)) -> Self {
        Self {
            handle,
            event,
            transfer: Box::new(UnsafeCell::new(Transfer {
                operation: OVERLAPPED::default(),
                packet: [0; MAX_PACKET],
            })),
            pending: false,
            client: None,
        }
    }

    /// Complete or issue one connect/read. No worker waits for a slow game.
    fn next(&mut self) -> Result<Option<usize>> {
        let pipe = raw(&self.handle);
        if !self.pending {
            let transfer = self.transfer.get_mut();
            transfer.operation = OVERLAPPED {
                hEvent: raw(&self.event),
                ..Default::default()
            };
            // SAFETY: no pending operation uses this memory. On ERROR_IO_PENDING
            // the next access is after completion or a synchronous cancellation.
            let result = unsafe {
                if let Some(client) = &self.client {
                    ReadFile(
                        pipe,
                        Some(&mut transfer.packet[client.filled..client.end]),
                        None,
                        Some(&mut transfer.operation),
                    )
                } else {
                    ConnectNamedPipe(pipe, Some(&mut transfer.operation))
                }
            };
            match result {
                Ok(()) if self.client.is_none() => return Ok(Some(0)),
                Ok(()) => {}
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                    self.pending = true;
                    return Ok(None);
                }
                Err(e)
                    if self.client.is_none() && e.code() == ERROR_PIPE_CONNECTED.to_hresult() =>
                {
                    return Ok(Some(0));
                }
                Err(e) => return Err(e.into()),
            }
        }
        // SAFETY: only query the outstanding operation, never its buffer.
        // This is the byte count for both immediate and pending reads.
        let mut n = 0;
        let result = unsafe {
            GetOverlappedResult(
                pipe,
                &raw const (*self.transfer.get()).operation,
                &mut n,
                false,
            )
        };
        self.pending = result
            .as_ref()
            .is_err_and(|e| e.code() == ERROR_IO_INCOMPLETE.to_hresult());
        if self.pending {
            return Ok(None);
        }
        result?;
        Ok(Some(n as usize))
    }

    fn tick(&mut self, session: u32, publish: &Publish) -> Result<u32> {
        let mut dirty = false;
        let mut commands = 0;
        for _ in 0..BURST * 2 {
            let Some(n) = self.next()? else { break };
            if let Some(client) = &mut self.client {
                ensure!(n != 0, "empty pipe read");
                if client.consume(&self.transfer.get_mut().packet, n, &mut dirty, publish)? {
                    commands += 1;
                    if commands == BURST {
                        break;
                    }
                }
            } else {
                self.client = Client::connect(raw(&self.handle), session);
                ensure!(self.client.is_some(), "unrecognized pipe client");
            }
        }
        let wait = match &mut self.client {
            Some(client) => client.update(dirty, publish, Instant::now())?,
            None => INFINITE,
        };
        Ok(if self.pending { wait } else { 0 })
    }

    fn cancel(&mut self) {
        if self.pending {
            let pipe = raw(&self.handle);
            // SAFETY: cancellation may race completion. Always wait for either
            // result before disconnecting, reusing, or dropping the transfer.
            unsafe {
                let operation = &raw const (*self.transfer.get()).operation;
                let _ = CancelIoEx(pipe, Some(operation));
                let _ = GetOverlappedResult(pipe, operation, &mut 0, true);
            }
            self.pending = false;
        }
    }

    fn disconnect(&mut self, publish: &Publish) {
        self.cancel();
        let _ = unsafe { DisconnectNamedPipe(raw(&self.handle)) };
        if let Some(mut client) = self.client.take() {
            client.stop(publish);
        }
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Client {
    process: Option<Process>,
    stream: u64,
    decoder: Decoder,
    game: Option<String>,
    heartbeat: Instant,
    refresh: Instant,
    animation: Instant,
    partial: Option<Instant>,
    filled: usize,
    end: usize,
}

impl Client {
    fn connect(pipe: HANDLE, session: u32) -> Option<Self> {
        let (mut client_session, mut pid) = (0, 0);
        // Both IDs come from the connected server handle, never the Init body.
        unsafe {
            GetNamedPipeClientSessionId(pipe, &mut client_session).ok()?;
            GetNamedPipeClientProcessId(pipe, &mut pid).ok()?;
        }
        if client_session != session || pid == 0 {
            return None;
        }
        Some(Self::new(identity::process(pid)))
    }

    fn new(process: Option<Process>) -> Self {
        let now = Instant::now();
        Self {
            process,
            stream: NEXT.fetch_add(1, Ordering::Relaxed),
            decoder: Decoder::default(),
            game: None,
            heartbeat: now,
            refresh: now,
            animation: now,
            partial: None,
            filled: 0,
            end: HEADER,
        }
    }

    fn send(&self, payload: Payload, publish: &Publish) {
        if let Some(game) = &self.game {
            publish(
                Input {
                    game: game.clone(),
                    source: Source::Lightsync,
                    stream: self.stream,
                    payload,
                },
                self.process.clone(),
            );
        }
    }

    fn stop(&mut self, publish: &Publish) {
        self.send(Payload::Stop, publish);
        self.game = None;
    }

    /// Each SDK command starts with inclusive size and command words. Windows
    /// writes may split either word or contain multiple complete commands.
    fn consume(
        &mut self,
        packet: &[u8; MAX_PACKET],
        n: usize,
        dirty: &mut bool,
        publish: &Publish,
    ) -> Result<bool> {
        if self.filled == 0 {
            self.partial = Some(Instant::now() + PARTIAL_TIMEOUT);
        }
        self.filled += n;
        if self.filled == HEADER {
            self.end = u32::from_le_bytes(packet[..4].try_into().unwrap()) as usize;
            ensure!(
                (HEADER..=MAX_PACKET).contains(&self.end),
                "invalid LGS packet length"
            );
        }
        if self.filled < self.end {
            return Ok(false);
        }
        let command = u32::from_le_bytes(packet[4..HEADER].try_into().unwrap());
        if let Ok(changed) = self.decoder.apply(command, &packet[HEADER..self.end]) {
            if command == INIT {
                if self.game.is_some() {
                    self.stop(publish);
                    self.stream = NEXT.fetch_add(1, Ordering::Relaxed);
                }
                *dirty = false;
            }
            *dirty |= changed;
        }
        self.filled = 0;
        self.end = HEADER;
        self.partial = None;
        Ok(true)
    }

    /// Publish once per burst after decoding every update in order. A static
    /// scene normally needs only heartbeats, but a full refresh also restores
    /// it after sleep or a missed router lease. No colors imply game actions.
    fn update(&mut self, dirty: bool, publish: &Publish, now: Instant) -> Result<u32> {
        let mut deadline = self.partial;
        if let Some(expires) = deadline {
            ensure!(now < expires, "incomplete LGS command timed out");
        }
        let frame = if dirty || (self.game.is_some() && now >= self.refresh) {
            Some(self.decoder.frame()?)
        } else if self.decoder.animating() && now >= self.animation {
            self.decoder.animate(now)
        } else {
            None
        };
        if let Some(frame) = frame {
            if self.game.is_none() {
                let declared = self
                    .decoder
                    .title()
                    .or_else(|| self.process.as_ref().map(|p| p.exe.as_str()));
                // LogiLedInit has no title. A client with no readable process
                // still owns its pipe, but cannot claim the foreground game.
                self.game = Some(declared.map_or_else(
                    || format!("@lgs.{:x}/lightsync", self.stream),
                    str::to_owned,
                ));
            }
            self.send(Payload::Frame(frame), publish);
            self.refresh = now + REFRESH;
            self.heartbeat = now + HEARTBEAT;
        } else if self.game.is_some() && now >= self.heartbeat {
            self.send(Payload::Heartbeat, publish);
            self.heartbeat = now + HEARTBEAT;
        }
        if self.game.is_some() {
            let when = self.heartbeat.min(self.refresh);
            deadline = Some(deadline.map_or(when, |d| d.min(when)));
        }
        if self.decoder.animating() {
            if now >= self.animation || dirty {
                self.animation = now + Duration::from_nanos(1_000_000_000 / 60);
            }
            deadline = Some(deadline.map_or(self.animation, |d| d.min(self.animation)));
        }
        Ok(deadline.map_or(INFINITE, |when| {
            when.saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(1_000_000) as u32
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rgb;
    use std::{fs::OpenOptions, io::Write, sync::mpsc};

    fn path() -> String {
        format!(
            r"\\.\pipe\NGine-test-led-{:016x}",
            getrandom::u64().unwrap()
        )
    }

    fn packet(cmd: u32, body: &[u8]) -> Vec<u8> {
        let mut bytes = ((HEADER + body.len()) as u32).to_le_bytes().to_vec();
        bytes.extend(cmd.to_le_bytes());
        bytes.extend(body);
        bytes
    }

    fn fill(rgb: [u32; 3]) -> Vec<u8> {
        packet(
            0x802,
            &rgb.into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn write_only_clients_do_not_share_state_and_reinit_ends_the_old_stream() {
        let path = path();
        let (tx, rx) = mpsc::channel();
        let _listener = named(&path, move |input, _| {
            if !matches!(input.payload, Payload::Heartbeat) {
                let _ = tx.send(input);
            }
        })
        .unwrap();
        let open = || OpenOptions::new().write(true).open(&path).unwrap();
        let (mut a, mut b) = (open(), open());
        let receive = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let init = |name: &str| {
            let body = name
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            packet(INIT, &body)
        };
        let mut bytes = init("first");
        bytes.extend(fill([100, 0, 0]));
        for byte in bytes {
            a.write_all(&[byte]).unwrap();
        }
        let red = receive();
        assert_eq!(red.game, "first");
        assert!(matches!(red.payload, Payload::Frame(f) if f.pixel(0,0) == Rgb(255,0,0)));
        b.write_all(&[init("other"), fill([0, 0, 100])].concat())
            .unwrap();
        let blue = receive();
        assert_ne!(red.stream, blue.stream);
        assert_eq!(blue.game, "other");
        assert!(matches!(blue.payload, Payload::Frame(f) if f.pixel(0,0) == Rgb(0,0,255)));
        a.write_all(&[init("reopened"), fill([0, 100, 0])].concat())
            .unwrap();
        let stop = receive();
        assert_eq!(stop.stream, red.stream);
        assert!(matches!(stop.payload, Payload::Stop));
        let green = receive();
        assert_ne!(green.stream, red.stream);
        assert_eq!(green.game, "reopened");
        assert!(matches!(green.payload, Payload::Frame(f) if f.pixel(0,0) == Rgb(0,255,0)));
        drop(b);
        let stop = receive();
        assert_eq!(stop.stream, blue.stream);
        assert!(matches!(stop.payload, Payload::Stop));
    }

    #[test]
    fn anonymous_init_publishes_colors_in_isolated_streams() {
        let (tx, rx) = mpsc::channel();
        let publish = move |input: Input, process: Option<Process>| {
            assert!(process.is_none());
            tx.send(input).unwrap();
        };
        let mut clients = [Client::new(None), Client::new(None)];
        for client in &mut clients {
            client.decoder.apply(INIT, &[]).unwrap();
            client
                .decoder
                .apply(0x802, &fill([0, 100, 0])[HEADER..])
                .unwrap();
            client.update(true, &publish, Instant::now()).unwrap();
        }
        let first = rx.try_recv().unwrap();
        let second = rx.try_recv().unwrap();
        assert_ne!(first.game, second.game);
        assert!(matches!(first.payload, Payload::Frame(f) if f.pixel(0,0) == Rgb(0,255,0)));
        clients[0].stop(&publish);
        let end = rx.try_recv().unwrap();
        assert_eq!(end.game, first.game);
        assert!(matches!(end.payload, Payload::Stop));
    }

    #[test]
    fn idle_client_can_wait_but_partial_commands_expire_and_static_frames_recover() {
        let mut client = Client::new(None);
        let (tx, rx) = mpsc::channel();
        let publish = move |input: Input, _: Option<Process>| tx.send(input.payload).unwrap();
        let now = Instant::now();
        assert_eq!(client.update(false, &publish, now).unwrap(), INFINITE);
        client.game = Some("race".to_owned());
        client
            .decoder
            .apply(0x802, &fill([0, 100, 0])[HEADER..])
            .unwrap();
        client.update(true, &publish, now).unwrap();
        assert!(matches!(rx.try_recv().unwrap(), Payload::Frame(_)));
        client.update(false, &publish, now + HEARTBEAT).unwrap();
        assert!(matches!(rx.try_recv().unwrap(), Payload::Heartbeat));
        client
            .update(false, &publish, now + Duration::from_secs(60))
            .unwrap();
        assert!(
            matches!(rx.try_recv().unwrap(), Payload::Frame(f) if f.pixel(0,0) == Rgb(0,255,0))
        );
        let mut dirty = false;
        assert!(
            !client
                .consume(&[0; MAX_PACKET], 2, &mut dirty, &publish)
                .unwrap()
        );
        assert!(
            client
                .update(false, &publish, Instant::now() + PARTIAL_TIMEOUT)
                .is_err()
        );
    }

    #[test]
    fn timed_effect_restores_the_static_frame_without_more_writes() {
        let path = path();
        let (tx, rx) = mpsc::channel();
        let _listener = named(&path, move |input, _| {
            if let Payload::Frame(frame) = input.payload {
                let _ = tx.send(frame.pixel(0, 0));
            }
        })
        .unwrap();
        let mut file = OpenOptions::new().write(true).open(&path).unwrap();
        let flash = [100u32, 0, 0, 300, 5000]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut bytes = fill([0, 100, 0]);
        bytes.extend(packet(0x4e47_0001, &flash));
        file.write_all(&bytes).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        let read = || {
            rx.recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap()
        };
        assert_eq!(read(), Rgb(255, 0, 0));
        while read() != Rgb(0, 255, 0) {}
    }

    #[test]
    fn real_local_pipe_combines_key_updates_and_keeps_static_lighting_alive() {
        let path = path();
        let (tx, rx) = mpsc::channel();
        let listener = named(&path, move |input, owner| {
            let _ = tx.send((input, owner));
        })
        .unwrap();
        assert!(named(&path, |_, _| {}).is_err());
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let init = "C:\\Games\\Racer.exe\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let mut data = packet(0x801, &init);
        data.extend(fill([100, 0, 0]));
        data.extend(fill([0, 100, 0]));
        file.write_all(&data[..3]).unwrap();
        file.write_all(&data[3..]).unwrap();
        let receive = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let (first, owner) = receive();
        assert_eq!(owner, identity::process(std::process::id()));
        assert!(owner.is_some());
        assert_eq!(first.source, Source::Lightsync);
        assert_eq!(first.game, "Racer.exe");
        assert_ne!(first.stream >> 63, 0);
        assert!(matches!(first.payload, Payload::Frame(f) if f.pixel(0,0) == Rgb(0,255,0)));
        let (beat, _) = receive();
        assert_eq!(beat.stream, first.stream);
        assert!(matches!(beat.payload, Payload::Heartbeat));
        drop(file);
        let (stop, _) = receive();
        assert_eq!(stop.stream, first.stream);
        assert!(matches!(stop.payload, Payload::Stop));

        let mut next = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        next.write_all(&fill([0, 0, 100])).unwrap();
        let (second, _) = receive();
        assert_ne!(second.stream, first.stream);
        assert_eq!(second.game, owner.unwrap().exe);
        next.write_all(&[0x0c, 0]).unwrap();
        drop(listener);
        let (stop, _) = receive();
        assert_eq!(stop.stream, second.stream);
        assert!(matches!(stop.payload, Payload::Stop));
        drop(next);
        let _again = named(&path, |_, _| {}).unwrap();
    }

    #[test]
    fn a_bad_length_or_a_partial_packet_cannot_block_other_clients() {
        let path = path();
        let (tx, rx) = mpsc::channel();
        let _listener = named(&path, move |input, _| {
            let _ = tx.send(input);
        })
        .unwrap();
        let open = || OpenOptions::new().read(true).write(true).open(&path);
        let mut clients: Vec<_> = (0..CLIENTS).map(|_| open().unwrap()).collect();
        assert!(open().is_err());
        clients[0].write_all(&[0xff; HEADER]).unwrap();
        clients[1].write_all(&[0x0c, 0]).unwrap();
        clients[2].write_all(&fill([100, 0, 0])).unwrap();
        let input = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(input.payload, Payload::Frame(f) if f.pixel(0,0) == Rgb(255,0,0)));
    }
}
