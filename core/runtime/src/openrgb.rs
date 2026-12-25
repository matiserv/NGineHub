//! Klient lokalnego OpenRGB SDK. Protokół 1 wystarcza do sterowania Direct,
//! odczytu bufora kolorów i odtworzenia rozmiaru złączy prywatnej sesji.
//! https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Documentation/OpenRGBSDK.md

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::config::Rgb;

const DEFAULT_PORT: u16 = 6742;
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
const RESIZE_ZONE: u32 = 1000;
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
mod zones;
pub use zones::{has_usb_rgb_board, usb_rgb_board_present};

/// Przygotuj pakiet bez otwierania kontrolerów. Każde uruchomienie serwera
/// niezależnie weryfikuje pliki, również po udanym sprawdzeniu z poziomu UI.
#[cfg(windows)]
pub fn prepare_package() -> Result<(), String> {
    package::executable().map(drop)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Gigabyte,
    Gainward,
}

#[derive(Clone, Copy)]
struct Endpoint {
    address: SocketAddr,
    pid: u32,
}

/// Każdy panel używa wyłącznie własnego procesu z pakietu zweryfikowanego
/// przez NGineHub. Nie dołączamy do już istniejącego serwera OpenRGB.
pub struct Session {
    endpoint: Endpoint,
    #[cfg(windows)]
    _owner: managed::Server,
}

#[derive(Debug)]
pub enum StartError {
    Package,
    Server,
}

impl Session {
    /// Wywoływać poza wątkiem interfejsu po świadomym uruchomieniu detekcji.
    /// Sterownik OpenRGB może zresetować stan kontrolera podczas wykrywania.
    pub fn open(family: Family) -> Result<Self, StartError> {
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
            if family == Family::Gigabyte {
                zones::restore_private_sizes(endpoint).map_err(|why| {
                    eprintln!("OpenRGB ARGB: {why}");
                    StartError::Server
                })?;
            }
            Ok(Self {
                endpoint,
                _owner: server,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = family;
            Err(StartError::Server)
        }
    }

    pub fn discover(&self) -> io::Result<Vec<Controller>> {
        discover_at(self.endpoint)
    }

    /// Sukces potwierdza bufor serwera, protokół nie odczytuje fizycznych diod.
    pub fn set_color(&self, device: &Controller, color: Rgb) -> io::Result<()> {
        self.stream(device)?.set_color(color)
    }

    /// Otwiera jedno połączenie na czas animacji. Właściciel musi zachować sesję.
    /// Po błędzie strumień zamykamy i wymagamy ponownego wyboru kontrolera.
    pub fn stream(&self, device: &Controller) -> io::Result<ColorStream> {
        Client::connect(self.endpoint)?.stream(device)
    }
}

fn discover_at(endpoint: Endpoint) -> io::Result<Vec<Controller>> {
    for attempt in 0..3 {
        match Client::connect(endpoint).and_then(|mut client| client.discover()) {
            Err(error) if error.kind() == ErrorKind::Interrupted && attempt < 2 => {
                std::thread::sleep(Duration::from_millis(80));
            }
            result => return result,
        }
    }
    Err(io::Error::from(ErrorKind::Interrupted))
}

/// Jeden wybór urządzenia i przełączenie trybu na całą animację. Protokół v1
/// nadaje zmienne indeksy, więc weryfikujemy wybrany kontroler przed każdą klatką.
pub struct ColorStream {
    client: Client,
    id: u32,
    device: Controller,
    packet: Vec<u8>,
    first: bool,
    failed: bool,
}

impl ColorStream {
    pub fn set_color(&mut self, color: Rgb) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::from(ErrorKind::NotConnected));
        }
        let result = self.write_frame(color);
        self.failed = result.is_err();
        result
    }

    fn write_frame(&mut self, Rgb(r, g, b): Rgb) -> io::Result<()> {
        self.client.deadline = Instant::now() + TIMEOUT;
        self.client.bytes_left = MAX_TOTAL;
        let before = self.client.details(self.id)?;
        if before.device != self.device {
            return Err(io::Error::from(ErrorKind::NotFound));
        }
        if !before.direct {
            if !self.first {
                // Inny klient przejął sterowanie. Nie walczymy o tryb urządzenia.
                return Err(io::Error::from(ErrorKind::Interrupted));
            }
            self.client.send(self.id, CUSTOM_MODE, &[])?;
            let mode = self.client.details(self.id)?;
            if mode.device != self.device || !mode.direct {
                return Err(io::Error::from(ErrorKind::Unsupported));
            }
        }
        for pixel in self.packet[6..].chunks_exact_mut(4) {
            pixel.copy_from_slice(&[r, g, b, 0]);
        }
        self.client.send(self.id, UPDATE_LEDS, &self.packet)?;
        // W OpenRGB 1.1 aktualizacje trafiają do kolejki kontrolera. Odczyt
        // tym samym połączeniem sprawdza ich obsługę przed zamknięciem gniazda.
        if self.first {
            let after = self.client.details(self.id)?;
            if after.device != self.device || !after.direct || after.colors != self.packet[6..] {
                return Err(invalid());
            }
            self.first = false;
        }
        Ok(())
    }
}

struct Details {
    device: Controller,
    direct: bool,
    colors: Vec<u8>,
    zones: Vec<zones::Zone>,
}

struct Client {
    socket: TcpStream,
    deadline: Instant,
    bytes_left: usize,
}

impl Client {
    fn connect(endpoint: Endpoint) -> io::Result<Self> {
        let address = endpoint.address;
        if address.ip() != Ipv4Addr::LOCALHOST
            || matches!(address.port(), 0 | DEFAULT_PORT)
            || endpoint.pid == 0
        {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        let deadline = Instant::now() + TIMEOUT;
        let socket = TcpStream::connect_timeout(&address, Duration::from_millis(500))?;
        #[cfg(windows)]
        managed::verify_peer(&socket, endpoint.pid)?;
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
        (0..count).map(|id| Ok(self.details(id)?.device)).collect()
    }

    fn details(&mut self, id: u32) -> io::Result<Details> {
        let data = self.request(id, DESCRIPTION, &VERSION.to_le_bytes())?;
        parse_controller(&data, VERSION)
    }

    fn stream(mut self, device: &Controller) -> io::Result<ColorStream> {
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
        if matches.next().is_some() {
            return Err(invalid());
        }
        let size = 6 + 4 * device.leds;
        let mut colors = Vec::with_capacity(size);
        colors.extend((size as u32).to_le_bytes());
        colors.extend((device.leds as u16).to_le_bytes());
        colors.resize(size, 0);
        Ok(ColorStream {
            client: self,
            id,
            device: device.clone(),
            packet: colors,
            first: true,
            failed: false,
        })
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
        if fields.take(4)? != b"ORGB" {
            return Err(invalid());
        }
        let reply_id = fields.u32()?;
        let reply = fields.u32()?;
        if reply == LIST_CHANGED {
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        if reply != command || reply_id != id {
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

// Opisy w starszym sizes.ors mają ten sam układ co odpowiedzi SDK w wersjach 1–5.
fn parse_controller(payload: &[u8], version: u32) -> io::Result<Details> {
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
    let active = data.u32()? as usize;
    let mut direct = false;
    for index in 0..modes {
        let mode = data.string()?;
        // Od v3 dochodzą jasność i jej dwie granice.
        data.take(if version >= 3 { 11 * 4 } else { 8 * 4 })?;
        let per_led = data.u32()? == 1;
        if index == active && per_led && matches!(mode, "Direct" | "Custom" | "Static") {
            direct = true;
        }
        let colors = data.count()?;
        data.take(colors * 4)?;
    }
    let mut zones = Vec::new();
    let zone_count = data.count()?;
    if zone_count > 1024 {
        return Err(invalid());
    }
    for _ in 0..zone_count {
        zones.push(zones::Zone {
            name: data.string()?.to_owned(),
            kind: data.u32()?,
            min: data.u32()?,
            max: data.u32()?,
            count: data.u32()?,
        });
        let matrix_bytes = data.count()?;
        data.take(matrix_bytes)?;
        if version >= 4 {
            for _ in 0..data.count()? {
                data.string()?;
                data.take(3 * 4)?;
            }
        }
        if version >= 5 {
            data.u32()?; // flagi strefy
        }
    }
    let leds = data.count()?;
    if leds > MAX_LEDS {
        return Err(invalid());
    }
    for _ in 0..leds {
        data.string()?;
        data.u32()?;
    }
    if data.count()? != leds {
        return Err(invalid());
    }
    let colors = data.take(leds * 4)?.to_vec();
    if version >= 5 {
        for _ in 0..data.count()? {
            data.string()?;
        }
        data.u32()?; // flagi kontrolera
    }
    if !data.0.is_empty() {
        return Err(invalid());
    }
    Ok(Details {
        device: Controller {
            vendor,
            name,
            location,
            kind,
            leds,
        },
        direct,
        colors,
        zones,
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
        data.extend([0; 32]);
        data.extend(1u32.to_le_bytes()); // MODE_COLORS_PER_LED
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
        let endpoint = Endpoint {
            address,
            pid: std::process::id(),
        };
        (Client::connect(endpoint).unwrap(), job)
    }

    fn report(socket: &mut TcpStream, id: u32, device: &Controller) {
        report_data(socket, id, &description(device));
    }

    fn report_data(socket: &mut TcpStream, id: u32, data: &[u8]) {
        expect(socket, id, 1, &[1, 0, 0, 0]);
        socket.write_all(&frame(id, 1, data)).unwrap();
    }

    #[test]
    fn disallows_default_port_and_non_local_addresses() {
        for address in [
            SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_PORT)),
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, 15300)),
        ] {
            let result = Client::connect(Endpoint {
                address,
                pid: std::process::id(),
            });
            assert_eq!(result.err().unwrap().kind(), ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn rechecks_identity_and_writes_only_the_selected_controller() {
        let (client, job) = server(|socket| {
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
            let mut off = description(&example());
            let index = off.windows(6).position(|name| name == b"Direct").unwrap();
            off[index..index + 6].copy_from_slice(b"Effect");
            report_data(socket, 1, &off);
            expect(socket, 1, 1100, &[]);
            report(socket, 1, &example());
            expect(
                socket,
                1,
                1050,
                &[14, 0, 0, 0, 2, 0, 23, 45, 67, 0, 23, 45, 67, 0],
            );
            let mut updated = description(&example());
            let len = updated.len();
            updated[len - 8..].copy_from_slice(&[23, 45, 67, 0, 23, 45, 67, 0]);
            report_data(socket, 1, &updated);
            // Następna klatka tym samym gniazdem, bez ponownego ustawienia trybu.
            report_data(socket, 1, &updated);
            expect(
                socket,
                1,
                1050,
                &[14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 1, 2, 3, 0],
            );
            expect(socket, 1, 1, &[1, 0, 0, 0]);
            socket.write_all(&frame(0, 100, &[])).unwrap();
            assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        });
        let mut stream = client.stream(&example()).unwrap();
        stream.set_color(Rgb(23, 45, 67)).unwrap();
        stream.set_color(Rgb(1, 2, 3)).unwrap();
        assert_eq!(
            stream.set_color(Rgb(4, 5, 6)).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        assert!(stream.set_color(Rgb(4, 5, 6)).is_err());
        drop(stream);
        job.join().unwrap();
    }

    #[test]
    fn does_not_report_success_when_the_server_ignored_the_first_color() {
        let (client, job) = server(|socket| {
            expect(socket, 0, 0, &[]);
            socket.write_all(&frame(0, 0, &[1, 0, 0, 0])).unwrap();
            report(socket, 0, &example());
            report(socket, 0, &example());
            expect(
                socket,
                0,
                1050,
                &[14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 1, 2, 3, 0],
            );
            report(socket, 0, &example());
        });
        let mut stream = client.stream(&example()).unwrap();
        assert!(stream.set_color(Rgb(1, 2, 3)).is_err());
        job.join().unwrap();
    }

    #[test]
    fn duplicate_or_changed_identity_prevents_both_write_commands() {
        for duplicate in [false, true] {
            let (client, job) = server(move |socket| {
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
            let sent = client
                .stream(&example())
                .and_then(|mut s| s.set_color(Rgb(1, 2, 3)));
            assert!(sent.is_err());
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
        assert_eq!(parse_controller(&data, VERSION).unwrap().device, example());
        for len in 4..data.len() {
            data[..4].copy_from_slice(&(len as u32).to_le_bytes());
            assert!(
                parse_controller(&data[..len], VERSION).is_err(),
                "offset {len}"
            );
        }
    }
}
