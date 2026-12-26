//! Wspólne drobiazgi sieciowe: adresy, gniazda i krótkie rozmowy HTTP.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    time::Duration,
};

use serde::de::DeserializeOwned;
use socket2::{Domain, Protocol, Socket, Type};

/// Lampa odpowiada w ułamku sekundy. Dłuższe czekanie zatrzymałoby zamykanie
/// programu, który najpierw oddaje światła.
pub const TIMEOUT: Duration = Duration::from_millis(1200);
/// Największa odpowiedź, jaką czytamy. Opis dużej instalacji ma kilkanaście kB.
const MOST_BYTES: u64 = 256 * 1024;

/// Adres z domowej sieci. Tylko takim urządzeniom ufa wyszukiwanie. Inny adres
/// można wpisać ręcznie.
pub fn is_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_loopback(),
    }
}

/// Adres wpisany przez użytkownika: IP albo nazwa, np. `wled-biurko.local`.
pub fn resolve(typed: &str) -> Option<IpAddr> {
    let typed = typed.trim();
    let typed = typed.strip_prefix("http://").unwrap_or(typed);
    let typed = typed.trim_end_matches('/');
    let usable = |address: &IpAddr| !address.is_unspecified() && !address.is_multicast();
    if typed.is_empty() {
        return None;
    }
    if let Ok(address) = typed.parse::<IpAddr>() {
        return Some(address).filter(usable);
    }
    let found: Vec<_> = (typed, 0).to_socket_addrs().ok()?.collect();
    let v4 = found.iter().find(|address| address.is_ipv4());
    v4.or(found.first()).map(SocketAddr::ip).filter(usable)
}

/// Adresy tego komputera. Pustą nazwę Windows rozumie jako wszystkie karty.
/// Grupę trzeba wysłać każdą z nich, bo domyślna bywa wirtualna.
pub fn own_addresses() -> Vec<Ipv4Addr> {
    let mut own: Vec<_> = ("", 0)
        .to_socket_addrs()
        .into_iter()
        .flatten()
        .filter_map(|address| match address.ip() {
            IpAddr::V4(address) if !address.is_loopback() => Some(address),
            _ => None,
        })
        .collect();
    own.sort_unstable();
    own.dedup();
    own
}

/// Gniazdo, które wysyła do grup przez wskazaną kartę.
pub fn multicast(card: Ipv4Addr, port: u16) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.bind(&SocketAddr::from((card, port)).into())?;
    socket.set_multicast_if_v4(&card)?;
    Ok(socket.into())
}

/// Gniazdo do wysyłania pod jeden adres.
pub fn sender(target: SocketAddr) -> io::Result<UdpSocket> {
    let any: IpAddr = match target {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let socket = UdpSocket::bind((any, 0))?;
    socket.connect(target)?;
    // Pełna kolejka nie może zatrzymać wątku. Zgubiona klatka i tak wróci.
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// Wysyła klatkę. Brak miejsca w kolejce to zgubiona klatka, a nie awaria.
pub fn stream(socket: &UdpSocket, packet: &[u8]) -> io::Result<()> {
    match socket.send(packet) {
        // Windows zgłasza tak odpowiedź „port zamknięty” na wcześniejszy pakiet.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::ConnectionReset
            ) =>
        {
            Ok(())
        }
        other => other.map(drop),
    }
}

pub enum Method {
    Get,
    Put,
    Post,
}

pub struct Answer {
    pub status: u16,
    body: Vec<u8>,
}

impl Answer {
    pub fn json<T: DeserializeOwned>(&self) -> io::Result<T> {
        // Treść błędu mogłaby zawierać klucz z odpowiedzi, więc ją pomijamy.
        serde_json::from_slice(&self.body).map_err(|_| io::ErrorKind::InvalidData.into())
    }

    /// Odpowiedź 2xx albo błąd.
    pub fn accepted(self) -> io::Result<Self> {
        match self.status {
            200..=299 => Ok(self),
            401 | 403 => Err(io::ErrorKind::PermissionDenied.into()),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// Jedno żądanie do urządzenia w sieci domowej. Bez przekierowań i serwera
/// pośredniczącego, żeby nic nie wyszło poza wskazany adres. Błąd nie zawiera
/// ścieżki, bo w Nanoleafie jest w niej klucz.
pub fn http(
    method: Method,
    host: SocketAddr,
    path: &str,
    body: Option<&serde_json::Value>,
) -> io::Result<Answer> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .build()
        .into();
    let url = format!("http://{host}{path}");
    let text = body.map(ToString::to_string).unwrap_or_default();
    let result = match method {
        Method::Get => agent.get(&url).call(),
        Method::Put => agent.put(&url).content_type("application/json").send(&text),
        Method::Post => agent
            .post(&url)
            .content_type("application/json")
            .send(&text),
    };
    let mut response = result.map_err(unreachable)?;
    let status = response.status().as_u16();
    let limited = response.body_mut().with_config().limit(MOST_BYTES);
    let body = limited.read_to_vec().map_err(unreachable)?;
    Ok(Answer { status, body })
}

fn unreachable(error: ureq::Error) -> io::Error {
    match error {
        ureq::Error::BodyExceedsLimit(_) => io::ErrorKind::InvalidData.into(),
        _ => io::ErrorKind::NotConnected.into(),
    }
}

/// Udawany serwer HTTP na tym komputerze: odpowiada po kolei i oddaje żądania.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    pub fn server(answers: Vec<(u16, String)>) -> (SocketAddr, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let serve = |(status, body): (u16, String)| {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let request = request(&mut stream);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nLocation: http://192.0.2.1/\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                // Klient może rozłączyć się przed końcem zbyt długiej treści.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                request
            };
            answers.into_iter().map(serve).collect()
        });
        (address, worker)
    }

    fn request(stream: &mut impl Read) -> String {
        let mut bytes = Vec::new();
        let mut byte = [0];
        while !bytes.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            bytes.push(byte[0]);
        }
        let head = String::from_utf8(bytes).unwrap();
        let length = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().unwrap())
        });
        let mut body = vec![0; length.unwrap_or(0)];
        stream.read_exact(&mut body).unwrap();
        let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1");
        format!("{line} {}", String::from_utf8(body).unwrap())
            .trim_end()
            .to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_home_addresses_are_trusted() {
        for good in [
            "192.168.1.5",
            "10.0.0.1",
            "172.31.0.1",
            "169.254.1.1",
            "127.0.0.1",
        ] {
            assert!(is_local(good.parse().unwrap()), "{good}");
        }
        for bad in [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "239.255.0.1",
            "2001:db8::1",
        ] {
            assert!(!is_local(bad.parse().unwrap()), "{bad}");
        }
        assert!(is_local("fd00::1".parse().unwrap()));
        assert!(is_local("fe80::1".parse().unwrap()));
    }

    #[test]
    fn a_typed_address_may_come_from_the_browser_bar() {
        let expected = Some("192.168.1.5".parse().unwrap());
        assert_eq!(resolve(" http://192.168.1.5/ "), expected);
        assert_eq!(resolve("192.168.1.5"), expected);
        for bad in ["", "  ", "0.0.0.0", "239.255.0.1"] {
            assert_eq!(resolve(bad), None, "{bad}");
        }
    }

    #[test]
    fn requests_never_leave_the_given_address_and_answers_have_a_limit() {
        let long = "x".repeat(MOST_BYTES as usize + 1);
        let answers = vec![(302, String::new()), (200, long), (403, "{}".into())];
        let (address, server) = fake::server(answers);
        let get = || http(Method::Get, address, "/a", None);
        assert_eq!(get().unwrap().status, 302);
        assert_eq!(get().err().unwrap().kind(), io::ErrorKind::InvalidData);
        let refused = get().unwrap().accepted().err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(server.join().unwrap(), ["GET /a"; 3]);
    }

    #[test]
    fn errors_do_not_reveal_the_path() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let error = http(Method::Get, address, "/api/v1/tajny", None).err();
        assert!(!format!("{error:?}").contains("tajny"));
    }
}
