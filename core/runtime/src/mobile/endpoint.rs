//! HTTP/1.1 over rustls. A connection carries exactly one bounded request,
//! then closes. There is no plaintext listener, CORS or SDK forwarding.
use super::{
    Action, Call, Lease, Service,
    requests::{Reply, uuid},
};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde::Deserialize;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

type Stream = StreamOwned<ServerConnection, TcpStream>;
const HEADER: usize = 8192;
const MAX_BODY: usize = 1024 * 1024;
const API: &str = "/mobile/v1/";

struct Http {
    post: bool,
    path: String,
    token: Option<String>,
    range: Option<String>,
    body: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pairing {
    name: String,
    invite: String,
}

fn parse(stream: &mut Stream, local: SocketAddr) -> Option<Http> {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut buf = [0; HEADER];
    let mut filled = 0;
    let end = loop {
        if filled == buf.len() || Instant::now() >= deadline {
            return None;
        }
        let n = stream.read(&mut buf[filled..]).ok()?;
        if n == 0 {
            return None;
        }
        let scan = filled.saturating_sub(3);
        filled += n;
        if let Some(i) = buf[scan..filled].windows(4).position(|s| s == b"\r\n\r\n") {
            break scan + i + 4;
        }
    };
    let mut slots = [httparse::EMPTY_HEADER; 48];
    let mut request = httparse::Request::new(&mut slots);
    if request.parse(&buf[..end]).ok()? != httparse::Status::Complete(end)
        || request.version != Some(1)
    {
        return None;
    }
    let post = match request.method? {
        "POST" => true,
        "GET" => false,
        _ => return None,
    };
    let path = request.path?.strip_prefix(API)?.to_owned();
    let mut length = None;
    let mut host = None;
    let mut token = None;
    let mut range = None;
    let mut json = false;
    for h in request.headers {
        let text = std::str::from_utf8(h.value).ok()?;
        match h.name.to_ascii_lowercase().as_str() {
            "host" if host.is_none() => host = Some(text),
            "authorization" if token.is_none() => {
                token = Some(text.strip_prefix("Bearer ")?.to_owned())
            }
            "content-length" if length.is_none() && text.bytes().all(|c| c.is_ascii_digit()) => {
                length = Some(text.parse::<usize>().ok()?)
            }
            "content-type"
                if !json
                    && text
                        .split(';')
                        .next()?
                        .trim()
                        .eq_ignore_ascii_case("application/json") =>
            {
                json = true
            }
            "range" if range.is_none() => range = Some(text.to_owned()),
            "host" | "authorization" | "content-length" | "content-type" | "range" | "origin"
            | "transfer-encoding" | "expect" | "upgrade" => return None,
            _ => {}
        }
    }
    let host = host?;
    if host != local.to_string() && host != format!("nginehub.local:{}", local.port()) {
        return None;
    }
    let length = length.unwrap_or_default();
    if length > MAX_BODY || post != (length > 0) || post && !json || filled - end > length {
        return None;
    }
    let mut body = vec![0; length];
    body[..filled - end].copy_from_slice(&buf[end..filled]);
    let mut read = filled - end;
    while read < length {
        if Instant::now() >= deadline {
            return None;
        }
        let n = stream.read(&mut body[read..]).ok()?;
        if n == 0 {
            return None;
        }
        read += n;
    }
    Some(Http {
        post,
        path,
        token,
        range,
        body,
    })
}

fn handle(service: &Service, lease: &Arc<Lease>, request: &Http) -> Reply {
    if request.post && request.path == "pair" {
        let Ok(pair) = serde_json::from_slice::<Pairing>(&request.body) else {
            return Reply::error(400, "invalid");
        };
        return service.lock().pairing.begin(&pair.invite, &pair.name);
    }
    let Some(token) = request.token.as_ref() else {
        return Reply::error(401, "access");
    };
    let phone = {
        let mut state = service.lock();
        if request.post && request.path == "claim" {
            return state.pairing.claim(token);
        }
        let Some(phone) = state.pairing.auth(token) else {
            return Reply::error(401, "access");
        };
        if lease.phone_id.set(phone.id.clone()).is_err() {
            return Reply::error(401, "access");
        }
        if !request.post
            && let Some(id) = request.path.strip_prefix("result/")
            && uuid(id)
        {
            return state.receipts.result(&phone.id, id);
        }
        phone
    };
    let call = match (request.post, request.path.as_str()) {
        (false, "state") => Call::State,
        (false, path) if path.starts_with("state/") => {
            let Ok(revision) = path[6..].parse() else {
                return Reply::error(400, "invalid");
            };
            Call::Delta(revision)
        }
        (true, "upload") => {
            return service
                .lock()
                .uploads
                .accept(&phone.id, &phone.access, lease, &request.body);
        }
        (true, "action" | "render") => {
            let Ok(action) = serde_json::from_slice::<Action>(&request.body) else {
                return Reply::error(400, "invalid");
            };
            if !action.valid() {
                return Reply::error(400, "invalid");
            }
            if request.path == "render" {
                Call::Render(action)
            } else {
                Call::Action(action)
            }
        }
        (false, path) if path.starts_with("media/") => {
            if !phone.access.clips {
                return Reply::error(403, "denied");
            }
            let id = &path["media/".len()..];
            if !(1..=128).contains(&id.len())
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                return Reply::error(400, "invalid");
            }
            Call::Media(id.to_owned())
        }
        _ => return Reply::error(404, "unknown"),
    };
    service.dispatch(lease, phone, call)
}

fn header(
    stream: &mut Stream,
    status: u16,
    kind: &str,
    length: u64,
    extra: &str,
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        416 => "Range Not Satisfiable",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Response",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n{extra}\r\n"
    )
}

/// A single inclusive byte range. Never ask the hub to resolve or reopen a
/// pathname. Read at most the length of the authorized regular file handle.
fn bounds(value: &str, size: u64) -> Option<(u64, u64)> {
    if size == 0 {
        return None;
    }
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    if !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (start, end) = if a.is_empty() {
        (size.saturating_sub(b.parse().ok()?), size - 1)
    } else {
        (
            a.parse().ok()?,
            if b.is_empty() {
                size - 1
            } else {
                b.parse::<u64>().ok()?.min(size - 1)
            },
        )
    };
    (start <= end).then_some((start, end))
}

fn media(
    stream: &mut Stream,
    mut file: File,
    range: Option<&str>,
    lease: &Lease,
) -> io::Result<()> {
    let meta = file.metadata()?;
    if !meta.is_file() {
        return header(stream, 404, "video/mp4", 0, "");
    }
    let size = meta.len();
    let mut remaining = if let Some(spec) = range {
        let Some((start, end)) = bounds(spec, size) else {
            return header(
                stream,
                416,
                "video/mp4",
                0,
                &format!("Content-Range: bytes */{size}\r\n"),
            );
        };
        file.seek(SeekFrom::Start(start))?;
        let n = end - start + 1;
        header(
            stream,
            206,
            "video/mp4",
            n,
            &format!("Accept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{size}\r\n"),
        )?;
        n
    } else {
        file.rewind()?;
        header(stream, 200, "video/mp4", size, "Accept-Ranges: bytes\r\n")?;
        size
    };
    let mut buf = [0; 32768];
    while remaining > 0 && lease.active() {
        let n = remaining.min(buf.len() as u64) as usize;
        file.read_exact(&mut buf[..n])?;
        stream.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

pub(super) fn serve(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    service: &Service,
    lease: &Arc<Lease>,
) -> io::Result<()> {
    let local = socket.local_addr()?;
    let conn = ServerConnection::new(config).map_err(io::Error::other)?;
    let mut stream = Stream::new(conn, socket);
    let request = parse(&mut stream, local);
    let answer = if let Some(http) = &request {
        handle(service, lease, http)
    } else {
        Reply::error(400, "invalid")
    };
    if !lease.active() {
        return Ok(());
    }
    match answer {
        Reply::Json(v) => {
            header(
                &mut stream,
                v.status,
                "application/json; charset=utf-8",
                v.bytes.len() as u64,
                "",
            )?;
            stream.write_all(&v.bytes)?;
        }
        Reply::Media(file) => media(
            &mut stream,
            file,
            request.as_ref().and_then(|r| r.range.as_deref()),
            lease,
        )?,
    }
    stream.conn.send_close_notify();
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_are_bounded_by_file() {
        assert_eq!(bounds("bytes=10-20", 14), Some((10, 13)));
        assert_eq!(bounds("bytes=3-", 12), Some((3, 11)));
        assert_eq!(bounds("bytes=-3", 12), Some((9, 11)));
        for spec in [
            "bytes=12-",
            "bytes=5-3",
            "bytes=-0",
            "bytes=1-2,3-4",
            "bytes=-",
            "bytes=0--",
            "bytes=+1-",
            "bytes=18446744073709551616-",
        ] {
            assert_eq!(bounds(spec, 12), None);
        }
        assert_eq!(bounds("bytes=0-0", 0), None);
    }
}
