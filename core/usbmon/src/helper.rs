//! Zlecenie dla pomocnika i pętla, która przepisuje zdarzenia do potoku.
//!
//! Pomocnik zna trzy strumienie i niczego więcej nie otwiera na życzenie:
//! - wejście: nic w nim nie płynie, a jego zamknięcie albo dowolny bajt kończy
//!   nagrywanie,
//! - wyjście: gotowy pcap,
//! - błędy: wiersze `lost N` z liczbą zgubionych zdarzeń i powód odmowy.
//!
//! Potoki nie blokują. Gdy NGineHub nie nadąża, zdarzenia czekają
//! w ograniczonej pamięci, a potem przepadają i są policzone.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

use crate::device::{Device, LAST_ADDRESS, Model, is_port};
use crate::recorder::{Recorder, Source};

/// Kody zakończenia. 126 i 127 należą do `pkexec`, a 101 do Rusta.
pub mod code {
    pub const DONE: i32 = 0;
    /// Uruchomiono nas inaczej niż przez `pkexec`.
    pub const REFUSED: i32 = 10;
    pub const ARGUMENTS: i32 = 11;
    /// Urządzenia nie ma albo jest już inne.
    pub const GONE: i32 = 12;
    pub const MODULE: i32 = 13;
    pub const OPEN: i32 = 14;
    pub const TIME: i32 = 15;
    pub const SIZE: i32 = 16;
    pub const FAILED: i32 = 17;
}

/// Bezpiecznik samego pomocnika. NGineHub ma własne, krótsze limity.
pub const LIMITS: Limits = Limits {
    time: Duration::from_secs(15 * 60),
    bytes: 512 << 20,
    queue: 4 << 20,
};

/// Co tyle najrzadziej sprawdzamy urządzenie i proces nadrzędny.
const TICK: Duration = Duration::from_millis(100);
/// Przy małym ruchu zbieramy zdarzenia tyle czasu, zamiast budzić się na każde.
const PAUSE: Duration = Duration::from_millis(4);
const CALM: usize = 64;
/// Tyle ma NGineHub na odebranie reszty po odłączeniu urządzenia lub limicie.
const FAREWELL: Duration = Duration::from_millis(500);

/// Całe zlecenie. Żadnych ścieżek, poleceń ani opcji: pomocnik sam sprawdza
/// w sysfs, czy pod tym adresem jest dokładnie to urządzenie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// Czy wolno załadować moduł. Osobne słowo, bo polkit pyta wtedy inaczej.
    pub load: bool,
    pub port: String,
    pub bus: u16,
    pub address: u8,
    pub model: Model,
}

impl Order {
    pub fn new(device: &Device, load: bool) -> Self {
        Self {
            load,
            port: device.port.clone(),
            bus: device.bus,
            address: device.address,
            model: device.model,
        }
    }

    pub fn arguments(&self) -> [String; 5] {
        let Model { vid, pid, revision } = self.model;
        [
            if self.load { "load" } else { "record" }.into(),
            self.port.clone(),
            self.bus.to_string(),
            self.address.to_string(),
            format!("{vid:04x}:{pid:04x}:{revision:04x}"),
        ]
    }

    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let mut given = Vec::new();
        for argument in arguments {
            // Nie czytamy dalej, niż trzeba, żeby odmówić.
            if given.len() == 5 || argument.len() > 64 {
                return None;
            }
            given.push(argument.into_string().ok()?);
        }
        let [action, port, bus, address, model] = &given[..] else {
            return None;
        };
        let mut numbers = model.split(':').map(|part| u16::from_str_radix(part, 16));
        let order = Self {
            load: action == "load",
            port: port.clone(),
            bus: bus.parse().ok()?,
            address: address.parse().ok()?,
            model: Model {
                vid: numbers.next()?.ok()?,
                pid: numbers.next()?.ok()?,
                revision: numbers.next()?.ok()?,
            },
        };
        let sound = is_port(port)
            && port.split('-').next() == Some(bus)
            && (1..=LAST_ADDRESS).contains(&order.address);
        // Jest tylko jeden poprawny zapis. Wszystko inne to nie nasze zlecenie.
        (sound && order.arguments()[..] == given[..]).then_some(order)
    }

    pub fn matches(&self, device: &Device) -> bool {
        *self == Self::new(device, self.load)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    /// Bajty przekazane dalej.
    pub bytes: u64,
    /// Najwięcej pamięci na dane, których nikt jeszcze nie odebrał.
    pub queue: usize,
}

pub struct Streams {
    pub control: File,
    pub output: File,
    pub status: File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Druga strona już nas nie potrzebuje albo nie żyje.
    Closed,
    Gone,
    TimeLimit,
    SizeLimit,
    Failed,
}

impl End {
    pub fn code(self) -> i32 {
        match self {
            Self::Closed => code::DONE,
            Self::Gone => code::GONE,
            Self::TimeLimit => code::TIME,
            Self::SizeLimit => code::SIZE,
            Self::Failed => code::FAILED,
        }
    }
}

struct Outbox {
    data: Vec<u8>,
    sent: usize,
    total: u64,
}

impl Outbox {
    fn waiting(&self) -> usize {
        self.data.len() - self.sent
    }

    /// Oddaje tyle, ile zmieści potok. Błąd oznacza, że nikt nie czyta.
    fn flush(&mut self, mut output: &File) -> io::Result<()> {
        while self.waiting() > 0 {
            match output.write(&self.data[self.sent..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(length) => {
                    self.sent += length;
                    self.total += length as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        if self.waiting() == 0 {
            self.data.clear();
            self.sent = 0;
        } else if self.sent > 1 << 20 {
            self.data.drain(..self.sent);
            self.sent = 0;
        }
        Ok(())
    }
}

fn poll(fds: &mut [libc::pollfd], wait: Duration) -> io::Result<()> {
    // Zaokrąglamy w górę, żeby ułamek milisekundy nie zamienił się w pętlę.
    let wait = wait.as_micros().div_ceil(1000).min(1000) as i32;
    // SAFETY: tablica żyje do końca wywołania i ma podaną długość.
    let result = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait) };
    if result < 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
        fds.iter_mut().for_each(|fd| fd.revents = 0);
    }
    Ok(())
}

fn wanted(fd: RawFd, events: i16) -> libc::pollfd {
    libc::pollfd {
        fd,
        events,
        revents: 0,
    }
}

pub fn unblock(file: &File) -> io::Result<()> {
    // SAFETY: zmieniamy tylko flagi własnego, otwartego deskryptora.
    let done = unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        flags >= 0 && libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0
    };
    if done {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn parent() -> libc::pid_t {
    // SAFETY: funkcja nie ma warunków i zawsze się udaje.
    unsafe { libc::getppid() }
}

/// Nagrywa, aż druga strona zamknie wejście, urządzenie zniknie albo skończy
/// się limit. Zwraca też liczbę zgubionych zdarzeń.
pub fn stream(
    recorder: &mut Recorder<impl Source>,
    streams: &Streams,
    limits: &Limits,
) -> (End, u64) {
    let mut outbox = Outbox {
        data: recorder.opening(),
        sent: 0,
        total: 0,
    };
    let mut lost = 0;
    let ready = unblock(&streams.output).and_then(|()| unblock(&streams.status));
    let end = match ready {
        Ok(()) => pump(recorder, streams, limits, &mut outbox, &mut lost),
        Err(_) => End::Failed,
    };
    // Odłączenie i limity to dobre nagrania, więc oddajemy resztę. Po
    // zamknięciu wejścia nikt już na nią nie czeka.
    let until = Instant::now() + FAREWELL;
    while end != End::Closed && outbox.flush(&streams.output).is_ok() && outbox.waiting() > 0 {
        let left = until.saturating_duration_since(Instant::now());
        let mut fds = [
            wanted(streams.control.as_raw_fd(), libc::POLLIN),
            wanted(streams.output.as_raw_fd(), libc::POLLOUT),
        ];
        if left.is_zero() || poll(&mut fds, left).is_err() || fds[0].revents != 0 {
            break;
        }
    }
    let _ = report(&streams.status, lost);
    (end, lost)
}

fn report(mut status: &File, lost: u64) -> io::Result<()> {
    // Krótki wiersz wchodzi do potoku w całości albo wcale.
    status
        .write(format!("lost {lost}\n").as_bytes())
        .map(|_| ())
}

fn pump(
    recorder: &mut Recorder<impl Source>,
    streams: &Streams,
    limits: &Limits,
    outbox: &mut Outbox,
    lost: &mut u64,
) -> End {
    let start = Instant::now();
    let family = parent();
    let (mut resume, mut checked, mut told) = (start, start, None);
    loop {
        if outbox.flush(&streams.output).is_err() {
            return End::Closed;
        }
        let now = Instant::now();
        let left = limits.time.saturating_sub(now - start);
        if left.is_zero() {
            return End::TimeLimit;
        }
        let pause = resume.saturating_duration_since(now);
        let wait = if pause.is_zero() { TICK } else { pause };
        let room_wanted = if outbox.waiting() > 0 {
            libc::POLLOUT
        } else {
            0
        };
        let mut fds = [
            wanted(streams.control.as_raw_fd(), libc::POLLIN),
            wanted(streams.output.as_raw_fd(), room_wanted),
            // Ujemny deskryptor `poll` pomija.
            wanted(
                if pause.is_zero() {
                    recorder.fd().as_raw_fd()
                } else {
                    -1
                },
                libc::POLLIN,
            ),
        ];
        if poll(&mut fds, wait.min(left)).is_err() {
            return End::Failed;
        }
        let broken = libc::POLLERR | libc::POLLHUP | libc::POLLNVAL;
        if fds[0].revents != 0 || fds[1].revents & broken != 0 {
            return End::Closed;
        }
        if fds[2].revents != 0 {
            let room = limits.queue.saturating_sub(outbox.waiting());
            let Ok(batch) = recorder.collect(&mut outbox.data, room) else {
                return End::Failed;
            };
            *lost += batch.lost;
            if batch.gone {
                return End::Gone;
            }
            if batch.seen == 0 && fds[2].revents & broken != 0 {
                return End::Failed;
            }
            if batch.seen < CALM {
                resume = Instant::now() + PAUSE;
            }
            if outbox.total + outbox.waiting() as u64 > limits.bytes {
                return End::SizeLimit;
            }
        }
        if checked.elapsed() >= TICK {
            checked = Instant::now();
            if !recorder.is_here() {
                return End::Gone;
            }
            // Zamknięte wejście wystarcza. To drugie zabezpieczenie, gdyby jego
            // kopię trzymał inny proces.
            if parent() != family {
                return End::Closed;
            }
            if told != Some(*lost) && report(&streams.status, *lost).is_ok() {
                told = Some(*lost);
            }
        }
    }
}

#[cfg(test)]
mod tests;
