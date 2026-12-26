//! Strumień kolorów: DTLS 1.2 na porcie UDP 2100, a w nim ramki HueStream 2.
//! Kluczem jest `clientkey` z parowania, więc mostek i program sprawdzają się
//! nawzajem bez certyfikatu.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bytes::BytesMut;
use ngine_core::config::Rgb;
use rtc_dtls::{
    cipher_suite::CipherSuiteId,
    config::{ConfigBuilder, HandshakeConfig},
    crypto_provider::default_provider,
    endpoint::{Endpoint, EndpointEvent},
};

/// Tyle kanałów mieści jedna ramka.
const FRAME_CHANNELS: usize = 20;
const HANDSHAKE: Duration = Duration::from_secs(6);
const RESEND: Duration = Duration::from_millis(500);
/// Największy datagram UDP.
const DATAGRAM: usize = 65_535;

/// Ramka HueStream 2: nagłówek, numer strefy i po siedem bajtów na kanał.
fn message(area: &str, sequence: u8, lights: &[(u8, Rgb)]) -> Vec<u8> {
    let mut message = b"HueStream".to_vec();
    message.extend([2, 0, sequence]);
    // Dwa bajty zapasowe, kolory RGB i jeszcze jeden zapasowy.
    message.extend([0, 0, 0, 0]);
    message.extend(area.as_bytes());
    for (channel, Rgb(red, green, blue)) in lights {
        message.push(*channel);
        for part in [red, green, blue] {
            // 255 ma dać pełne 65535, czyli ten sam bajt dwa razy.
            message.extend([*part, *part]);
        }
    }
    message
}

pub struct Stream {
    socket: UdpSocket,
    peer: SocketAddr,
    endpoint: Endpoint,
    buffer: Vec<u8>,
    sequence: u8,
}

fn failed(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

fn closed() -> io::Error {
    io::ErrorKind::ConnectionAborted.into()
}

fn config(identity: &str, key: &[u8], client: bool) -> io::Result<HandshakeConfig> {
    let key = key.to_vec();
    ConfigBuilder::default()
        .with_crypto_provider(default_provider().map_err(failed)?)
        .with_cipher_suites(vec![CipherSuiteId::Tls_Psk_With_Aes_128_Gcm_Sha256])
        .with_psk(Some(Arc::new(move |_| Ok(key.clone()))))
        .with_psk_identity_hint(Some(identity.as_bytes().to_vec()))
        .with_flight_interval(RESEND)
        .build(client, None)
        .map_err(failed)
}

impl Stream {
    /// Port otwiera się dopiero po włączeniu strefy, dlatego pierwsze pakiety
    /// mogą przepaść.
    pub fn connect(peer: SocketAddr, identity: &str, key: &[u8]) -> io::Result<Self> {
        let any = match peer {
            SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            SocketAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
        };
        let socket = UdpSocket::bind(any)?;
        socket.connect(peer)?;
        let mut endpoint = Endpoint::new(socket.local_addr()?, Default::default(), None);
        let config = Arc::new(config(identity, key, true)?);
        endpoint
            .connect(Instant::now(), peer, config, None)
            .map_err(failed)?;
        let mut stream = Self {
            socket,
            peer,
            endpoint,
            buffer: vec![0; DATAGRAM],
            sequence: 0,
        };
        stream.handshake()?;
        stream.socket.set_nonblocking(true)?;
        Ok(stream)
    }

    fn handshake(&mut self) -> io::Result<()> {
        let until = Instant::now() + HANDSHAKE;
        loop {
            self.flush()?;
            let now = Instant::now();
            if now >= until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let timer = self.endpoint.poll_timeout(&self.peer).unwrap_or(until);
            let wait = timer.min(until).saturating_duration_since(now);
            let wait = wait.max(Duration::from_millis(1));
            self.socket.set_read_timeout(Some(wait))?;
            match self.receive() {
                Ok(true) => return self.flush(),
                Ok(false) => {}
                // Windows zgłasza tak zamknięty port. Mostek może go zaraz otworzyć.
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error),
            }
            self.endpoint
                .handle_timeout(self.peer, Instant::now())
                .map_err(failed)?;
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        while let Some(packet) = self.endpoint.poll_transmit() {
            self.socket.send(&packet.message)?;
        }
        Ok(())
    }

    /// Jeden datagram. `true`, gdy właśnie skończyło się uzgadnianie kluczy.
    fn receive(&mut self) -> io::Result<bool> {
        let size = match self.socket.recv(&mut self.buffer) {
            Ok(size) => size,
            Err(error) => {
                return match error.kind() {
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Ok(false),
                    _ => Err(error),
                };
            }
        };
        let data = BytesMut::from(&self.buffer[..size]);
        let events = self.endpoint.read(Instant::now(), self.peer, None, data);
        let mut done = false;
        for event in events.map_err(failed)? {
            match event {
                EndpointEvent::HandshakeComplete => done = true,
                EndpointEvent::PeerClosed => return Err(closed()),
                // Mostek niczego tędy nie mówi.
                _ => {}
            }
        }
        Ok(done)
    }

    /// Odbiera pożegnanie mostka. Błąd oznacza koniec strumienia.
    fn poll(&mut self) -> io::Result<()> {
        self.receive()?;
        self.flush()?;
        match self.endpoint.get_connection_state(self.peer) {
            Some(_) => Ok(()),
            None => Err(closed()),
        }
    }

    pub fn send(&mut self, area: &str, lights: &[(u8, Rgb)]) -> io::Result<()> {
        self.poll()?;
        for lights in lights.chunks(FRAME_CHANNELS) {
            let message = message(area, self.sequence, lights);
            self.sequence = self.sequence.wrapping_add(1);
            self.endpoint
                .write(Instant::now(), self.peer, &message)
                .map_err(failed)?;
        }
        self.flush()
    }

    pub fn close(mut self) {
        // Błąd niczego nie zmienia: strefę i tak wyłącza osobne polecenie.
        let _ = self.endpoint.close(Instant::now());
        let _ = self.flush();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    pub const KEY: [u8; 16] = [7; 16];

    #[derive(Debug, PartialEq)]
    pub enum Heard {
        /// Nazwa klucza, którą podał program.
        Hello(Vec<u8>),
        Frame(Vec<u8>),
        Closed,
    }

    /// Druga strona strumienia w tym samym procesie. Po `frames` ramkach raz
    /// kończy rozmowę, a potem przyjmuje następne.
    pub fn bridge(frames: usize) -> (SocketAddr, Receiver<Heard>) {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = socket.local_addr().unwrap();
        let patience = Some(Duration::from_secs(10));
        socket.set_read_timeout(patience).unwrap();
        let server = Arc::new(config("bridge", &KEY, false).unwrap());
        let mut endpoint = Endpoint::new(address, Default::default(), Some(server));
        let (sender, receiver) = channel();
        thread::spawn(move || {
            let mut buffer = [0; 2048];
            let mut left = frames;
            while let Ok((size, peer)) = socket.recv_from(&mut buffer) {
                let data = BytesMut::from(&buffer[..size]);
                let events = endpoint.read(Instant::now(), peer, None, data);
                for event in events.unwrap_or_default() {
                    let heard = match event {
                        EndpointEvent::HandshakeComplete => {
                            let state = endpoint.get_connection_state(peer).unwrap();
                            Heard::Hello(state.identity_hint.clone())
                        }
                        EndpointEvent::ApplicationData(data) => {
                            left -= 1;
                            Heard::Frame(data.to_vec())
                        }
                        _ => Heard::Closed,
                    };
                    let _ = sender.send(heard);
                }
                if left == 0 {
                    endpoint.close(Instant::now()).unwrap();
                    left = usize::MAX;
                }
                while let Some(packet) = endpoint.poll_transmit() {
                    let _ = socket.send_to(&packet.message, peer);
                }
            }
        });
        (address, receiver)
    }

    const AREA: &str = "1a8d99cc-967b-44f2-9202-43f976c0fa6b";

    #[test]
    fn a_frame_has_the_documented_bytes() {
        let lights = [(0, Rgb(255, 0, 1)), (7, Rgb(0, 128, 0))];
        let frame = message(AREA, 9, &lights);
        assert_eq!(frame[..16], *b"HueStream\x02\x00\x09\x00\x00\x00\x00");
        assert_eq!(frame[16..52], *AREA.as_bytes());
        assert_eq!(
            frame[52..],
            [0, 255, 255, 0, 0, 1, 1, 7, 0, 0, 128, 128, 0, 0]
        );
    }

    #[test]
    fn frames_arrive_encrypted_with_the_shared_key_and_then_a_farewell() {
        let (address, heard) = bridge(usize::MAX);
        let mut stream = Stream::connect(address, "app", &KEY).unwrap();
        // Dwadzieścia jeden kanałów nie mieści się w jednej ramce.
        let lights: Vec<_> = (0..21).map(|channel| (channel, Rgb(1, 2, 3))).collect();
        stream.send(AREA, &lights).unwrap();
        let wait = Duration::from_secs(5);
        let hello = Heard::Hello(b"app".to_vec());
        assert_eq!(heard.recv_timeout(wait).unwrap(), hello);
        let first = Heard::Frame(message(AREA, 0, &lights[..20]));
        assert_eq!(heard.recv_timeout(wait).unwrap(), first);
        let second = Heard::Frame(message(AREA, 1, &lights[20..]));
        assert_eq!(heard.recv_timeout(wait).unwrap(), second);
        stream.close();
        assert_eq!(heard.recv_timeout(wait).unwrap(), Heard::Closed);
    }

    #[test]
    fn another_key_is_refused() {
        let (address, heard) = bridge(usize::MAX);
        assert!(Stream::connect(address, "app", &[8; 16]).is_err());
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn a_farewell_from_the_bridge_ends_the_stream() {
        let (address, heard) = bridge(1);
        let mut stream = Stream::connect(address, "app", &KEY).unwrap();
        let mut result = stream.send(AREA, &[(0, Rgb(1, 1, 1))]);
        heard.recv_timeout(Duration::from_secs(5)).unwrap();
        for _ in 0..100 {
            if result.is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
            result = stream.send(AREA, &[(0, Rgb(1, 1, 1))]);
        }
        panic!("the stream is still open");
    }
}
