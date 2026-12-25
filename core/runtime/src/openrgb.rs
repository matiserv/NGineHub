//! Klient lokalnego OpenRGB SDK. Protokół 1 wystarcza do odczytu producenta
//! i wysłania koloru. Nie instaluje sterowników i nie zapisuje profili.
//! https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Documentation/OpenRGBSDK.md

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::config::Rgb;

const ENDPOINT: SocketAddr = SocketAddr::V4(std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, 6742));
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_CONTROLLERS: u32 = 64;
const MAX_LEDS: usize = 8192;
const MAX_PACKET: usize = 1024 * 1024;
const MAX_TOTAL: usize = 4 * MAX_PACKET;
const VERSION: u32 = 1;

// Jedyny obsługiwany podzbiór poleceń OpenRGB.
const COUNT: u32 = 0;
const DESCRIPTION: u32 = 1;
const NEGOTIATE: u32 = 40;
const CLIENT_NAME: u32 = 50;
const LIST_CHANGED: u32 = 100;
const UPDATE_LEDS: u32 = 1050;
const CUSTOM_MODE: u32 = 1100;

/// Indeksy v1 są zmienne, dlatego nie przechowujemy ich między połączeniami.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Controller {
    pub vendor: String,
    pub name: String,
    pub location: String,
    pub kind: u32,
    pub leds: usize,
}

#[cfg(windows)]
mod managed;
#[cfg(windows)]
mod package;
#[cfg(windows)]
pub mod pawnio;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Gigabyte,
    Gainward,
}

/// Każdy panel trzyma sesję tylko do zamknięcia. Zastanego serwera nigdy
/// nie wyłączamy, a prywatny proces żyje tak długo, jak jego ostatni klient.
pub struct Session {
    endpoint: SocketAddr,
    #[cfg(windows)]
    _owner: Option<managed::Server>,
}

#[derive(Debug)]
pub enum StartError {
    Package,
    Server,
}

impl Session {
    /// Wywoływać poza wątkiem interfejsu. Otwarcie nie zmienia koloru.
    pub fn open(family: Family) -> Result<Self, StartError> {
        if Client::connect(ENDPOINT).is_ok() {
            return Ok(Self {
                endpoint: ENDPOINT,
                #[cfg(windows)]
                _owner: None,
            });
        }
        #[cfg(windows)]
        {
            let path = package::executable().map_err(|why| {
                eprintln!("OpenRGB: {why}");
                StartError::Package
            })?;
            let (endpoint, server) = managed::start(&path, Some(family)).map_err(|why| {
                eprintln!("OpenRGB: {why}");
                StartError::Server
            })?;
            Ok(Self {
                endpoint,
                _owner: Some(server),
            })
        }
        #[cfg(not(windows))]
        {
            let _ = family;
            Err(StartError::Server)
        }
    }

    pub fn discover(&self) -> io::Result<Vec<Controller>> {
        Client::connect(self.endpoint)?.discover()
    }

    /// Sukces oznacza wysłanie poleceń, protokół nie potwierdza stanu diod.
    pub fn set_color(&self, device: &Controller, color: Rgb) -> io::Result<()> {
        Client::connect(self.endpoint)?.set_color(device, color)
    }
}

struct Client {
    socket: TcpStream,
    deadline: Instant,
    bytes_left: usize,
}

impl Client {
    fn connect(address: SocketAddr) -> io::Result<Self> {
        let deadline = Instant::now() + TIMEOUT;
        let socket = TcpStream::connect_timeout(&address, Duration::from_millis(500))?;
        socket.set_nodelay(true)?;
        let mut client = Self {
            socket,
            deadline,
            bytes_left: MAX_TOTAL,
        };
        let version = client.number(NEGOTIATE, &VERSION.to_le_bytes())?;
        if version < VERSION {
            return Err(io::Error::from(ErrorKind::Unsupported));
        }
        client.send(0, CLIENT_NAME, b"NGineHub\0")?;
        Ok(client)
    }

    fn discover(&mut self) -> io::Result<Vec<Controller>> {
        let count = self.number(COUNT, &[])?;
        if count > MAX_CONTROLLERS {
            return Err(invalid());
        }
        (0..count).map(|id| self.controller(id)).collect()
    }

    fn controller(&mut self, id: u32) -> io::Result<Controller> {
        let data = self.request(id, DESCRIPTION, &VERSION.to_le_bytes())?;
        parse_controller(&data)
    }

    fn set_color(&mut self, device: &Controller, Rgb(r, g, b): Rgb) -> io::Result<()> {
        if !(1..=MAX_LEDS).contains(&device.leds) || device.name.trim().is_empty() {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        let devices = self.discover()?;
        let mut matches = devices
            .iter()
            .enumerate()
            .filter(|(_, other)| *other == device);
        let Some((index, _)) = matches.next() else {
            return Err(io::Error::from(ErrorKind::NotFound));
        };
        let id = index as u32;
        // Dwa takie same urządzenia bez rozróżnialnej lokalizacji są niejednoznaczne.
        // Ostatni odczyt wykrywa też zmianę kolejności w trakcie skanowania.
        if matches.next().is_some() || self.controller(id)? != *device {
            return Err(invalid());
        }
        let size = 6 + 4 * device.leds;
        let mut colors = Vec::with_capacity(size);
        colors.extend((size as u32).to_le_bytes());
        colors.extend((device.leds as u16).to_le_bytes());
        for _ in 0..device.leds {
            colors.extend([r, g, b, 0]);
        }
        self.send(id, CUSTOM_MODE, &[])?;
        self.send(id, UPDATE_LEDS, &colors)
    }

    fn number(&mut self, command: u32, payload: &[u8]) -> io::Result<u32> {
        let reply = self.request(0, command, payload)?;
        Ok(u32::from_le_bytes(reply.try_into().map_err(|_| invalid())?))
    }

    fn request(&mut self, id: u32, command: u32, payload: &[u8]) -> io::Result<Vec<u8>> {
        self.send(id, command, payload)?;
        let mut header = [0; 16];
        self.read(&mut header)?;
        let mut fields = Data(&header);
        if fields.take(4)? != b"ORGB" || fields.u32()? != id {
            return Err(invalid());
        }
        let reply = fields.u32()?;
        if reply == LIST_CHANGED {
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        if reply != command {
            return Err(invalid());
        }
        let size = fields.u32()? as usize;
        if size > MAX_PACKET || size > self.bytes_left {
            return Err(invalid());
        }
        self.bytes_left -= size;
        let mut response = vec![0; size];
        self.read(&mut response)?;
        Ok(response)
    }

    // Jeden budżet czasu na całą operację, również dla odpowiedzi w kawałkach.
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| io::Error::from(ErrorKind::TimedOut))
    }

    fn read(&mut self, mut bytes: &mut [u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            self.socket.set_read_timeout(Some(self.remaining()?))?;
            let read = self.socket.read(bytes)?;
            if read == 0 {
                return Err(io::Error::from(ErrorKind::UnexpectedEof));
            }
            bytes = &mut bytes[read..];
        }
        Ok(())
    }

    fn send(&mut self, id: u32, command: u32, payload: &[u8]) -> io::Result<()> {
        let mut packet = Vec::with_capacity(16 + payload.len());
        packet.extend(b"ORGB");
        packet.extend(id.to_le_bytes());
        packet.extend(command.to_le_bytes());
        packet.extend((payload.len() as u32).to_le_bytes());
        packet.extend(payload);
        let mut bytes = &packet[..];
        while !bytes.is_empty() {
            self.socket.set_write_timeout(Some(self.remaining()?))?;
            let written = self.socket.write(bytes)?;
            if written == 0 {
                return Err(io::Error::from(ErrorKind::WriteZero));
            }
            bytes = &bytes[written..];
        }
        Ok(())
    }
}

fn invalid() -> io::Error {
    io::Error::from(ErrorKind::InvalidData)
}

/// Czytnik pól o rozmiarach podanych przez serwer. Pomijane pola nie wymagają alokacji.
struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn take(&mut self, bytes: usize) -> io::Result<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(bytes).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(part)
    }

    fn count(&mut self) -> io::Result<usize> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| invalid())?) as usize)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| invalid())?,
        ))
    }

    fn string(&mut self) -> io::Result<&'a str> {
        let size = self.count()?;
        let text = self.take(size)?.strip_suffix(&[0]).ok_or_else(invalid)?;
        if text.contains(&0) || text.len() > 4096 {
            return Err(invalid());
        }
        std::str::from_utf8(text).map_err(|_| invalid())
    }
}

fn parse_controller(payload: &[u8]) -> io::Result<Controller> {
    let mut data = Data(payload);
    if data.u32()? as usize != payload.len() {
        return Err(invalid());
    }
    let kind = data.u32()?;
    let name = data.string()?.to_owned();
    let vendor = data.string()?.to_owned();
    data.string()?; // opis
    data.string()?; // wersja
    data.string()?; // numer seryjny
    let location = data.string()?.to_owned();

    let modes = data.count()?;
    data.u32()?; // aktywny tryb
    for _ in 0..modes {
        data.string()?;
        // W v1: wartość, flagi, cztery granice, prędkość, kierunek, tryb koloru.
        data.take(9 * 4)?;
        let colors = data.count()?;
        data.take(colors * 4)?;
    }
    for _ in 0..data.count()? {
        data.string()?;
        data.take(4 * 4)?; // typ strefy, minimum, maksimum, liczba diod
        let matrix_bytes = data.count()?;
        data.take(matrix_bytes)?;
    }
    let leds = data.count()?;
    if leds > MAX_LEDS {
        return Err(invalid());
    }
    for _ in 0..leds {
        data.string()?;
        data.u32()?;
    }
    let colors = data.count()?;
    data.take(colors * 4)?;
    if colors != leds || !data.0.is_empty() {
        return Err(invalid());
    }
    Ok(Controller {
        vendor,
        name,
        location,
        kind,
        leds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn example() -> Controller {
        Controller {
            vendor: "Gigabyte".into(),
            name: "Board".into(),
            location: "USB: 1".into(),
            kind: 0,
            leds: 2,
        }
    }

    fn text(packet: &mut Vec<u8>, value: &str) {
        packet.extend(((value.len() + 1) as u16).to_le_bytes());
        packet.extend(value.bytes());
        packet.push(0);
    }

    fn description(device: &Controller) -> Vec<u8> {
        let mut data = vec![0; 4];
        data.extend(device.kind.to_le_bytes());
        for value in [
            &device.name[..],
            &device.vendor,
            "",
            "1",
            "serial",
            &device.location,
        ] {
            text(&mut data, value);
        }
        data.extend([1, 0, 0, 0, 0, 0]); // jeden aktywny tryb
        text(&mut data, "Direct");
        data.extend([0; 36]);
        data.extend([1, 0, 8, 7, 6, 0]); // jeden kolor trybu
        data.extend([1, 0]); // jedna strefa
        text(&mut data, "Matrix");
        data.extend([0; 16]);
        data.extend([12, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        data.extend((device.leds as u16).to_le_bytes());
        for i in 0..device.leds {
            text(&mut data, "LED");
            data.extend((i as u32).to_le_bytes());
        }
        data.extend((device.leds as u16).to_le_bytes());
        data.extend(vec![0; 4 * device.leds]);
        let size = data.len() as u32;
        data[..4].copy_from_slice(&size.to_le_bytes());
        data
    }

    fn frame(id: u32, command: u32, payload: &[u8]) -> Vec<u8> {
        let mut bytes = b"ORGB".to_vec();
        for field in [id, command, payload.len() as u32] {
            bytes.extend(field.to_le_bytes());
        }
        bytes.extend(payload);
        bytes
    }

    fn expect(socket: &mut TcpStream, id: u32, command: u32, payload: &[u8]) {
        let expected = frame(id, command, payload);
        let mut actual = vec![0; expected.len()];
        socket.read_exact(&mut actual).unwrap();
        assert_eq!(actual, expected);
    }

    fn server(
        script: impl FnOnce(&mut TcpStream) + Send + 'static,
    ) -> (Client, thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let job = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(TIMEOUT)).unwrap();
            socket.set_write_timeout(Some(TIMEOUT)).unwrap();
            expect(&mut socket, 0, 40, &[1, 0, 0, 0]);
            socket.write_all(&frame(0, 40, &[6, 0, 0, 0])).unwrap();
            expect(&mut socket, 0, 50, b"NGineHub\0");
            script(&mut socket);
        });
        (Client::connect(address).unwrap(), job)
    }

    fn report(socket: &mut TcpStream, id: u32, device: &Controller) {
        expect(socket, id, 1, &[1, 0, 0, 0]);
        socket
            .write_all(&frame(id, 1, &description(device)))
            .unwrap();
    }

    #[test]
    fn rechecks_identity_and_writes_only_the_selected_controller() {
        let (mut client, job) = server(|socket| {
            expect(socket, 0, 0, &[]);
            socket.write_all(&frame(0, 0, &[2, 0, 0, 0])).unwrap();
            report(
                socket,
                0,
                &Controller {
                    location: "USB: 2".into(),
                    ..example()
                },
            );
            report(socket, 1, &example());
            report(socket, 1, &example());
            expect(socket, 1, 1100, &[]);
            expect(
                socket,
                1,
                1050,
                &[14, 0, 0, 0, 2, 0, 23, 45, 67, 0, 23, 45, 67, 0],
            );
        });
        client.set_color(&example(), Rgb(23, 45, 67)).unwrap();
        job.join().unwrap();
    }

    #[test]
    fn duplicate_or_changed_identity_prevents_both_write_commands() {
        for duplicate in [false, true] {
            let (mut client, job) = server(move |socket| {
                expect(socket, 0, 0, &[]);
                let count = if duplicate { 2 } else { 1 };
                socket.write_all(&frame(0, 0, &[count, 0, 0, 0])).unwrap();
                report(socket, 0, &example());
                if duplicate {
                    report(socket, 1, &example());
                } else {
                    report(
                        socket,
                        0,
                        &Controller {
                            leds: 3,
                            ..example()
                        },
                    );
                }
                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
            });
            assert!(client.set_color(&example(), Rgb(1, 2, 3)).is_err());
            drop(client);
            job.join().unwrap();
        }
    }

    #[test]
    fn rejects_bad_headers_changes_and_oversized_packets_before_reading_payload() {
        let mut oversized = frame(0, 0, &[]);
        oversized[12..].copy_from_slice(&u32::MAX.to_le_bytes());
        for packet in [
            oversized,
            vec![0; 16],
            frame(0, 100, &[]),
            frame(0, 0, &[65, 0, 0, 0]),
        ] {
            let (mut client, job) = server(move |socket| {
                expect(socket, 0, 0, &[]);
                socket.write_all(&packet).unwrap();
            });
            assert!(client.discover().is_err());
            job.join().unwrap();
        }
    }

    #[test]
    fn every_truncation_of_controller_data_is_rejected() {
        let mut data = description(&example());
        assert_eq!(parse_controller(&data).unwrap(), example());
        for len in 4..data.len() {
            data[..4].copy_from_slice(&(len as u32).to_le_bytes());
            assert!(parse_controller(&data[..len]).is_err(), "offset {len}");
        }
    }
}
