//! Rozmowa panelu z silnikiem: potok nazwany, jedna wiadomość JSON w wierszu.
//! Potok, a nie port sieciowy, bo do portu mogłaby pisać dowolna strona
//! otwarta w przeglądarce.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::Arc;

use interprocess::local_socket::{
    GenericNamespaced, Listener, ListenerOptions, Stream, ToNsName,
    traits::{Listener as _, Stream as _},
};
use serde::{Serialize, de::DeserializeOwned};

/// Dłuższy wiersz to nie nasza wiadomość.
const MAX_LINE: usize = 4 << 20;

pub struct Sender(Arc<Stream>);
pub struct Receiver(BufReader<Reader>);

struct Reader(Arc<Stream>);

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

pub fn connect_to(name: &str) -> io::Result<(Sender, Receiver)> {
    Stream::connect(name.to_ns_name::<GenericNamespaced>()?).map(split)
}

pub struct Server(Listener);

impl Server {
    /// Nie powiedzie się, jeśli silnik już działa.
    pub fn bind_to(name: &str) -> io::Result<Self> {
        let name = name.to_ns_name::<GenericNamespaced>()?;
        Ok(Self(ListenerOptions::new().name(name).create_sync()?))
    }

    pub fn accept(&self) -> io::Result<(Sender, Receiver)> {
        self.0.accept().map(split)
    }
}

fn split(stream: Stream) -> (Sender, Receiver) {
    let stream = Arc::new(stream);
    let reader = BufReader::new(Reader(stream.clone()));
    (Sender(stream), Receiver(reader))
}

impl Sender {
    /// Pusty wiersz nie jest JSON-em. Kończy sesję nawet gdy silnik nie
    /// wysyła telemetrii. Odpowiedź zawiera CR, żeby nie odsyłać jej ponownie.
    pub fn finish(&mut self) -> io::Result<()> {
        (&*self.0).write_all(b"\n")
    }

    pub fn send<T: Serialize>(&mut self, message: &T) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        (&*self.0).write_all(&line)
    }
}

impl Receiver {
    /// `Ok(None)` oznacza koniec rozmowy.
    pub fn recv<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        match read_line(&mut self.0)? {
            Some(line) if line.is_empty() => {
                (&*self.0.get_ref().0).write_all(b"\r\n")?;
                Ok(None)
            }
            Some(line) if line != b"\r" => Ok(Some(serde_json::from_slice(&line)?)),
            _ => Ok(None),
        }
    }
}

fn read_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(None);
        }
        let end = chunk.iter().position(|b| *b == b'\n');
        let used = end.map_or(chunk.len(), |at| at + 1);
        let payload = end.unwrap_or(used);
        if payload > MAX_LINE - line.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        line.extend_from_slice(&chunk[..payload]);
        reader.consume(used);
        if end.is_some() {
            return Ok(Some(line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_split_even_across_small_buffers() {
        let mut reader = BufReader::with_capacity(3, &b"pierwszy\ndrugi\nurwany"[..]);
        assert_eq!(read_line(&mut reader).unwrap().unwrap(), b"pierwszy");
        assert_eq!(read_line(&mut reader).unwrap().unwrap(), b"drugi");
        assert_eq!(read_line(&mut reader).unwrap(), None);
    }

    /// Prawdziwy potok: obie strony mówią naraz, a drugi silnik nie wstaje.
    #[test]
    fn both_sides_talk_at_once() {
        let name = format!("ngine-test-{}", std::process::id());
        let server = Server::bind_to(&name).unwrap();
        assert!(Server::bind_to(&name).is_err());
        let echo = std::thread::spawn(move || {
            let (mut tx, mut rx) = server.accept().unwrap();
            for n in 0..200u32 {
                tx.send(&n).unwrap();
            }
            (0..200).all(|n| rx.recv::<u32>().unwrap() == Some(n))
        });
        let (mut tx, mut rx) = connect_to(&name).unwrap();
        let reader =
            std::thread::spawn(move || (0..200).all(|n| rx.recv::<u32>().unwrap() == Some(n)));
        for n in 0..200u32 {
            tx.send(&n).unwrap();
        }
        assert!(echo.join().unwrap() && reader.join().unwrap());
    }

    #[test]
    fn limit_includes_the_final_chunk_but_not_the_delimiter() {
        for length in [MAX_LINE, MAX_LINE + 1] {
            let mut data = vec![b'x'; length];
            data.push(b'\n');
            let mut reader = BufReader::with_capacity(4096, &data[..]);
            assert_eq!(read_line(&mut reader).is_ok(), length == MAX_LINE);
        }
    }

    #[test]
    fn idle_connection_can_be_closed_from_the_writer() {
        let name = format!("ngine-finish-{}", std::process::id());
        let server = Server::bind_to(&name).unwrap();
        let other = std::thread::spawn(move || {
            let (_tx, mut rx) = server.accept().unwrap();
            assert!(rx.recv::<u8>().unwrap().is_none());
        });
        let (mut tx, mut rx) = connect_to(&name).unwrap();
        tx.finish().unwrap();
        assert!(rx.recv::<u8>().unwrap().is_none());
        other.join().unwrap();
    }

    #[test]
    fn endless_line_is_refused() {
        let data = vec![b'x'; MAX_LINE + 64 * 1024];
        assert!(read_line(&mut BufReader::new(&data[..])).is_err());
    }
}
