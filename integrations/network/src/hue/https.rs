//! Zapytania HTTPS do mostka. Mostek ma certyfikat na swój numer, a nie na
//! adres, więc zwykłe sprawdzanie zawsze by zawiodło. Zamiast tego pamiętamy
//! odcisk certyfikatu z parowania i później przyjmujemy tylko ten jeden.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, WebPkiSupportedAlgorithms, aws_lc_rs, verify_tls12_signature,
    verify_tls13_signature,
};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};

const CONNECT: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_secs(4);
const MAX_REPLY: usize = 1024 * 1024;

/// SHA-256 certyfikatu, szesnastkowo.
pub fn fingerprint(certificate: &[u8]) -> String {
    let digest = Sha256::digest(certificate);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Debug)]
struct Pinned {
    /// Brak tylko podczas parowania, gdy certyfikat widzimy pierwszy raz.
    expected: Option<String>,
    seen: Mutex<Option<String>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let found = fingerprint(certificate);
        if self.expected.as_ref().is_some_and(|pin| *pin != found) {
            return Err(CertificateError::ApplicationVerificationFailure.into());
        }
        *self.seen.lock().unwrap() = Some(found);
        Ok(ServerCertVerified::assertion())
    }

    // Podpis dowodzi, że druga strona ma klucz do tego certyfikatu.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, certificate, signature, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

pub struct Client {
    address: SocketAddr,
    trust: Arc<Pinned>,
    tls: Arc<ClientConfig>,
}

impl Client {
    /// Bez odcisku przyjmuje każdy certyfikat, więc `None` tylko przy parowaniu.
    pub fn new(address: SocketAddr, pin: Option<String>) -> io::Result<Self> {
        let provider: Arc<CryptoProvider> = Arc::new(aws_lc_rs::default_provider());
        let trust = Arc::new(Pinned {
            expected: pin,
            seen: Mutex::default(),
            algorithms: provider.signature_verification_algorithms,
        });
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(trust.clone())
            .with_no_client_auth();
        Ok(Self {
            address,
            trust,
            tls: Arc::new(tls),
        })
    }

    /// Odcisk certyfikatu z ostatniego połączenia.
    pub fn certificate(&self) -> Option<String> {
        self.trust.seen.lock().unwrap().clone()
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        key: Option<&str>,
        body: Option<&Value>,
    ) -> io::Result<Reply> {
        let request = request(self.address, method, path, key, body)?;
        let mut socket = TcpStream::connect_timeout(&self.address, CONNECT)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(ANSWER))?;
        socket.set_write_timeout(Some(ANSWER))?;
        let name = ServerName::from(self.address.ip());
        let mut tls = ClientConnection::new(self.tls.clone(), name).map_err(io::Error::other)?;
        let mut stream = rustls::Stream::new(&mut tls, &mut socket);
        stream.write_all(&request).map_err(distrust)?;
        read_reply(&mut stream)
    }
}

/// Inny certyfikat to nie awaria sieci: trzeba sparować mostek jeszcze raz.
fn distrust(error: io::Error) -> io::Error {
    let cause = error.get_ref().and_then(|error| error.downcast_ref());
    match cause {
        Some(rustls::Error::InvalidCertificate(_)) => io::ErrorKind::PermissionDenied.into(),
        _ => error,
    }
}

fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: Option<&Value>,
) -> io::Result<Vec<u8>> {
    let body = body.map(Value::to_string).unwrap_or_default();
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: application/json\r\n",
        address.ip()
    );
    if let Some(key) = key {
        // Klucz wraca z pliku, a znak nowej linii dopisałby własny nagłówek.
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        request += &format!("hue-application-key: {key}\r\n");
    }
    if !body.is_empty() {
        request += &format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        );
    }
    Ok((request + "\r\n" + &body).into_bytes())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }

    pub fn json<T: DeserializeOwned>(&self) -> io::Result<T> {
        serde_json::from_slice(&self.body).map_err(|_| io::ErrorKind::InvalidData.into())
    }
}

fn read_reply(stream: &mut impl Read) -> io::Result<Reply> {
    let until = Instant::now() + 2 * ANSWER;
    let mut raw = Vec::new();
    let mut part = [0; 8192];
    loop {
        let size = match stream.read(&mut part) {
            Ok(size) => size,
            // Nie każdy serwer żegna się przed zamknięciem połączenia TLS.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => 0,
            Err(error) => return Err(distrust(error)),
        };
        raw.extend_from_slice(&part[..size]);
        if let Some(reply) = parse(&raw, size == 0)? {
            return Ok(reply);
        }
        if size == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if raw.len() > MAX_REPLY {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if Instant::now() > until {
            return Err(io::ErrorKind::TimedOut.into());
        }
    }
}

/// `None`, gdy odpowiedź nie przyszła jeszcze w całości. Bez podanej długości
/// kończy ją dopiero zamknięcie połączenia, czyli `ended`.
fn parse(raw: &[u8], ended: bool) -> io::Result<Option<Reply>> {
    let Some(end) = raw.windows(4).position(|bytes| bytes == b"\r\n\r\n") else {
        return Ok(None);
    };
    let broken = || io::Error::from(io::ErrorKind::InvalidData);
    let head = std::str::from_utf8(&raw[..end]).map_err(|_| broken())?;
    let mut lines = head.split("\r\n");
    let status = lines.next().and_then(|line| {
        let mut words = line.split(' ');
        let version = words.next()?;
        let status = words.next()?.parse().ok()?;
        version.starts_with("HTTP/1.").then_some(status)
    });
    let mut reply = Reply {
        status: status.ok_or_else(broken)?,
        headers: lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
            .collect(),
        body: Vec::new(),
    };
    let rest = &raw[end + 4..];
    let chunked = reply
        .header("transfer-encoding")
        .is_some_and(|value| value.eq_ignore_ascii_case("chunked"));
    let body = if chunked {
        unchunk(rest).map_err(|()| broken())?
    } else if let Some(length) = reply.header("content-length") {
        let length: usize = length.parse().map_err(|_| broken())?;
        rest.get(..length).map(<[u8]>::to_vec)
    } else {
        ended.then(|| rest.to_vec())
    };
    Ok(body.map(|body| {
        reply.body = body;
        reply
    }))
}

fn unchunk(mut rest: &[u8]) -> Result<Option<Vec<u8>>, ()> {
    let mut body = Vec::new();
    loop {
        let Some(line) = rest.windows(2).position(|bytes| bytes == b"\r\n") else {
            return Ok(None);
        };
        let size = std::str::from_utf8(&rest[..line]).map_err(|_| ())?;
        let size = size.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size, 16).map_err(|_| ())?;
        if size > MAX_REPLY {
            return Err(());
        }
        rest = &rest[line + 2..];
        if size == 0 {
            return Ok(Some(body));
        }
        let Some(chunk) = rest.get(..size + 2) else {
            return Ok(None);
        };
        if !chunk.ends_with(b"\r\n") {
            return Err(());
        }
        body.extend_from_slice(&chunk[..size]);
        rest = &rest[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn whole(raw: &str) -> Reply {
        // Odpowiedź przychodzi w kawałkach, więc każdy początek jest niepełny.
        for size in 0..raw.len() - 2 {
            assert_eq!(parse(&raw.as_bytes()[..size], false).unwrap(), None);
        }
        parse(raw.as_bytes(), true).unwrap().unwrap()
    }

    #[test]
    fn replies_are_read_with_a_length_and_in_chunks() {
        let plain = whole("HTTP/1.1 200 OK\r\nContent-Length: 7\r\nHue-Id: ab\r\n\r\n{\"a\":1}");
        assert_eq!(plain.status, 200);
        assert_eq!(plain.header("hue-id"), Some("ab"));
        assert_eq!(plain.json::<Value>().unwrap(), json!({"a": 1}));
        let chunked = whole(
            "HTTP/1.1 207 X\r\nTransfer-Encoding: chunked\r\n\r\n3;x=1\r\n{\"a\r\n4\r\n\":1}\r\n0\r\n\r\n",
        );
        assert_eq!(chunked.status, 207);
        assert_eq!(chunked.json::<Value>().unwrap(), json!({"a": 1}));
        let unmeasured = whole("HTTP/1.1 403 Forbidden\r\n\r\n[]");
        assert_eq!((unmeasured.status, &*unmeasured.body), (403, &b"[]"[..]));
    }

    #[test]
    fn broken_replies_are_errors() {
        for raw in [
            "SSH-2.0\r\n\r\n",
            "HTTP/1.1 OK\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nabc",
        ] {
            assert!(parse(raw.as_bytes(), true).is_err(), "{raw:?}");
        }
        let endless = io::repeat(b'a');
        let error = read_reply(&mut endless.take(u64::MAX)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let cut = read_reply(&mut "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n{".as_bytes());
        assert_eq!(cut.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_key_cannot_add_a_header() {
        let address = SocketAddr::from(([192, 168, 1, 2], 443));
        let body = json!({"action": "start"});
        let sent = request(address, "PUT", "/x", Some("key"), Some(&body)).unwrap();
        let sent = String::from_utf8(sent).unwrap();
        assert!(sent.starts_with("PUT /x HTTP/1.1\r\nHost: 192.168.1.2\r\n"));
        assert!(sent.contains("\r\nhue-application-key: key\r\n"));
        assert!(sent.ends_with("Content-Length: 18\r\n\r\n{\"action\":\"start\"}"));
        for key in ["", "a\r\nX: 1", "a b"] {
            assert!(request(address, "GET", "/", Some(key), None).is_err());
        }
    }
}
