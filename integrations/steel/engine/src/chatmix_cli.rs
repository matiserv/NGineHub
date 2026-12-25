// SPDX-License-Identifier: MIT
// Copyright (c) 2026 matiserv and NGineHub contributors. See sdk/LICENSE.

//! Klient dla skrótów, enkoderów i skryptów. Nie uruchamia silnika ani GUI.
use ngine_core::chatmix::{self, Error, MAX_LINE, Reply, Request};
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

const HELP: &str = "ngine-chatmix get | set -100..100 | step -200..200 | center | stream\n\
                    -100 Game, 0 Center, +100 Chat. JSON Lines v1.";

fn command(args: &[&str]) -> Option<Request> {
    Some(match args {
        ["get"] => Request::Get {},
        ["center"] => Request::Center {},
        ["set", value] => Request::Set {
            balance: value.parse().ok()?,
        },
        ["step", value] => Request::Step {
            delta: value.parse().ok()?,
        },
        _ => return None,
    })
}

fn emit(output: &mut impl Write, reply: Reply) -> io::Result<()> {
    serde_json::to_writer(&mut *output, &reply)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn stream(
    mut input: impl BufRead,
    mut output: impl Write,
    mut call: impl FnMut(Request) -> Reply,
) -> io::Result<()> {
    let mut line = Vec::with_capacity(MAX_LINE + 1);
    loop {
        line.clear();
        if input
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        let reply = if line.last() == Some(&b'\n') {
            line.pop();
            match Request::parse(&line) {
                Ok(request) => call(request),
                Err(error) => Reply::fail(error, None),
            }
        } else if line.len() > MAX_LINE {
            // Pomiń resztę tej samej linii, bez przydzielania pamięci na jej treść.
            input.skip_until(b'\n')?;
            Reply::fail(Error::LineTooLong, None)
        } else {
            Reply::fail(Error::InvalidRequest, None)
        };
        emit(&mut output, reply)?;
    }
}

fn main() -> io::Result<ExitCode> {
    let values: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = values.iter().map(String::as_str).collect();
    let mut out = io::stdout().lock();
    match args.as_slice() {
        ["stream"] => stream(io::stdin().lock(), &mut out, chatmix::call)?,
        ["--help" | "-h"] => writeln!(out, "{HELP}")?,
        _ => {
            let Some(request) = command(&args) else {
                eprintln!("{HELP}");
                emit(&mut out, Reply::fail(Error::InvalidRequest, None))?;
                return Ok(ExitCode::from(2));
            };
            let reply = chatmix::call(request);
            emit(&mut out, reply)?;
            if !reply.ok {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_arguments_and_no_extra_flags() {
        assert_eq!(command(&["step", "+4"]), Some(Request::Step { delta: 4 }));
        assert_eq!(
            command(&["set", "-100"]),
            Some(Request::Set { balance: -100 })
        );
        assert_eq!(command(&["set", "4", "extra"]), None);
        assert_eq!(command(&["center"]), Some(Request::Center {}));
    }

    #[test]
    fn malformed_lines_do_not_leak_into_the_next_command() {
        let mut bytes = vec![b' '; MAX_LINE + 1];
        bytes.extend_from_slice(
            b"{\"op\":\"center\"}\nno\n{\"op\":\"step\",\"delta\":1}\r\n{\"op\":\"get\"}",
        );
        let mut output = Vec::new();
        let mut calls = Vec::new();
        stream(&bytes[..], &mut output, |request| {
            calls.push(request);
            Reply::fail(Error::Unavailable, None)
        })
        .unwrap();
        assert_eq!(calls, [Request::Step { delta: 1 }]);
        let errors: Vec<_> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Reply>(line).unwrap().error.unwrap())
            .collect();
        assert_eq!(
            errors,
            [
                Error::LineTooLong,
                Error::InvalidRequest,
                Error::Unavailable,
                Error::InvalidRequest
            ]
        );
    }
}
