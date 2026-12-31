//! HTTP/1.1 over rustls. The same REST adapter serves plain and encrypted sessions.
//! Requests are length delimited; errors close the connection without resyncing.
use super::*;
use std::io::{BufRead, BufReader};

const HEAD_LIMIT: usize = 16384;
const HTTPS_STREAM: u64 = 1 << 62;

struct Request {
    verb: String,
    path: String,
    host: String,
    web: bool,
    close: bool,
    body: Value,
}

fn request(
    reader: &mut BufReader<&mut Tls>,
    port: u16,
    origin: Option<&str>,
) -> Result<Option<Request>> {
    let mut head = Vec::with_capacity(1024);
    let mut limited = reader.by_ref().take(HEAD_LIMIT as u64);
    loop {
        let n = limited.read_until(b'\n', &mut head)?;
        if n == 0 && head.is_empty() {
            return Ok(None);
        }
        ensure!(n > 0 && head.ends_with(b"\r\n"), "invalid request");
        if n == 2 {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    ensure!(
        req.parse(&head)?.is_complete() && req.version == Some(1),
        "expected HTTP/1.1"
    );
    let verb = req.method.context("missing method")?;
    let path = req.path.context("missing URI")?.trim_end_matches('/');
    ensure!(
        matches!(verb, "GET" | "POST" | "PUT" | "DELETE" | "OPTIONS")
            && (path == ROOT || path.starts_with("/chromasdk/")),
        "unsupported endpoint"
    );
    let mut host = None;
    let mut web = false;
    let mut length = None;
    let mut close = false;
    let mut expect = false;
    for h in req.headers.iter() {
        let value = std::str::from_utf8(h.value)?.trim();
        match h.name.to_ascii_lowercase().as_str() {
            "host" => {
                ensure!(host.is_none() && local(value, port), "invalid host");
                host = Some(value.to_ascii_lowercase());
            }
            "origin" => {
                ensure!(!web && Some(value) == origin, "browser origin denied");
                web = true;
            }
            "transfer-encoding" | "upgrade" => anyhow::bail!("unsupported header"),
            "content-length" => {
                ensure!(
                    length.is_none() && value.bytes().all(|b| b.is_ascii_digit()),
                    "invalid length"
                );
                length = Some(value.parse::<usize>()?);
            }
            "connection" => {
                close |= value
                    .split(',')
                    .any(|v| v.trim().eq_ignore_ascii_case("close"))
            }
            "expect" => {
                ensure!(
                    value.eq_ignore_ascii_case("100-continue"),
                    "unsupported expectation"
                );
                expect = true;
            }
            _ => {}
        }
    }
    ensure!(web || verb != "OPTIONS", "missing origin");
    let host = host.context("missing host")?;
    let length = length.unwrap_or_default();
    ensure!(length <= BODY_LIMIT as usize, "body too large");
    if expect && length != 0 {
        reader
            .get_mut()
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        reader.get_mut().flush()?;
    }
    let body = if length == 0 {
        Value::Null
    } else {
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes)?;
        serde_json::from_slice(&bytes)?
    };
    Ok(Some(Request {
        verb: verb.to_owned(),
        path: path.to_owned(),
        host,
        web,
        close,
        body,
    }))
}

fn respond(
    stream: &mut Tls,
    status: &str,
    body: Value,
    close: bool,
    origin: Option<&str>,
) -> Result<()> {
    let bytes = serde_json::to_vec(&body)?;
    let connection = if close { "close" } else { "keep-alive" };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nConnection: {connection}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\n",
        bytes.len()
    )?;
    if let Some(origin) = origin {
        for (name, value) in browser::headers(origin) {
            write!(stream, "{name}: {value}\r\n")?;
        }
    }
    stream.write_all(b"\r\n")?;
    stream.write_all(&bytes)?;
    stream.flush()?;
    Ok(())
}

impl Worker {
    pub(super) fn https(
        &self,
        stream: &mut Tls,
        port: u16,
        peer: Option<&game::identity::Process>,
        rest: &Mutex<Chroma>,
    ) -> Result<()> {
        let mut reader = BufReader::new(stream);
        loop {
            let mut req = match request(&mut reader, port, self.origin.as_deref()) {
                Ok(None) => break,
                Err(_) => {
                    let _ = respond(
                        reader.get_mut(),
                        "400 Bad Request",
                        json!({"result":87}),
                        true,
                        None,
                    );
                    break;
                }
                Ok(Some(req)) => req,
            };
            // Preserve session order across concurrent client sockets. Never do
            // network I/O while either the adapter or the game router is locked.
            let reply = if req.verb == "OPTIONS" {
                Ok(json!({}))
            } else {
                self.answer(&mut req, port, peer, rest)
            };
            let (status, body) = match reply {
                Ok(reply) => ("200 OK", reply),
                Err(_) => ("400 Bad Request", json!({"result":87})),
            };
            respond(
                reader.get_mut(),
                status,
                body,
                req.close,
                self.origin.as_deref().filter(|_| req.web),
            )?;
            if req.close {
                break;
            }
        }
        Ok(())
    }

    fn answer(
        &self,
        req: &mut Request,
        port: u16,
        peer: Option<&game::identity::Process>,
        rest: &Mutex<Chroma>,
    ) -> Result<Value> {
        let tagged = !req.web
            && req.verb == "PUT"
            && !req.path.ends_with("/heartbeat")
            && !req.path.ends_with("/effect/remove");
        let action = tagged_report(&mut req.body, tagged)?;
        let mut adapter = rest.lock().unwrap();
        let (mut reply, input) =
            adapter.request(&req.verb, &req.path, &req.body, Instant::now(), port)?;
        if let Some(session) = reply["sessionid"].as_u64() {
            if let Some(peer) = peer {
                adapter.bind_process(session, peer);
            }
            reply["uri"] = json!(format!("https://{}/chromasdk/{session}", req.host));
        }
        if let Some(mut input) = input {
            input.stream |= HTTPS_STREAM;
            self.send(input, action, peer)?;
        }
        Ok(reply)
    }
}
