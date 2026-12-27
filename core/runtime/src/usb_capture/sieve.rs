//! Pierwsze sito: ze strumienia pcap wybiera całe pakiety jednego urządzenia.
//! Zna tylko długość i adres pakietu. Znaczenie danych, prywatność i format
//! raportu należą do wspólnego parsera nagrań.

use super::pcap::{FILE_HEADER, LINK_USBMON, LINK_USBPCAP, LONGEST, RECORD_HEADER, file_header};

/// Numer wspólny dla USBPcap i usbmon.
const ISOCHRONOUS: u8 = 0;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Piece<'a> {
    /// Początek nagrania: system zaczął przechwytywać.
    Header(&'a [u8]),
    Packet(&'a [u8]),
    /// Dźwięk albo obraz. Treści nie zatrzymujemy, bo może to być głos.
    Sound,
}

/// Dane nie są nagraniem, więc dalszych granic pakietów nie da się znaleźć.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Damaged;

#[derive(Clone, Copy)]
enum Link {
    UsbPcap,
    Usbmon,
}

impl Link {
    /// Początek pakietu, w którym jest adres urządzenia.
    fn header(self) -> usize {
        match self {
            Self::UsbPcap => 27,
            Self::Usbmon => 64,
        }
    }
}

enum Stage {
    Start,
    Head,
    Keep(usize),
    Skip(usize),
}

pub(super) struct Sieve {
    bus: u16,
    address: u16,
    link: Link,
    stage: Stage,
    record: Vec<u8>,
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_ne_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(data[at..at + 4].try_into().expect("four bytes"))
}

impl Sieve {
    pub fn new(bus: u16, address: u16) -> Self {
        Self {
            bus,
            address,
            link: Link::UsbPcap,
            stage: Stage::Start,
            record: Vec::new(),
        }
    }

    /// Przyjmuje dane pocięte w dowolnych miejscach. Niedokończony pakiet
    /// czeka na resztę i nigdy nie wychodzi w kawałku.
    pub fn push(&mut self, mut data: &[u8], emit: &mut impl FnMut(Piece)) -> Result<(), Damaged> {
        while !data.is_empty() {
            let target = match self.stage {
                Stage::Skip(left) => {
                    let used = left.min(data.len());
                    data = &data[used..];
                    self.stage = match left - used {
                        0 => Stage::Head,
                        left => Stage::Skip(left),
                    };
                    continue;
                }
                Stage::Start => FILE_HEADER,
                Stage::Head => RECORD_HEADER + self.link.header(),
                Stage::Keep(length) => length,
            };
            let used = (target - self.record.len()).min(data.len());
            self.record.extend_from_slice(&data[..used]);
            data = &data[used..];
            if self.record.len() < target {
                break;
            }
            match self.stage {
                Stage::Start => {
                    self.link = link(&self.record)?;
                    emit(Piece::Header(&self.record));
                    self.stage = Stage::Head;
                }
                Stage::Head => {
                    self.stage = self.choose(emit)?;
                    match self.stage {
                        // Pakiet bez danych jest już cały.
                        Stage::Keep(length) if length == target => {
                            emit(Piece::Packet(&self.record));
                            self.stage = Stage::Head;
                        }
                        Stage::Keep(_) => continue,
                        Stage::Skip(0) => self.stage = Stage::Head,
                        _ => {}
                    }
                }
                Stage::Keep(_) => {
                    emit(Piece::Packet(&self.record));
                    self.stage = Stage::Head;
                }
                Stage::Skip(_) => {}
            }
            self.record.clear();
        }
        Ok(())
    }

    /// Pakiety innych urządzeń pomijamy bez kopiowania ich danych.
    fn choose(&self, emit: &mut impl FnMut(Piece)) -> Result<Stage, Damaged> {
        let (record, packet) = self.record.split_at(RECORD_HEADER);
        let (kept, whole) = (u32_at(record, 8) as usize, u32_at(record, 12) as usize);
        let (bus, address, transfer, shortest) = match self.link {
            Link::UsbPcap => (
                u16_at(packet, 17),
                u16_at(packet, 19),
                packet[22],
                usize::from(u16_at(packet, 0)),
            ),
            Link::Usbmon => (u16_at(packet, 12), u16::from(packet[11]), packet[9], 64),
        };
        let header = self.link.header();
        if shortest < header
            || kept < shortest
            || whole < kept
            || kept > LONGEST
            || u32_at(record, 4) >= 1_000_000
        {
            return Err(Damaged);
        }
        let own = (bus, address) == (self.bus, self.address);
        if own && transfer != ISOCHRONOUS {
            return Ok(Stage::Keep(RECORD_HEADER + kept));
        }
        if own {
            emit(Piece::Sound);
        }
        Ok(Stage::Skip(kept - header))
    }
}

fn link(header: &[u8]) -> Result<Link, Damaged> {
    // Pola od 8 do 20 to strefa czasowa i limit długości.
    if header[..8] != file_header(0)[..8] {
        return Err(Damaged);
    }
    match u32_at(header, 20) {
        LINK_USBPCAP => Ok(Link::UsbPcap),
        LINK_USBMON => Ok(Link::Usbmon),
        _ => Err(Damaged),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{LINKS, packet};
    use super::*;

    fn collect(sieve: &mut Sieve, data: &[u8], step: usize) -> Result<(Vec<u8>, usize), Damaged> {
        let (mut out, mut sounds) = (Vec::new(), 0);
        for part in data.chunks(step) {
            sieve.push(part, &mut |piece| match piece {
                Piece::Header(bytes) | Piece::Packet(bytes) => out.extend_from_slice(bytes),
                Piece::Sound => sounds += 1,
            })?;
        }
        Ok((out, sounds))
    }

    #[test]
    fn only_whole_packets_of_the_chosen_device_pass_at_any_split() {
        for link in LINKS {
            let packet = |bus, address, kind, data| packet(link, bus, address, kind, data);
            let own = [packet(3, 7, 1, &[1, 2, 3][..]), packet(3, 7, 2, &[])].concat();
            let others = [
                packet(3, 8, 1, b"other"),
                packet(2, 7, 1, b"other"),
                packet(3, 0, 2, b""),
            ]
            .concat();
            let header = file_header(link).to_vec();
            let data = [header.clone(), others.clone(), own.clone(), others].concat();
            let expected = [header, own].concat();
            for step in 1..data.len() {
                let (out, _) = collect(&mut Sieve::new(3, 7), &data, step).unwrap();
                assert_eq!(out, expected);
            }
        }
    }

    #[test]
    fn sound_is_counted_but_its_content_never_leaves_the_sieve() {
        for link in LINKS {
            let header = file_header(link).to_vec();
            let data = [
                header.clone(),
                packet(link, 1, 2, 0, b"voice"),
                packet(link, 1, 9, 0, b"x"),
            ]
            .concat();
            let result = collect(&mut Sieve::new(1, 2), &data, 7);
            assert_eq!(result.unwrap(), (header, 1));
        }
    }

    #[test]
    fn an_unfinished_packet_is_never_passed_on() {
        for link in LINKS {
            let header = file_header(link).to_vec();
            let data = [header.clone(), packet(link, 1, 2, 1, &[9; 40])].concat();
            for end in FILE_HEADER..data.len() {
                let (out, _) = collect(&mut Sieve::new(1, 2), &data[..end], 11).unwrap();
                assert_eq!(out, header);
            }
        }
    }

    #[test]
    fn impossible_lengths_are_refused_without_reserving_memory() {
        for link in LINKS {
            let good = packet(link, 1, 2, 1, &[]);
            let shortest = (good.len() - RECORD_HEADER) as u32;
            let changed = |at: usize, value: u32| {
                let mut record = good.clone();
                record[at..at + 4].copy_from_slice(&value.to_ne_bytes());
                let mut sieve = Sieve::new(1, 2);
                let result = collect(
                    &mut sieve,
                    &[file_header(link).to_vec(), record].concat(),
                    64,
                );
                assert!(sieve.record.capacity() < LONGEST);
                result
            };
            assert!(changed(0, 5).is_ok());
            assert_eq!(changed(4, 1_000_000), Err(Damaged));
            assert_eq!(changed(8, shortest - 1), Err(Damaged));
            assert_eq!(changed(8, shortest + 1), Err(Damaged));
            assert_eq!(changed(8, u32::MAX), Err(Damaged));
            assert_eq!(changed(12, shortest - 1), Err(Damaged));
        }
    }

    #[test]
    fn garbage_and_other_link_types_are_refused() {
        assert!(collect(&mut Sieve::new(1, 2), &[0x55; 100], 100).is_err());
        assert!(collect(&mut Sieve::new(1, 2), &file_header(1), 24).is_err());
        assert!(collect(&mut Sieve::new(1, 2), b"modprobe: module not found", 5).is_err());
    }
}
