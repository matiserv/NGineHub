//! Mały serwer HTTP/1.1: jedno żądanie na połączenie, krótkie nagłówki i treść.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::Ipv4Addr,
};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const MAX_HEAD: u64 = 8 * 1024;
const MAX_BODY: usize = 16 * 1024;

pub struct Request {
    pub method: String,
    pub path: String,
    pub token: Option<String>,
    pub upgrade: bool,
    host: Option<String>,
    from_page: bool,
    body: Vec<u8>,
}

pub struct Response {
    status: u16,
    body: Value,
}

impl Response {
    pub fn ok(body: Value) -> Self {
        Self { status: 200, body }
    }

    pub fn error(status: u16, why: &str) -> Self {
        let body = json!({"error": why});
        Self { status, body }
    }
}

impl Request {
    pub fn read(stream: impl Read) -> Result<Self, Response> {
        let broken = || Response::error(400, "malformed request");
        let mut input = BufReader::new(stream);
        let mut head = input.by_ref().take(MAX_HEAD);
        let mut line = || -> Result<String, Response> {
            let mut text = String::new();
            head.read_line(&mut text).map_err(|_| broken())?;
            let text = text.strip_suffix('\n').ok_or_else(broken)?;
            Ok(text.strip_suffix('\r').unwrap_or(text).to_owned())
        };
        let first = line()?;
        let mut parts = first.split(' ');
        let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(broken());
        };
        let mut request = Self {
            method: method.to_owned(),
            path: target.split('?').next().unwrap_or_default().to_owned(),
            token: None,
            upgrade: false,
            host: None,
            from_page: false,
            body: Vec::new(),
        };
        let mut length = 0;
        loop {
            let header = line()?;
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').ok_or_else(broken)?;
            let value = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "authorization" => {
                    let key = value.strip_prefix("Bearer ").map(str::trim);
                    request.token = key.map(str::to_owned);
                }
                "upgrade" => request.upgrade = value.eq_ignore_ascii_case("ngine-sdk/1"),
                "host" => request.host = Some(value.to_owned()),
                "origin" => request.from_page |= value.starts_with("http"),
                "sec-fetch-site" => request.from_page |= value != "none",
                "content-length" => length = value.parse().map_err(|_| broken())?,
                "transfer-encoding" => {
                    return Err(Response::error(411, "send Content-Length"));
                }
                _ => {}
            }
        }
        if length > MAX_BODY {
            return Err(Response::error(413, "body over 16 KiB"));
        }
        request.body = vec![0; length];
        input
            .read_exact(&mut request.body)
            .map_err(|_| Response::error(400, "incomplete body"))?;
        Ok(request)
    }

    /// Nazwa domeny w `Host` oznacza stronę, która podszywa się pod komputer
    /// użytkownika. Programy łączą się przez adres albo `localhost`.
    pub fn is_direct(&self) -> bool {
        let host = self.host.as_deref().unwrap_or_default();
        let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
        let named = name.eq_ignore_ascii_case("localhost") || name.parse::<Ipv4Addr>().is_ok();
        named && !self.from_page
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Response> {
        serde_json::from_slice(&self.body)
            .map_err(|error| Response::error(400, &format!("JSON: {error}")))
    }

    pub fn optional_json<T: DeserializeOwned + Default>(&self) -> Result<T, Response> {
        if self.body.is_empty() {
            return Ok(T::default());
        }
        self.json()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        411 => "Length Required",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        _ => "Service Unavailable",
    }
}

pub fn respond(mut stream: impl Write, response: &Response) -> io::Result<()> {
    let body = response.body.to_string();
    let status = response.status;
    write!(
        stream,
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        reason(status),
        body.len(),
    )?;
    stream.flush()
}

pub fn open_stream(mut stream: impl Write) -> io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
          Cache-Control: no-store\r\nConnection: close\r\n\r\n:\n\n",
    )?;
    stream.flush()
}
