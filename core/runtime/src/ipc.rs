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

mod access;
mod deadline;
pub(crate) use deadline::request_until;

/// Dłuższy wiersz to nie nasza wiadomość.
pub(crate) const MAX_LINE: usize = 4 << 20;

pub struct Sender(Arc<Stream>);
pub struct Receiver(BufReader<Reader>);

struct Reader(Arc<Stream>);

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

pub fn connect_to(name: &str) -> io::Result<(Sender, Receiver)> {
    let stream = Stream::connect(name.to_ns_name::<GenericNamespaced>()?)?;
    if !access::is_ours(&stream) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(split(stream))
}

pub struct Server(Listener);

impl Server {
    /// Nie powiedzie się, jeśli silnik już działa.
    pub fn bind_to(name: &str) -> io::Result<Self> {
        let name = name.to_ns_name::<GenericNamespaced>()?;
        let options = access::restrict(ListenerOptions::new().name(name))?;
        Ok(Self(options.create_sync()?))
    }

    pub fn accept(&self) -> io::Result<(Sender, Receiver)> {
        loop {
            let stream = self.0.accept()?;
            if access::is_ours(&stream) {
                return Ok(split(stream));
            }
        }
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
        let line = encode(message)?;
        (&*self.0).write_all(&line)
    }
}

/// Ten sam limit po obu stronach, liczony po kodowaniu i ucieczkach JSON.
/// Nie zapisujemy nawet prefiksu, jeśli wiadomość się nie mieści.
pub(crate) fn encode<T: Serialize>(message: &T) -> io::Result<Vec<u8>> {
    struct Line(Vec<u8>);
    impl Write for Line {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if data.len() > MAX_LINE - self.0.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.0.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut line = Line(Vec::new());
    serde_json::to_writer(&mut line, message)?;
    line.0.push(b'\n');
    Ok(line.0)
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

pub(crate) fn read_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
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

    /// Bez jawnych praw Windows pozwala czytać potok każdemu kontu.
    #[cfg(windows)]
    #[test]
    fn only_this_account_and_the_system_may_open_the_pipe() {
        use windows::Win32::Foundation::{CloseHandle, HLOCAL, LocalFree};
        use windows::Win32::Security::Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
            SE_KERNEL_OBJECT,
        };
        use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING, READ_CONTROL,
        };
        use windows::core::{HSTRING, PWSTR};
        let name = format!("ngine-access-{}", std::process::id());
        let _server = Server::bind_to(&name).unwrap();
        // SAFETY: wskaźniki pochodzą z systemu, a pamięć zwalniamy raz.
        let rules = unsafe {
            let path = HSTRING::from(format!(r"\\.\pipe\{name}"));
            let plain = FILE_FLAGS_AND_ATTRIBUTES(0);
            let right = READ_CONTROL.0;
            let pipe = CreateFileW(
                &path,
                right,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                plain,
                None,
            );
            let pipe = pipe.unwrap();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            GetSecurityInfo(
                pipe,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                Some(&mut descriptor),
            )
            .ok()
            .unwrap();
            let mut text = PWSTR::null();
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descriptor,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                None,
            )
            .unwrap();
            let rules = text.to_string().unwrap();
            LocalFree(Some(HLOCAL(text.0.cast())));
            LocalFree(Some(HLOCAL(descriptor.0)));
            CloseHandle(pipe).unwrap();
            rules
        };
        assert_eq!(rules.matches("(A;").count(), 2, "{rules}");
        assert!(rules.starts_with("D:P(A;;") && rules.contains(";;;SY)"));
        // Wszyscy, anonimowi i każde zalogowane konto.
        for group in [";;;WD)", ";;;AN)", ";;;AU)", ";;;BU)"] {
            assert!(!rules.contains(group), "{rules}");
        }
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
