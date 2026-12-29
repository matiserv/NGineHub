//! Surowa kopia nagrania na żywo, bajt po bajcie taka, jaką oddał system.
//! Leży tylko w pamięci, a do pliku trafia wyłącznie na życzenie użytkownika.
//! Nie jest częścią raportu: niczego z niej nie usuwamy, więc w nagraniu
//! klawiatury są też naciśnięte klawisze.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ngine_core::trace::Moment;

use super::text;

/// Program producenta zmieniający ustawienia wysyła dużo mniej.
const LIMIT: usize = 64 << 20;
const FILE_HEADER: usize = 24;
const RECORD_HEADER: usize = 16;

#[derive(Default)]
struct Buffer {
    data: Vec<u8>,
    is_cut: bool,
}

impl Buffer {
    fn add(&mut self, part: &[u8], limit: usize) {
        let room = limit - self.data.len().min(limit);
        self.data.extend(&part[..part.len().min(room)]);
        self.is_cut |= part.len() > room;
    }
}

/// Kopiuje strumień po drodze do parsera.
#[derive(Clone, Default)]
pub(super) struct Copier(Arc<Mutex<Buffer>>);

impl Copier {
    pub fn follow<R: Read>(&self, stream: R) -> impl Read + use<R> {
        Followed {
            stream,
            copy: self.clone(),
        }
    }

    /// `None`, gdy nie ma ani jednego całego pakietu.
    pub fn finish(self) -> Option<RawCapture> {
        let mut buffer = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Buffer { mut data, is_cut } = std::mem::take(&mut *buffer);
        let whole = whole_packets(&data);
        let is_cut = is_cut || whole < data.len();
        data.truncate(whole);
        (whole > FILE_HEADER).then(|| RawCapture {
            data: data.into(),
            is_cut,
        })
    }
}

struct Followed<R> {
    stream: R,
    copy: Copier,
}

impl<R: Read> Read for Followed<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.stream.read(buffer)?;
        let mut copy = self.copy.0.lock().unwrap_or_else(PoisonError::into_inner);
        copy.add(&buffer[..count], LIMIT);
        Ok(count)
    }
}

/// Długość bez urwanego pakietu na końcu, przez który Wireshark zgłasza błąd.
/// Liczby są w kolejności bajtów tego komputera, bo strumień powstał tutaj.
fn whole_packets(data: &[u8]) -> usize {
    let mut end = FILE_HEADER;
    if data.len() < end {
        return 0;
    }
    while let Some(length) = data
        .get(end + 8..)
        .and_then(|rest| rest.first_chunk())
        .map(|length| u32::from_ne_bytes(*length) as usize)
    {
        let next = end + RECORD_HEADER + length;
        if next > data.len() {
            break;
        }
        end = next;
    }
    end
}

#[derive(Clone)]
pub(crate) struct RawCapture {
    data: Arc<[u8]>,
    /// Koniec nagrania się nie zmieścił.
    pub is_cut: bool,
}

impl RawCapture {
    #[cfg(test)]
    pub fn sample() -> Self {
        Self {
            data: vec![0; FILE_HEADER + RECORD_HEADER].into(),
            is_cut: false,
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Np. `NGineHub-recording-1CA4-0101-20261229-175021.pcap`.
    pub fn file_name(model: Option<(u16, u16)>, now: Moment) -> String {
        let (vid, pid) = model.unwrap_or_default();
        text::file_name(now)
            .replace("report", &format!("recording-{vid:04X}-{pid:04X}"))
            .replace(".txt", ".pcap")
    }

    /// Zapisuje obok i dopiero cały plik dostaje wybraną nazwę. Okno systemu
    /// pyta o zastąpienie tylko tej nazwy, którą samo oddało.
    pub fn save(&self, chosen: &Path) -> io::Result<PathBuf> {
        let mut path = chosen.to_path_buf();
        if path.extension().is_none() {
            path.set_extension("pcap");
            if path.exists() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
        }
        let unfinished = path.with_extension("pcap.part");
        let written = std::fs::write(&unfinished, &self.data)
            .and_then(|()| std::fs::rename(&unfinished, &path));
        if let Err(error) = written {
            let _ = std::fs::remove_file(&unfinished);
            return Err(error);
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcap(packets: &[&[u8]]) -> Vec<u8> {
        let mut file = vec![0xaa; FILE_HEADER];
        for packet in packets {
            for field in [1, 2, packet.len() as u32, packet.len() as u32] {
                file.extend(field.to_ne_bytes());
            }
            file.extend(*packet);
        }
        file
    }

    fn copied(file: &[u8]) -> Option<RawCapture> {
        let copy = Copier::default();
        let mut seen = Vec::new();
        copy.follow(file).read_to_end(&mut seen).unwrap();
        assert_eq!(seen, file, "parser dostaje cały strumień");
        copy.finish()
    }

    #[test]
    fn the_file_is_the_same_as_the_stream() {
        let file = pcap(&[b"first", b"", b"third packet"]);
        let raw = copied(&file).unwrap();
        assert_eq!((&raw.data[..], raw.is_cut), (&file[..], false));
        let folder = tempfile::tempdir().unwrap();
        let saved = raw.save(&folder.path().join("keyboard")).unwrap();
        assert_eq!(saved, folder.path().join("keyboard.pcap"));
        assert_eq!(std::fs::read(&saved).unwrap(), file);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        // Dopisane rozszerzenie nie może zastąpić pliku, o który nikt nie pytał.
        assert!(raw.save(&folder.path().join("keyboard")).is_err());
        raw.save(&saved).unwrap();
    }

    #[test]
    fn an_unfinished_packet_is_left_out() {
        let whole = pcap(&[b"first"]);
        let file = pcap(&[b"first", b"second"]);
        for length in whole.len() + 1..file.len() {
            let raw = copied(&file[..length]).unwrap();
            assert_eq!((&raw.data[..], raw.is_cut), (&whole[..], true));
        }
        for nothing in [&file[..0], &file[..10], &file[..FILE_HEADER]] {
            assert!(copied(nothing).is_none());
        }
    }

    #[test]
    fn the_copy_stops_at_the_limit() {
        let mut buffer = Buffer::default();
        for part in [&[1; 6][..], &[2; 6], &[3; 6]] {
            buffer.add(part, 10);
        }
        assert_eq!(buffer.data, [1, 1, 1, 1, 1, 1, 2, 2, 2, 2]);
        assert!(buffer.is_cut);
    }

    #[test]
    fn the_name_tells_the_device_and_the_format() {
        let name = RawCapture::file_name(Some((0x1ca4, 0x0101)), 0);
        assert!(name.starts_with("NGineHub-recording-1CA4-0101-"), "{name}");
        assert!(name.ends_with(".pcap"), "{name}");
    }
}
