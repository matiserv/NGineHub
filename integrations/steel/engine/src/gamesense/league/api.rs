//! Riot Game Client API, https://developer.riotgames.com/docs/lol#game-client-api
//! Trusted only inside this client. No Windows trust-store changes, external
//! requests, redirects, proxy settings or insecure certificate fallback.
use super::events::Snapshot;
use anyhow::{Context, Result, ensure};
use ngine_core::game::identity::{self, Process};
use rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

// https://static.developer.riotgames.com/docs/lol/riotgames.pem
const RIOT_CA: &[u8] = include_bytes!("riotgames.pem");
const MAX_BODY: usize = 1 << 20;
const WAIT: Duration = Duration::from_millis(350);

pub(super) fn config() -> Result<Arc<ClientConfig>> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(RIOT_CA)?)?;
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    Ok(Arc::new(
        ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
}

// Bound the entire request, including the TLS handshake and partial reads,
// so switching away from the effect never waits for a stalled connection.
struct Timed {
    socket: TcpStream,
    until: Instant,
}

impl Timed {
    fn remaining(&self) -> io::Result<Duration> {
        self.until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

pub(super) fn read(config: &Arc<ClientConfig>, process: &Process) -> Result<Snapshot> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, 2999));
    let until = Instant::now() + WAIT;
    let socket = TcpStream::connect_timeout(&addr, WAIT)?;
    // The remote half of this established connection is the game server.
    // Match its PID and creation time before sending even the TLS ClientHello.
    ensure!(
        identity::client(socket.peer_addr()?, socket.local_addr()?.port()).as_ref()
            == Some(process),
        "unexpected game endpoint owner"
    );
    let name = ServerName::IpAddress(addr.ip().into());
    let client = ClientConnection::new(config.clone(), name)?;
    let mut stream = StreamOwned::new(client, Timed { socket, until });
    // One coherent snapshot for comparing events, player identity, scores and
    // game clock. Deserialize only the fields needed for local RGB.
    stream.write_all(
        b"GET /liveclientdata/allgamedata HTTP/1.1\r\nHost: 127.0.0.1:2999\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
    )?;
    stream.flush()?;
    let body = response(BufReader::new(stream))?;
    Ok(serde_json::from_slice(&body)?)
}

fn response(mut reader: impl BufRead) -> Result<Vec<u8>> {
    let mut head = Vec::with_capacity(512);
    let mut limited = reader.by_ref().take(16384);
    loop {
        let n = limited.read_until(b'\n', &mut head)?;
        ensure!(n > 0 && head.ends_with(b"\r\n"), "invalid response line");
        if n == 2 {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut status = httparse::Response::new(&mut headers);
    ensure!(
        status.parse(&head)?.is_complete() && status.code == Some(200),
        "game API unavailable"
    );
    let mut length = None;
    let mut chunked = false;
    for h in status.headers.iter() {
        if h.name.eq_ignore_ascii_case("content-length") {
            ensure!(length.is_none(), "duplicate length");
            length = Some(std::str::from_utf8(h.value)?.trim().parse::<usize>()?);
        } else if h.name.eq_ignore_ascii_case("transfer-encoding") {
            ensure!(
                !chunked && h.value.eq_ignore_ascii_case(b"chunked"),
                "unsupported encoding"
            );
            chunked = true;
        }
    }
    if chunked {
        ensure!(length.is_none(), "ambiguous response length");
        return chunks(reader);
    }
    let n = length.context("missing response length")?;
    ensure!(n <= MAX_BODY, "game API response too large");
    let mut body = vec![0; n];
    reader.read_exact(&mut body)?;
    Ok(body)
}

fn chunks(mut reader: impl BufRead) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        reader.by_ref().take(32).read_until(b'\n', &mut line)?;
        let line = line.strip_suffix(b"\r\n").context("invalid chunk")?;
        let size = usize::from_str_radix(std::str::from_utf8(line)?, 16)?;
        ensure!(size <= MAX_BODY - body.len(), "game API response too large");
        let at = body.len();
        body.resize(at + size, 0);
        reader.read_exact(&mut body[at..])?;
        let mut end = [0; 2];
        reader.read_exact(&mut end)?;
        ensure!(&end == b"\r\n", "invalid chunk ending");
        if size == 0 {
            return Ok(body);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_rejects_an_unrelated_issuer_even_on_the_right_address() -> Result<()> {
        use rustls::pki_types::PrivatePkcs8KeyDer;
        use rustls::{CertificateError, Error, ServerConfig, ServerConnection};
        let pair = rcgen::KeyPair::generate()?;
        let leaf =
            rcgen::CertificateParams::new(vec!["127.0.0.1".to_string()])?.self_signed(&pair)?;
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let server = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                PrivatePkcs8KeyDer::from(pair.serialize_der()).into(),
            )?;
        let mut server = ServerConnection::new(Arc::new(server))?;
        let mut client = ClientConnection::new(config()?, "127.0.0.1".try_into()?)?;
        let mut hello = Vec::new();
        client.write_tls(&mut hello)?;
        server.read_tls(&mut hello.as_slice())?;
        server.process_new_packets()?;
        let mut reply = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut reply)?;
        }
        client.read_tls(&mut reply.as_slice())?;
        assert!(matches!(
            client.process_new_packets(),
            Err(Error::InvalidCertificate(CertificateError::UnknownIssuer))
        ));
        Ok(())
    }

    #[test]
    fn accepts_complete_bounded_framing_only() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        let chunks =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\n{\r\n1\r\n}\r\n0\r\n\r\n";
        assert_eq!(response(&plain[..]).unwrap(), b"{}");
        assert_eq!(response(&chunks[..]).unwrap(), b"{}");
        for bad in [
            &plain[..plain.len() - 1],
            &chunks[..chunks.len() - 1],
            b"HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        ] {
            assert!(response(bad).is_err());
        }
    }
}
