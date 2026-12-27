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
    /// The local input adapter checks the current destination before following a
    /// headset. Keep the v1 get/set/step/center replies byte-compatible.
    Route {},
    /// Commit a temporary slider adjustment only while the original balance is current.
    Guarded {
        expected: i16,
        balance: i16,
    },
    Restore {
        expected: i16,
        value: i16,
    },
    Follow {
        route: u64,
        relative: bool,
        value: i16,
    },
    Set {
        balance: i16,
    },
    Step {
        delta: i16,
    },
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<u64>,
}

/// Opaque equality key, never used to open an endpoint or to authenticate a caller.
pub fn route_key(id: &str) -> u64 {
    id.bytes().fold(0xcbf29ce484222325u64, |a, b| {
        (a ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

impl Reply {
    pub fn success(state: State) -> Self {
        Self {
            version: VERSION,
            route: None,
            ok: true,
            state: Some(state),
            error: None,
        }
    }

    pub fn fail(error: Error, state: Option<State>) -> Self {
        Self {
            version: VERSION,
            route: None,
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
    use crate::sdk_pipe::{self, Endpoint};
    use std::io;

    const PATH: &str = r"\\.\pipe\nginehub-chatmix-v1";

    fn exchange(path: &str, request: Request) -> io::Result<Reply> {
        let reply: Reply = sdk_pipe::exchange(path, &request, MAX_LINE)?;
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

    fn accept(endpoint: &Endpoint, mut dispatch: impl FnMut(Request) -> Reply) -> io::Result<()> {
        endpoint.accept(
            |line| match Request::parse(line) {
                Ok(request) => dispatch(request),
                Err(error) => Reply::fail(error, None),
            },
            &Reply::fail(Error::LineTooLong, None),
        )
    }

    /// Wywołaj na wątku dostawcy IPC, poza wątkiem audio. Jeden klient
    /// naraz, bez tworzenia wątków i kolejek na każde połączenie.
    pub fn serve(mut dispatch: impl FnMut(Request) -> Reply) -> io::Result<()> {
        let endpoint = Endpoint::bind(PATH, MAX_LINE)?;
        loop {
            accept(&endpoint, &mut dispatch)?;
        }
    }

    #[test]
    fn isolated_pipe_handles_consecutive_commands_and_closes_after_each() {
        let path = format!(r"\\.\pipe\nginehub-test-chatmix-{}", std::process::id());
        let endpoint = Endpoint::bind(&path, MAX_LINE).unwrap();
        let commands = [
            Request::Get {},
            Request::Step { delta: -5 },
            Request::Center {},
        ];
        let worker = std::thread::spawn(move || {
            for expected in commands {
                accept(&endpoint, |request| {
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
