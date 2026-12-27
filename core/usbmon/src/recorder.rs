//! Odbiór zdarzeń z jądra. Jedna porcja to wszystko, co czeka w buforze.
//! Przechodzi dalej dopiero, gdy po jej odebraniu urządzenie wciąż jest na
//! miejscu, więc zdarzenie następcy pod tym samym adresem nigdy się nie zapisze.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::SystemTime;

use crate::abi::{self, Get, Packet, Stats};
use crate::device::Device;
use crate::filter::{Filter, file_header};

/// Bufor jądra dla naszego odczytu. Tyle przyjmują też starsze jądra. Jedno
/// zdarzenie dostaje najwyżej piątą część.
const RING: usize = 1200 << 10;
const LARGEST: usize = RING / 5;
/// Granice jednej porcji: własnych zdarzeń, ich danych i wszystkich odebranych.
const EVENTS: usize = 512;
const DATA: usize = 512 << 10;
const SEEN: usize = 4096;

/// Skąd biorą się zdarzenia. Dziś każde kosztuje jedno `ioctl`. Gdyby pomiary
/// pokazały, że to za mało, drugie źródło może czytać pierścień przez `mmap`
/// i `MON_IOCX_MFETCH` (`abi::Fetch`), bez zmian w filtrze i pętli.
pub trait Source {
    /// Deskryptor, który `poll` zgłasza jako gotowy, gdy coś czeka.
    fn fd(&self) -> BorrowedFd<'_>;
    /// Zdejmuje jedno zdarzenie bez czekania. Kopiuje najwyżej tyle danych,
    /// ile mieści `data`.
    fn next(&mut self, data: &mut [u8]) -> io::Result<Option<Packet>>;
    /// Stan bufora. Licznik zgubionych zeruje się po odczycie.
    fn stats(&mut self) -> io::Result<Stats>;
    /// Chwila sprzed pierwszego zdarzenia, na zegarze jądra.
    fn since(&self) -> SystemTime;
}

/// Otwarty `/dev/usbmonN`. Każde otwarcie ma własny bufor, więc nie
/// przeszkadzamy innym programom, a zamknięcie wyłącza podsłuch.
pub struct Usbmon(File, SystemTime);

impl Usbmon {
    /// `class` to `/sys/class/usbmon`. Potwierdza, że plik jest urządzeniem
    /// usbmon właściwej magistrali, a nie czymś podłożonym.
    pub fn open(dev: &Path, class: &Path, bus: u16) -> io::Result<Self> {
        // Zero oznacza wszystkie magistrale naraz.
        if bus == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = format!("usbmon{bus}");
        let since = SystemTime::now();
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(dev.join(&name))?;
        let info = file.metadata()?;
        let number = format!("{}:{}", libc::major(info.rdev()), libc::minor(info.rdev()));
        let expected = std::fs::read_to_string(class.join(&name).join("dev"))?;
        if !info.file_type().is_char_device() || expected.trim() != number {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: argumentem jest liczba bajtów. Gdy jądro jej nie przyjmie,
        // zostaje bufor domyślny.
        let _ = unsafe { abi::call(file.as_raw_fd(), abi::SET_RING, RING) };
        Ok(Self(file, since))
    }

    /// Rozmiar bufora, na który zgodziło się jądro.
    pub fn ring(&self) -> io::Result<usize> {
        // SAFETY: to żądanie nie ma argumentu.
        unsafe { abi::call(self.0.as_raw_fd(), abi::RING, 0) }.map(|size| size as usize)
    }
}

impl Source for Usbmon {
    fn fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }

    fn next(&mut self, data: &mut [u8]) -> io::Result<Option<Packet>> {
        let mut packet = Packet::default();
        let mut get = Get {
            header: &mut packet,
            data: data.as_mut_ptr(),
            room: data.len(),
        };
        // SAFETY: jądro zapisuje 64 bajty nagłówka i najwyżej `room` danych.
        let result = unsafe { abi::call(self.0.as_raw_fd(), abi::GET, (&raw mut get).addr()) };
        match result {
            Ok(_) => Ok(Some(packet)),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn stats(&mut self) -> io::Result<Stats> {
        let mut stats = Stats::default();
        // SAFETY: jądro zapisuje obie liczby do struktury na stosie.
        unsafe { abi::call(self.0.as_raw_fd(), abi::STATS, (&raw mut stats).addr()) }?;
        Ok(stats)
    }

    fn since(&self) -> SystemTime {
        self.1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    /// Zdarzenia z całej magistrali.
    pub seen: usize,
    /// Zgubione przez jądro albo z braku miejsca po naszej stronie.
    pub lost: u64,
    /// Urządzenie odłączono. Porcja przepadła i niczego więcej nie będzie.
    pub gone: bool,
}

pub struct Recorder<S> {
    source: S,
    device: Device,
    filter: Filter,
    scratch: Vec<u8>,
    staged: Vec<(Packet, usize)>,
    data: Vec<u8>,
    /// Tyle zdarzeń w buforze jądra mogło powstać przed zgubieniem innych.
    doubt: usize,
}

impl<S: Source> Recorder<S> {
    pub fn new(source: S, device: Device) -> Self {
        Self {
            filter: Filter::new(&device),
            source,
            device,
            scratch: vec![0; LARGEST],
            staged: Vec::new(),
            data: Vec::new(),
            doubt: 0,
        }
    }

    /// Początek strumienia: nagłówek pcap i opisy urządzenia z sysfs.
    pub fn opening(&mut self) -> Vec<u8> {
        let mut out = file_header().to_vec();
        let since = self.source.since();
        self.filter.introduce(&self.device, since, &mut out);
        out
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.source.fd()
    }

    pub fn is_here(&self) -> bool {
        self.device.is_here()
    }

    /// Dopisuje do `out` najwyżej `room` bajtów i nigdy nie czeka. Zdarzenie,
    /// które się nie zmieści, przepada w całości i jest policzone.
    pub fn collect(&mut self, out: &mut Vec<u8>, room: usize) -> io::Result<Batch> {
        self.staged.clear();
        self.data.clear();
        let mut batch = Batch::default();
        while batch.seen < SEEN && self.staged.len() < EVENTS && self.data.len() < DATA {
            let Some(packet) = self.source.next(&mut self.scratch)? else {
                break;
            };
            batch.seen += 1;
            if self.filter.is_own(&packet) {
                let length = (packet.captured as usize).min(self.scratch.len());
                self.data.extend_from_slice(&self.scratch[..length]);
                self.staged.push((packet, length));
            }
        }
        let stats = self.source.stats()?;
        batch.lost = u64::from(stats.dropped);
        if stats.dropped != 0 {
            self.filter.gap();
        }
        // Nie wiadomo, w którym miejscu bufora jest dziura. Niepewna jest więc
        // ta porcja i wszystko, co jeszcze czekało w jądrze.
        let sure = stats.dropped == 0 && self.doubt == 0;
        self.doubt = match stats.dropped {
            0 => self.doubt.saturating_sub(batch.seen),
            _ => stats.queued as usize,
        };
        if !self.device.is_here() {
            batch.gone = true;
            return Ok(batch);
        }
        let end = out.len().saturating_add(room);
        let mut data = &self.data[..];
        for (packet, length) in &self.staged {
            let (own, rest) = data.split_at(*length);
            data = rest;
            if out.len() + Filter::size(own.len()) > end {
                batch.lost += 1;
                self.filter.skipped(packet);
            } else {
                self.filter.write(packet, own, sure, out);
            }
        }
        Ok(batch)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::abi::{PACKET, transfer};
    use crate::device::tests::{COMPOSITE, plug};
    use crate::filter::tests::{event, read, setup};
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;

    /// Potok zamiast urządzenia: 64 bajty nagłówka i dane, jak z jądra.
    pub struct Pipe {
        pub reader: File,
        /// Kolejne odpowiedzi na pytanie o statystyki.
        pub stats: Vec<Stats>,
    }

    pub fn pipe() -> (Pipe, File) {
        let (reader, writer) = io::pipe().unwrap();
        let reader = OwnedFd::from(reader);
        // SAFETY: zmieniamy tylko flagi własnego deskryptora.
        unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        let source = Pipe {
            reader: reader.into(),
            stats: Vec::new(),
        };
        (source, OwnedFd::from(writer).into())
    }

    pub fn send(kernel: &mut File, mut packet: Packet, data: &[u8]) {
        packet.length = packet.length.max(data.len() as u32);
        packet.captured = data.len() as u32;
        kernel
            .write_all(&[&packet.to_bytes()[..], data].concat())
            .unwrap();
    }

    impl Source for Pipe {
        fn fd(&self) -> BorrowedFd<'_> {
            self.reader.as_fd()
        }

        fn next(&mut self, data: &mut [u8]) -> io::Result<Option<Packet>> {
            let mut header = [0; PACKET];
            match self.reader.read(&mut header) {
                Ok(PACKET) => {}
                Ok(0) => return Ok(None),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                other => panic!("{other:?}"),
            }
            let packet = Packet::from_bytes(&header);
            let mut body = vec![0; packet.captured as usize];
            self.reader.read_exact(&mut body).unwrap();
            let length = body.len().min(data.len());
            data[..length].copy_from_slice(&body[..length]);
            Ok(Some(packet))
        }

        fn stats(&mut self) -> io::Result<Stats> {
            Ok(match self.stats.is_empty() {
                true => Stats::default(),
                false => self.stats.remove(0),
            })
        }

        fn since(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH
        }
    }

    fn input(id: u64, address: u8) -> Packet {
        Packet {
            address,
            ..event(b'C', transfer::INTERRUPT, 0x83, id)
        }
    }

    #[test]
    fn events_become_a_stream_that_reads_back_the_same() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        let (source, mut kernel) = pipe();
        let device = Device::open(sys.path(), "1-2").unwrap();
        let mut recorder = Recorder::new(source, device);
        let mut submitted = setup(7, [0x21, 9, 0, 2, 2, 0, 32, 0]);
        submitted.interval = 8;
        submitted.flags = 0x200;
        send(&mut kernel, submitted, &[3; 32]);
        send(&mut kernel, input(8, 10), b"somebody else's words");
        send(&mut kernel, event(b'C', transfer::CONTROL, 0, 7), &[]);
        send(&mut kernel, input(9, 9), &[4; 32]);
        let mut out = Vec::new();
        let batch = recorder.collect(&mut out, 1 << 20).unwrap();
        assert_eq!(
            batch,
            Batch {
                seen: 4,
                lost: 0,
                gone: false
            }
        );
        let found = read(&out);
        let kinds: Vec<_> = found.iter().map(|(packet, ..)| packet.kind).collect();
        assert_eq!(kinds, *b"SCC");
        assert_eq!(found[0].0.id, found[1].0.id);
        let same = Packet {
            id: found[0].0.id,
            length: 32,
            captured: 32,
            ..submitted
        };
        assert_eq!((found[0].0, &found[0].1[..]), (same, &[3; 32][..]));
        assert_eq!(found[2].1, [4; 32]);
        assert!(!out.windows(8).any(|part| part == b"somebody"));
        assert_eq!(recorder.collect(&mut out, 1 << 20).unwrap().seen, 0);
    }

    #[test]
    fn events_after_unplugging_are_not_recorded_even_under_the_same_address() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        let (source, mut kernel) = pipe();
        let device = Device::open(sys.path(), "1-2").unwrap();
        let mut recorder = Recorder::new(source, device);
        send(&mut kernel, input(1, 9), &[4; 32]);
        std::fs::remove_dir_all(sys.path().join("1-2")).unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        send(&mut kernel, input(2, 9), &[5; 32]);
        let mut out = Vec::new();
        assert!(recorder.collect(&mut out, 1 << 20).unwrap().gone);
        assert!(out.is_empty());
    }

    #[test]
    fn lost_events_are_counted_and_nearby_replies_are_not_guessed() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        let (mut source, mut kernel) = pipe();
        source.stats = vec![
            Stats {
                queued: 2,
                dropped: 5,
            },
            Stats::default(),
        ];
        let device = Device::open(sys.path(), "1-2").unwrap();
        let mut recorder = Recorder::new(source, device);
        let ask = |id| setup(id, [0x80, 6, 0, 1, 0, 0, 18, 0]);
        let answer = |id| event(b'C', transfer::CONTROL, 0x80, id);
        let mut round = |id: u64, recorder: &mut Recorder<Pipe>| {
            send(&mut kernel, ask(id), &[]);
            send(&mut kernel, answer(id), &[1; 18]);
            let mut out = Vec::new();
            let batch = recorder.collect(&mut out, 1 << 20).unwrap();
            let found = read(&out);
            assert_eq!(found.len(), 2);
            (batch.lost, found[0].0.id == found[1].0.id)
        };
        assert_eq!(round(1, &mut recorder), (5, false));
        assert_eq!(round(1, &mut recorder), (0, false));
        assert_eq!(round(1, &mut recorder), (0, true));
    }

    #[test]
    fn a_gap_with_no_visible_event_retires_authorisations() {
        for kernel_drop in [false, true] {
            let sys = tempfile::tempdir().unwrap();
            plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
            let (source, mut kernel) = pipe();
            let device = Device::open(sys.path(), "1-2").unwrap();
            let mut recorder = Recorder::new(source, device);
            send(&mut kernel, setup(500, [0x80, 6, 0, 1, 0, 0, 18, 0]), &[]);
            let mut out = Vec::new();
            recorder.collect(&mut out, 1024).unwrap();
            if kernel_drop {
                recorder.source.stats.push(Stats {
                    queued: 0,
                    dropped: 1,
                });
            } else {
                send(&mut kernel, setup(501, [0, 9, 1, 0, 0, 0, 0, 0]), &[]);
            }
            assert_eq!(recorder.collect(&mut out, 0).unwrap().lost, 1);
            send(
                &mut kernel,
                event(b'C', transfer::CONTROL, 0x80, 500),
                &[1; 18],
            );
            send(&mut kernel, input(502, 9), &[4; 32]);
            recorder.collect(&mut out, 1024).unwrap();
            let found = read(&out);
            assert_eq!(found.len(), 3);
            assert_ne!(found[0].0.id, found[1].0.id);
            assert!(found.iter().all(|(_, data, _)| data.is_empty()));
        }
    }

    #[test]
    fn events_without_room_are_dropped_whole_and_counted() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        let (source, mut kernel) = pipe();
        let device = Device::open(sys.path(), "1-2").unwrap();
        let mut recorder = Recorder::new(source, device);
        for id in 0..10 {
            send(&mut kernel, input(id, 9), &[4; 32]);
        }
        let mut out = Vec::new();
        let batch = recorder
            .collect(&mut out, 3 * Filter::size(32) + 5)
            .unwrap();
        assert_eq!((batch.seen, batch.lost), (10, 7));
        assert_eq!(read(&out).len(), 3);
    }

    #[test]
    fn a_flood_is_taken_in_bounded_portions() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        // Zwykły plik nie wymaga bufora potoku wielkości całej porcji.
        use std::io::Seek;
        let mut kernel = tempfile::tempfile().unwrap();
        for id in 0..EVENTS as u64 + 10 {
            send(&mut kernel, input(id, 9), &[4; 32]);
        }
        kernel.rewind().unwrap();
        let source = Pipe {
            reader: kernel,
            stats: Vec::new(),
        };
        let device = Device::open(sys.path(), "1-2").unwrap();
        let mut recorder = Recorder::new(source, device);
        let mut out = Vec::new();
        assert_eq!(recorder.collect(&mut out, 1 << 20).unwrap().seen, EVENTS);
        assert_eq!(recorder.collect(&mut out, 1 << 20).unwrap().seen, 10);
        assert_eq!(read(&out).len(), EVENTS + 10);
    }

    #[test]
    fn only_a_real_usbmon_device_of_one_bus_is_opened() {
        let folder = tempfile::tempdir().unwrap();
        let (dev, class) = (folder.path().join("dev"), folder.path().join("class"));
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::create_dir_all(class.join("usbmon1")).unwrap();
        std::fs::write(class.join("usbmon1/dev"), "1:3\n").unwrap();
        std::fs::write(dev.join("usbmon1"), b"").unwrap();
        let open = |bus| Usbmon::open(&dev, &class, bus).map(|_| ()).unwrap_err();
        assert_eq!(open(0).kind(), io::ErrorKind::InvalidInput);
        assert_eq!(open(1).kind(), io::ErrorKind::InvalidData);
        assert_eq!(open(2).kind(), io::ErrorKind::NotFound);
        std::fs::remove_file(dev.join("usbmon1")).unwrap();
        std::os::unix::fs::symlink("/dev/null", dev.join("usbmon1")).unwrap();
        assert_eq!(open(1).raw_os_error(), Some(libc::ELOOP));
    }

    /// Koszt odbioru, filtra i zapisu bez jądra. Do porównania, gdyby ktoś
    /// chciał dodać `mmap`: `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "Pomiar czasu, a nie sprawdzian"]
    fn benchmark_of_one_event() {
        struct Endless(u64, File);
        impl Source for Endless {
            fn fd(&self) -> BorrowedFd<'_> {
                self.1.as_fd()
            }
            fn next(&mut self, data: &mut [u8]) -> io::Result<Option<Packet>> {
                // Wywołanie jądra tej samej wagi co `MON_IOCX_GETX` z małymi
                // danymi: przejście do jądra i kopia jednej strony lub mniej.
                self.1.read_exact(&mut data[..96])?;
                self.0 += 1;
                let mut packet = input(self.0 / 2, if self.0 % 4 < 2 { 9 } else { 10 });
                packet.kind = if self.0.is_multiple_of(2) { b'S' } else { b'C' };
                (packet.length, packet.captured) = (32, 32);
                Ok(Some(packet))
            }
            fn stats(&mut self) -> io::Result<Stats> {
                Ok(Stats::default())
            }
            fn since(&self) -> SystemTime {
                SystemTime::UNIX_EPOCH
            }
        }
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        let device = Device::open(sys.path(), "1-2").unwrap();
        let source = Endless(0, File::open("/dev/zero").unwrap());
        let mut recorder = Recorder::new(source, device);
        let (mut out, mut seen) = (Vec::new(), 0);
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(2) {
            out.clear();
            seen += recorder.collect(&mut out, 4 << 20).unwrap().seen;
        }
        let each = start.elapsed() / seen as u32;
        eprintln!("{seen} zdarzeń, {each:?} na zdarzenie");
    }
}
