// SPDX-License-Identifier: MIT
// Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

//! Publiczny protokół ChatMix v1. Współpracuje z aktywnym dostawcą Audio.
//! Nie udostępnia profilu, danych aplikacji ani poleceń sterowania urządzeniami.
use serde::{Deserialize, Serialize};

pub const VERSION: u8 = 1;
pub const MAX_LINE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Get {},
    Set { balance: i16 },
    Step { delta: i16 },
    Center {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Slider,
    Dial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub audio_enabled: bool,
    pub source: Source,
    /// -100 = Gra, +100 = Czat. Po wyłączeniu Audio pokazujemy zapisany suwak.
    pub balance: i16,
    /// Mnożniki w procentach, przed korekcją, wyciszeniem i limitem tłumienia.
    pub game: u8,
    pub chat: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    InvalidRequest,
    OutOfRange,
    LineTooLong,
    AudioDisabled,
    HardwareDial,
    Unavailable,
    Timeout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub version: u8,
    pub ok: bool,
    pub state: Option<State>,
    pub error: Option<Error>,
}

impl Reply {
    pub fn success(state: State) -> Self {
        Self {
            version: VERSION,
            ok: true,
            state: Some(state),
            error: None,
        }
    }

    pub fn fail(error: Error, state: Option<State>) -> Self {
        Self {
            version: VERSION,
            ok: false,
            state,
            error: Some(error),
        }
    }
}

impl Request {
    pub fn parse(line: &[u8]) -> Result<Self, Error> {
        if line.len() > MAX_LINE {
            return Err(Error::LineTooLong);
        }
        serde_json::from_slice(line).map_err(|_| Error::InvalidRequest)
    }

    /// Dostawca wywołuje tę funkcję we własnej kolejce zdarzeń, z aktualnym
    /// stanem. Dwa enkodery zwiększające balans nie gubią w ten sposób kroków.
    pub fn target(self, state: State) -> Result<Option<i16>, Error> {
        let next = match self {
            Self::Get {} => return Ok(None),
            Self::Set { balance } if (-100..=100).contains(&balance) => balance,
            Self::Step { delta } if (-200..=200).contains(&delta) => {
                state.balance.saturating_add(delta).clamp(-100, 100)
            }
            Self::Center {} => 0,
            _ => return Err(Error::OutOfRange),
        };
        if !state.audio_enabled {
            return Err(Error::AudioDisabled);
        }
        if state.source == Source::Dial {
            return Err(Error::HardwareDial);
        }
        Ok((next != state.balance).then_some(next))
    }
}

#[cfg(windows)]
pub use pipe::{call, serve};

#[cfg(windows)]
mod pipe {
    use super::*;
    use interprocess::ConnectWaitMode;
    use interprocess::os::windows::named_pipe::{
        DuplexPipeStream, PipeListenerOptions, pipe_mode::Bytes,
    };
    use std::io::{self, Read, Write};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::ERROR_NO_DATA;

    const PATH: &str = r"\\.\pipe\nginehub-chatmix-v1";
    const TIMEOUT: Duration = Duration::from_secs(2);
    const TRANSFER: Duration = Duration::from_millis(300);
    type Pipe = DuplexPipeStream<Bytes>;

    fn prepare(pipe: &Pipe) -> io::Result<()> {
        if pipe.client_session_id()? != pipe.server_session_id()? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        pipe.set_nonblocking(true)
    }

    // Potoki Windows nie obsługują set_recv_timeout. Czekamy tylko podczas
    // wymiany danych. W spoczynku jedyny wątek śpi na blokującym accept().
    fn receive(pipe: &mut Pipe, timeout: Duration) -> io::Result<Vec<u8>> {
        let end = Instant::now() + timeout;
        let mut bytes = [0; MAX_LINE + 1];
        let mut used = 0;
        while Instant::now() < end {
            match pipe.read(&mut bytes[used..]) {
                // Na Windows 232 (chwilowo brak danych) bywa tłumaczone
                // przez interprocess na pusty odczyt, jak przy końcu pliku.
                Ok(0) => std::thread::sleep(Duration::from_millis(1)),
                Ok(n) => {
                    used += n;
                    if let Some(at) = bytes[..used].iter().position(|&b| b == b'\n') {
                        return Ok(bytes[..at].to_vec());
                    }
                    if used > MAX_LINE {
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

    fn send(pipe: &mut Pipe, data: &impl Serialize) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(data)?;
        bytes.push(b'\n');
        let result = pipe.write_all(&bytes);
        // Sami czekamy na odpowiedź lub koniec sesji z limitem czasu.
        // Nie zostawiamy dodatkowego wątku czekającego na opróżnienie bufora.
        pipe.assume_flushed();
        result
    }

    fn exchange(path: &str, request: Request) -> io::Result<Reply> {
        let mut pipe =
            Pipe::connect_by_path_with_wait_mode(path, ConnectWaitMode::Timeout(TIMEOUT))?;
        prepare(&pipe)?;
        send(&mut pipe, &request)?;
        let reply: Reply = serde_json::from_slice(&receive(&mut pipe, TIMEOUT)?)?;
        // Pusta linia zamyka transakcję bez czekania na upływ limitu.
        let _ = pipe.write_all(b"\n");
        pipe.assume_flushed();
        if reply.version != VERSION {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(reply)
    }

    /// Jeden rozkaz i jedna odpowiedź. Brak automatycznej powtórki po błędzie,
    /// bo kolejny krok mógłby przesunąć balans dwukrotnie.
    pub fn call(request: Request) -> Reply {
        match exchange(PATH, request) {
            Ok(reply) => reply,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                Reply::fail(Error::Timeout, None)
            }
            Err(_) => Reply::fail(Error::Unavailable, None),
        }
    }

    fn session(mut pipe: Pipe, dispatch: &mut impl FnMut(Request) -> Reply) -> io::Result<()> {
        prepare(&pipe)?;
        let reply = match receive(&mut pipe, TRANSFER) {
            Ok(line) => match Request::parse(&line) {
                Ok(request) => dispatch(request),
                Err(error) => Reply::fail(error, None),
            },
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                Reply::fail(Error::LineTooLong, None)
            }
            Err(e) => return Err(e),
        };
        send(&mut pipe, &reply)?;
        // Krótkie potwierdzenie lub upływ czasu kończy sesję.
        let _ = receive(&mut pipe, TRANSFER);
        Ok(())
    }

    /// Wywołaj na wątku dostawcy IPC, poza wątkiem audio. Jeden klient
    /// naraz, bez tworzenia wątków i kolejek na każde połączenie.
    pub fn serve(mut dispatch: impl FnMut(Request) -> Reply) -> io::Result<()> {
        let listener = PipeListenerOptions::new()
            .path(PATH)
            .accept_remote(false)
            .create_duplex::<Bytes>()?;
        loop {
            let pipe = listener.accept()?;
            let _ = session(pipe, &mut dispatch);
        }
    }

    #[test]
    fn isolated_pipe_handles_consecutive_commands_and_closes_after_each() {
        let path = format!(r"\\.\pipe\nginehub-test-chatmix-{}", std::process::id());
        let listener = PipeListenerOptions::new()
            .path(path.as_str())
            .create_duplex::<Bytes>()
            .unwrap();
        let commands = [
            Request::Get {},
            Request::Step { delta: -5 },
            Request::Center {},
        ];
        let worker = std::thread::spawn(move || {
            for expected in commands {
                session(listener.accept().unwrap(), &mut |request| {
                    assert_eq!(request, expected);
                    Reply::fail(Error::AudioDisabled, None)
                })
                .unwrap();
            }
        });
        for request in commands {
            assert_eq!(
                exchange(&path, request).unwrap().error,
                Some(Error::AudioDisabled)
            );
        }
        worker.join().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_rejects_profile_fields_duplicates_and_overlong_lines() {
        assert_eq!(Request::parse(br#"{"op":"get"}"#), Ok(Request::Get {}));
        for raw in [
            r#"{"op":"get","config":{}}"#,
            r#"{"op":"step","delta":3,"delta":5}"#,
            r#"{"op":"set","balance":1.5}"#,
            r#"{"op":"quit"}"#,
        ] {
            assert_eq!(Request::parse(raw.as_bytes()), Err(Error::InvalidRequest));
        }
        assert_eq!(
            Request::parse(&[b' '; MAX_LINE + 1]),
            Err(Error::LineTooLong)
        );
    }
}
