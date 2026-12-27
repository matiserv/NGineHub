//! Jednorazowe połączenia diagnostyczne. Jeden termin obejmuje również
//! czekanie na wolny potok i wielokrotne częściowe odczyty lub zapisy.
use super::*;
use interprocess::ConnectWaitMode;
use std::time::{Duration, Instant};

#[cfg(windows)]
fn connect(name: &str, wait: ConnectWaitMode) -> io::Result<Stream> {
    use interprocess::os::windows::named_pipe::{DuplexPipeStream, pipe_mode::Bytes};
    use std::os::windows::io::OwnedHandle;
    // W interprocess 2.4 lokalne gniazdo Windows nie przekazuje wait_mode.
    let path = format!(r"\\.\pipe\{name}");
    let pipe = DuplexPipeStream::<Bytes>::connect_by_path_with_wait_mode(path.as_str(), wait)?;
    let handle: OwnedHandle = pipe.try_into().map_err(|_| io::ErrorKind::InvalidInput)?;
    let stream = Stream::NamedPipe(handle.try_into().map_err(|_| io::ErrorKind::InvalidInput)?);
    let Stream::NamedPipe(pipe) = &stream;
    // Odbiorca tylko czyta. Po konwersji z uchwytu biblioteka zakłada zapis.
    pipe.inner().assume_flushed();
    Ok(stream)
}

#[cfg(unix)]
fn connect(name: &str, wait: ConnectWaitMode) -> io::Result<Stream> {
    interprocess::local_socket::ConnectOptions::new()
        .name(name.to_ns_name::<GenericNamespaced>()?)
        .wait_mode(wait)
        .connect_sync()
}

// W potoku bajtowym w trybie PIPE_NOWAIT pusty odczyt może oznaczać
// zarówno brak danych w tej chwili, jak i rozłączenie.
#[cfg(windows)]
fn available(stream: &Stream) -> io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};
    let Stream::NamedPipe(pipe) = stream;
    let mut count = 0;
    // SAFETY: uchwyt jest pożyczony, wskaźnik prowadzi do lokalnego u32.
    unsafe {
        PeekNamedPipe(
            HANDLE(pipe.inner().as_raw_handle()),
            None,
            0,
            None,
            Some(&mut count),
            None,
        )
    }
    .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))?;
    Ok(count)
}

fn retry<T>(end: Instant, mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 0;
    while Instant::now() < end {
        match attempt() {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            #[cfg(windows)]
            Err(e) if e.raw_os_error() == Some(232) => {} // ERROR_NO_DATA w PIPE_NOWAIT
            result => return result,
        }
        tries += 1;
        if tries < 64 {
            std::thread::yield_now();
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

pub(crate) fn request_until<T: DeserializeOwned>(name: &str, end: Instant) -> io::Result<T> {
    struct TimedReader(Stream, Instant);
    impl Read for TimedReader {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            retry(self.1, || {
                #[cfg(windows)]
                if available(&self.0)? == 0 {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                (&self.0).read(data)
            })
        }
    }

    let remaining = end
        .checked_duration_since(Instant::now())
        .ok_or(io::ErrorKind::TimedOut)?;
    let stream =
        connect(name, ConnectWaitMode::Timeout(remaining)).map_err(|e| match e.kind() {
            io::ErrorKind::ConnectionRefused => io::Error::from(io::ErrorKind::NotFound),
            _ => e,
        })?;
    if !access::is_ours(&stream) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    stream.set_nonblocking(true)?;
    let mut reader = BufReader::with_capacity(64 << 10, TimedReader(stream, end));
    let line = read_line(&mut reader)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    drop(reader);
    Ok(serde_json::from_slice(&line)?)
}

#[cfg(test)]
impl Server {
    pub(crate) fn accept_until(&self, end: Instant) -> io::Result<(Sender, Receiver)> {
        self.0
            .set_nonblocking(interprocess::local_socket::ListenerNonblockingMode::Accept)?;
        retry(end, || self.accept())
    }
}

impl Sender {
    /// Tylko dla jednorazowej odpowiedzi zakodowanej przez encode().
    pub(crate) fn reply_until(self, mut line: &[u8], end: Instant) -> io::Result<()> {
        self.0.set_nonblocking(true)?;
        let result = (|| {
            while !line.is_empty() {
                // PIPE_NOWAIT może zapisać 0 przy próbie większej od pojemności
                // potoku interprocess, nawet gdy ten jest całkiem pusty.
                #[cfg(windows)]
                let chunk = &line[..line.len().min(512)];
                #[cfg(unix)]
                let chunk = line;
                let sent = retry(end, || match (&*self.0).write(chunk) {
                    Ok(0) => Err(io::ErrorKind::WouldBlock.into()),
                    n => n,
                })?;
                line = &line[sent..];
            }
            #[cfg(windows)]
            {
                // Przed rozłączeniem pozwól odbiorcy doczytać końcówkę.
                // Zamknięcie końca czytającego potwierdza odbiór także w v0.4.0.
                retry(end, || match available(&self.0) {
                    Ok(0) => Err(io::ErrorKind::WouldBlock.into()),
                    Err(e) if matches!(e.raw_os_error(), Some(109 | 232 | 233)) => Ok(()),
                    Err(e) => Err(e),
                    Ok(_) => Err(io::ErrorKind::InvalidData.into()),
                })?;
            }
            Ok(())
        })();
        #[cfg(windows)]
        {
            // Także po błędzie. Nie zostawiamy wątku FlushFileBuffers
            // czekającego bezterminowo na klienta, który nie chce czytać.
            let Stream::NamedPipe(pipe) = &*self.0;
            pipe.inner().assume_flushed();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn stalled_clients_and_servers_release_their_connections() {
        const TRIALS: usize = 20;
        const CHILD: &str = "NGINE_TEST_STALLED_PEER";
        let long = || Instant::now() + Duration::from_secs(8);
        if let Ok(name) = std::env::var(CHILD) {
            let hung: Vec<_> = (0..TRIALS).map(|_| connect_to(&name).unwrap()).collect();
            // Unix może postawić wszystkie połączenia w kolejce od razu.
            // Poczekaj na zamknięcie ostatniego zapisu przed próbą odczytów.
            assert_eq!(request_until::<u8>(&name, long()).unwrap(), 7);
            for _ in 0..TRIALS {
                assert_eq!(
                    request_until::<u8>(&name, Instant::now() + Duration::from_millis(120))
                        .unwrap_err()
                        .kind(),
                    io::ErrorKind::TimedOut
                );
            }
            assert_eq!(request_until::<u8>(&name, long()).unwrap(), 17);
            drop(hung);
            return;
        }
        let name = format!("ngine-deadline-{}", std::process::id());
        let server = Server::bind_to(&name).unwrap();
        let short = || Instant::now() + Duration::from_millis(60);
        let line = vec![b'x'; MAX_LINE];
        let worker = thread::spawn(move || {
            for _ in 0..TRIALS {
                let (sender, _rx) = server.accept().unwrap();
                assert_eq!(
                    sender.reply_until(&line, short()).unwrap_err().kind(),
                    io::ErrorKind::TimedOut
                );
            }
            {
                let (sender, _rx) = server.accept().unwrap();
                sender.reply_until(b"7\n", long()).unwrap();
            }
            for _ in 0..TRIALS {
                let (_, mut receiver) = server.accept().unwrap();
                // Timeout musi zamknąć połączenie po stronie klienta.
                assert!(receiver.recv::<u8>().unwrap().is_none());
            }
            let (sender, _rx) = server.accept().unwrap();
            sender.reply_until(b"17\n", long()).unwrap();
        });
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ipc::deadline::tests::stalled_clients_and_servers_release_their_connections",
            ])
            .env(CHILD, &name)
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{result:?}"
        );
        worker.join().unwrap();
    }

    #[test]
    fn rejected_oversize_write_leaves_the_pipe_at_the_next_boundary() {
        let name = format!("ngine-limit-{}", std::process::id());
        let server = Server::bind_to(&name).unwrap();
        let worker = thread::spawn(move || {
            let (mut sender, _) = server.accept().unwrap();
            for size in [MAX_LINE + 1, MAX_LINE - 1, MAX_LINE] {
                // cudzysłowy i znak końca wiersza w JSON zajmują łącznie 4 B
                let message = format!("{}\n", "x".repeat(size - 4));
                assert_eq!(sender.send(&message).is_ok(), size <= MAX_LINE);
            }
        });
        let (_, mut receiver) = connect_to(&name).unwrap();
        for size in [MAX_LINE - 1, MAX_LINE] {
            let value = receiver.recv::<String>().unwrap().unwrap();
            assert_eq!(value.len(), size - 3);
            assert!(value.ends_with('\n'));
        }
        worker.join().unwrap();
    }
}
