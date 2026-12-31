//! The only peer is the local NGineHub HTTP endpoint. Never follow URLs
//! from headers, registration replies, environment variables or the caller.
use crate::{BAD_PARAM, OFFLINE, Result};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

const ROOT: &str = "/razer/chromasdk";
const TIMEOUT: Duration = Duration::from_millis(350);
const LEASE: Duration = Duration::from_secs(15);
const MAX_REPLY: usize = 8192;
const EXPIRED: i32 = 1168;

pub fn port() -> Result<u16> {
    match std::env::var("NGINE_CHROMA_PORT") {
        Err(std::env::VarError::NotPresent) => Ok(54235),
        Ok(s) => parse_port(&s),
        _ => Err(BAD_PARAM),
    }
}

fn parse_port(value: &str) -> Result<u16> {
    if value.len() > 5 || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(BAD_PARAM);
    }
    value.parse().ok().filter(|&p| p != 0).ok_or(BAD_PARAM)
}

pub struct Connection {
    address: SocketAddr,
    socket: Option<TcpStream>,
    application: Vec<u8>,
    id: u32,
    last: Instant,
}

impl Connection {
    pub fn new(port: u16, title: &str) -> Result<Self> {
        let mut connection = Self {
            address: (Ipv4Addr::LOCALHOST, port).into(),
            socket: None,
            application: json!({"title":title,"category":"game"})
                .to_string()
                .into_bytes(),
            id: 0,
            last: Instant::now(),
        };
        connection.register()?;
        Ok(connection)
    }

    fn register(&mut self) -> Result<()> {
        self.socket = None;
        let version = self.request("GET", ROOT, &[])?;
        if version["implementation"] != "NGineHub" {
            return Err(OFFLINE);
        }
        let reply = self.request("POST", ROOT, &self.application.clone())?;
        self.id = reply["sessionid"]
            .as_u64()
            .filter(|n| (1..=i32::MAX as u64).contains(n))
            .ok_or(OFFLINE)? as u32;
        self.last = Instant::now();
        Ok(())
    }

    pub fn apply(&mut self, resource: &str, body: &[u8]) -> Result<()> {
        // No detached worker can outlive a caller unloading the DLL. Reopen
        // on the next visible update, retaining the caller's local effect IDs.
        if self.last.elapsed() >= LEASE {
            self.register()?;
        }
        let mut result = self.put(resource, body);
        if matches!(result, Err(EXPIRED)) {
            self.register()?;
            result = self.put(resource, body);
        }
        result
    }

    fn put(&mut self, resource: &str, body: &[u8]) -> Result<()> {
        let path = format!("/chromasdk/{}/{resource}", self.id);
        let reply = self.request("PUT", &path, body)?;
        if reply["result"] != 0 {
            return Err(OFFLINE);
        }
        self.last = Instant::now();
        Ok(())
    }

    pub fn close(mut self) -> Result<()> {
        if self.last.elapsed() >= LEASE {
            return Ok(());
        }
        let path = format!("/chromasdk/{}", self.id);
        match self.request("DELETE", &path, &[]) {
            Ok(reply) if reply["result"] == 0 => Ok(()),
            Err(EXPIRED) => Ok(()),
            _ => Err(OFFLINE),
        }
    }

    fn request(&mut self, method: &str, path: &str, data: &[u8]) -> Result<Value> {
        let start = Instant::now();
        let mut stream = match self.socket.take() {
            Some(open) => open,
            None => {
                let open =
                    TcpStream::connect_timeout(&self.address, TIMEOUT).map_err(|_| OFFLINE)?;
                open.set_nodelay(true).map_err(|_| OFFLINE)?;
                open
            }
        };
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
            self.address, data.len()
        ).into_bytes();
        request.extend_from_slice(data);
        let mut pending = &request[..];
        while !pending.is_empty() {
            stream
                .set_write_timeout(Some(TIMEOUT.saturating_sub(start.elapsed())))
                .map_err(|_| OFFLINE)?;
            let n = stream.write(pending).map_err(|_| OFFLINE)?;
            if n == 0 {
                return Err(OFFLINE);
            }
            pending = &pending[n..];
        }
        let (reply, keep) = response(&mut stream, start)?;
        if keep {
            self.socket = Some(stream);
        }
        Ok(reply)
    }
}

fn response(stream: &mut TcpStream, start: Instant) -> Result<(Value, bool)> {
    let mut buffer = [0; MAX_REPLY];
    let mut used = 0;
    let mut header = None;
    loop {
        stream
            .set_read_timeout(Some(TIMEOUT.saturating_sub(start.elapsed())))
            .map_err(|_| OFFLINE)?;
        let n = stream.read(&mut buffer[used..]).map_err(|_| OFFLINE)?;
        if n == 0 {
            return Err(OFFLINE);
        }
        used += n;
        if header.is_none()
            && let Some(i) = buffer[..used].windows(4).position(|w| w == b"\r\n\r\n")
        {
            let mut lines = std::str::from_utf8(&buffer[..i])
                .map_err(|_| OFFLINE)?
                .split("\r\n");
            let mut status = lines.next().ok_or(OFFLINE)?.split_ascii_whitespace();
            let mut keep = match status.next() {
                Some("HTTP/1.1") => true,
                Some("HTTP/1.0") => false,
                _ => return Err(OFFLINE),
            };
            let ok = match status.next() {
                Some("200") => true,
                Some("400") => false,
                _ => return Err(OFFLINE),
            };
            let mut length = None;
            for line in lines {
                let (name, value) = line.split_once(':').ok_or(OFFLINE)?;
                if name.eq_ignore_ascii_case("Content-Length") && length.is_none() {
                    length = Some(value.trim().parse::<usize>().map_err(|_| OFFLINE)?);
                } else if name.eq_ignore_ascii_case("Content-Length")
                    || name.eq_ignore_ascii_case("Transfer-Encoding")
                {
                    return Err(OFFLINE);
                } else if name.eq_ignore_ascii_case("Connection")
                    && value.trim().eq_ignore_ascii_case("close")
                {
                    keep = false;
                }
            }
            let end = (i + 4)
                .checked_add(length.ok_or(OFFLINE)?)
                .filter(|n| *n <= MAX_REPLY)
                .ok_or(OFFLINE)?;
            header = Some((i + 4, end, keep, ok));
        }
        if let Some((from, end, keep, ok)) = header
            && used >= end
        {
            if used != end {
                return Err(OFFLINE);
            }
            let body: Value = serde_json::from_slice(&buffer[from..end]).map_err(|_| OFFLINE)?;
            return if ok {
                Ok((body, keep))
            } else if body["error"] == "unknown Chroma session" {
                Err(EXPIRED)
            } else {
                Err(OFFLINE)
            };
        }
    }
}

#[test]
fn endpoint_override_is_only_a_local_port() {
    for bad in [
        "0",
        "65536",
        "-1",
        "+1",
        "localhost:80",
        "80/hello",
        "",
        "12\n",
    ] {
        assert_eq!(parse_port(bad), Err(BAD_PARAM));
    }
    assert_eq!(parse_port("54235"), Ok(54235));
}
