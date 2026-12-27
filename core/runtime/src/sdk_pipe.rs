// SPDX-License-Identifier: MIT
// Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

//! Wspólny transport lokalnych SDK. Jedno żądanie JSON, odpowiedź i pusta
//! linia potwierdzenia. W spoczynku wątek śpi na blokującym accept().
use interprocess::ConnectWaitMode;
use interprocess::os::windows::named_pipe::{
    DuplexPipeStream, PipeListener, PipeListenerOptions, pipe_mode::Bytes,
};
use serde::{Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::ERROR_NO_DATA;

const TIMEOUT: Duration = Duration::from_secs(2);
const TRANSFER: Duration = Duration::from_millis(300);
type Pipe = DuplexPipeStream<Bytes>;

fn prepare(pipe: &Pipe) -> io::Result<()> {
    if pipe.client_session_id()? != pipe.server_session_id()? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    pipe.set_nonblocking(true)
}

fn receive(pipe: &mut Pipe, limit: usize, timeout: Duration) -> io::Result<Vec<u8>> {
    let end = Instant::now() + timeout;
    let mut bytes = vec![0; limit + 1];
    let mut used = 0;
    while Instant::now() < end {
        match pipe.read(&mut bytes[used..]) {
            // Windows może zgłosić pusty odczyt, gdy na razie brak danych.
            Ok(0) => std::thread::sleep(Duration::from_millis(1)),
            Ok(n) => {
                if let Some(at) = bytes[used..used + n].iter().position(|&b| b == b'\n') {
                    bytes.truncate(used + at);
                    return Ok(bytes);
                }
                used += n;
                if used > limit {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    || e.raw_os_error() == Some(ERROR_NO_DATA.0 as i32) =>
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

fn send(pipe: &mut Pipe, data: &impl Serialize, limit: usize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(data)?;
    if bytes.len() > limit {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    bytes.push(b'\n');
    let result = pipe.write_all(&bytes);
    // Oczekiwanie na potwierdzenie ma własny limit czasu. Nie zostawiamy
    // dodatkowych wątków czekających na opróżnienie bufora Windows.
    pipe.assume_flushed();
    result
}

pub(crate) fn exchange<R: DeserializeOwned>(
    path: &str,
    request: &impl Serialize,
    limit: usize,
) -> io::Result<R> {
    let end = Instant::now() + TIMEOUT;
    let mut pipe = Pipe::connect_by_path_with_wait_mode(path, ConnectWaitMode::Timeout(TIMEOUT))?;
    prepare(&pipe)?;
    send(&mut pipe, request, limit)?;
    let bytes = receive(
        &mut pipe,
        limit,
        end.saturating_duration_since(Instant::now()),
    )?;
    let _ = pipe.write_all(b"\n");
    pipe.assume_flushed();
    Ok(serde_json::from_slice(&bytes)?)
}

pub(crate) struct Endpoint {
    listener: PipeListener<Bytes, Bytes>,
    limit: usize,
}

impl Endpoint {
    pub(crate) fn bind(path: &str, limit: usize) -> io::Result<Self> {
        // Domyślne 512 bajtów nie mieści całej ramki OLED.
        let capacity = (limit + 1) as u32;
        let listener = PipeListenerOptions::new()
            .path(path)
            .accept_remote(false)
            .input_buffer_size_hint(capacity)
            .output_buffer_size_hint(capacity)
            .create_duplex::<Bytes>()?;
        Ok(Self { listener, limit })
    }

    fn session<R: Serialize>(
        &self,
        mut pipe: Pipe,
        dispatch: &mut impl FnMut(&[u8]) -> R,
        oversized: &R,
    ) -> io::Result<()> {
        prepare(&pipe)?;
        match receive(&mut pipe, self.limit, TRANSFER) {
            Ok(line) => send(&mut pipe, &dispatch(&line), self.limit)?,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                send(&mut pipe, oversized, self.limit)?
            }
            Err(e) => return Err(e),
        }
        let _ = receive(&mut pipe, 1, TRANSFER);
        Ok(())
    }

    /// Odrzucenie pojedynczego żądania nie kończy nasłuchu.
    pub(crate) fn accept<R: Serialize>(
        &self,
        mut dispatch: impl FnMut(&[u8]) -> R,
        oversized: &R,
    ) -> io::Result<()> {
        let pipe = self.listener.accept()?;
        let _ = self.session(pipe, &mut dispatch, oversized);
        Ok(())
    }
}

/// Wersja z własnym wątkiem dla silników, które mogą oddać serwer
/// w trakcie pracy. Wyłączenie nie czeka na odczyt klienta.
pub(crate) struct Background {
    path: String,
    shutdown: mpsc::Sender<Option<Pipe>>,
}

impl Background {
    pub(crate) fn start<R: Serialize + Send + 'static>(
        path: String,
        limit: usize,
        mut dispatch: impl FnMut(&[u8]) -> R + Send + 'static,
        oversized: R,
    ) -> io::Result<Self> {
        let endpoint = Endpoint::bind(&path, limit)?;
        let (shutdown, stop) = mpsc::channel();
        std::thread::Builder::new()
            .name("ngine-sdk".into())
            .spawn(move || {
                let running = || matches!(stop.try_recv(), Err(TryRecvError::Empty));
                while running() {
                    let Ok(pipe) = endpoint.listener.accept() else {
                        break;
                    };
                    if !running() {
                        break;
                    }
                    let _ = endpoint.session(pipe, &mut dispatch, &oversized);
                }
            })?;
        Ok(Self { path, shutdown })
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        // Połączenie budzi accept(). Uchwyt pozostaje żywy w kanale,
        // aż wątek odbierze polecenie zamknięcia.
        let wake = Pipe::connect_by_path_with_wait_mode(
            self.path.as_str(),
            ConnectWaitMode::Timeout(Duration::from_millis(1)),
        )
        .ok();
        let _ = self.shutdown.send(wake);
    }
}
