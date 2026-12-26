//! Jedna zatwierdzona integracja, jedno żądanie w locie. Wątek integracji
//! czeka na wynik z limitem czasu. Tylko wątek I/O dotyka potoków procesu.

use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::Duration;

use serde_json::Value;

const MAX_JSON: usize = 64 * 1024;
/// Skan i klatki RGB. Odczyt i zapis ustawień mogą trwać dłużej.
pub(super) const TIMEOUT: Duration = Duration::from_secs(2);

pub(super) struct Process {
    session: Option<Session>,
}

struct Session {
    worker: Worker,
    _process: Running,
}

/// Właściciel procesu również podczas inicjalizacji, zanim powstaną potoki
/// i wątek roboczy. Każdy błąd po spawn kończy tę konkretną instancję.
struct Running {
    child: Child,
    #[cfg(windows)]
    job: std::os::windows::io::OwnedHandle,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // W Windows zamknięcie job kończy też pomocników trzymających potoki.
        // W systemach POSIX trzeba dodatkowo odebrać status dziecka.
        #[cfg(not(windows))]
        let _ = self.child.wait();
    }
}

impl Process {
    pub(super) fn start(executable: &Path) -> io::Result<Self> {
        if !executable.is_absolute() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut command = Command::new(executable);
        command
            .current_dir(executable.parent().ok_or(ErrorKind::InvalidInput)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        let job = win::prepare(&mut command, executable)?;
        let mut process = Running {
            child: command.spawn()?,
            #[cfg(windows)]
            job,
        };
        #[cfg(windows)]
        win::attach_and_resume(&process)?;
        let stdin = process.child.stdin.take().ok_or(ErrorKind::BrokenPipe)?;
        let stdout = process.child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        Ok(Self {
            session: Some(Session {
                worker: Worker::start(stdin, stdout)?,
                _process: process,
            }),
        })
    }

    pub(super) fn call(&mut self, request: &Value, timeout: Duration) -> io::Result<Value> {
        let session = self.session.as_mut().ok_or(ErrorKind::BrokenPipe)?;
        let result = session.worker.call(request, timeout);
        if result.is_err() {
            // Spóźniona odpowiedź nie może trafić do następnego żądania.
            self.session = None;
        }
        result
    }
}

struct Worker {
    requests: SyncSender<Vec<u8>>,
    replies: Receiver<io::Result<Value>>,
}

impl Worker {
    fn start(
        mut input: impl Write + Send + 'static,
        output: impl Read + Send + 'static,
    ) -> io::Result<Self> {
        let (requests, incoming) = mpsc::sync_channel::<Vec<u8>>(1);
        let (outgoing, replies) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("NGineHub extension I/O".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                for request in incoming {
                    let reply = input
                        .write_all(&request)
                        .and_then(|()| input.flush())
                        .and_then(|()| read_reply(&mut output));
                    let failed = reply.is_err();
                    if outgoing.send(reply).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self { requests, replies })
    }

    fn call(&mut self, request: &Value, timeout: Duration) -> io::Result<Value> {
        let mut bytes = serde_json::to_vec(request)?;
        if bytes.len() > MAX_JSON {
            return Err(ErrorKind::InvalidInput.into());
        }
        bytes.push(b'\n');
        self.requests
            .try_send(bytes)
            .map_err(|_| ErrorKind::BrokenPipe)?;
        // Limit obejmuje też zapis, gdy integracja nie czyta stdin.
        self.replies.recv_timeout(timeout).map_err(|e| match e {
            RecvTimeoutError::Timeout => ErrorKind::TimedOut,
            RecvTimeoutError::Disconnected => ErrorKind::BrokenPipe,
        })?
    }
}

fn read_reply(output: &mut BufReader<impl Read>) -> io::Result<Value> {
    let mut line = Vec::new();
    // JSON do 64 KiB, a po nim LF lub CRLF. Nigdy nie doczytujemy do
    // końca dowolnie długiego wiersza lub do zakończenia procesu.
    output
        .by_ref()
        .take((MAX_JSON + 2) as u64)
        .read_until(b'\n', &mut line)?;
    let Some(line) = line.strip_suffix(b"\n") else {
        return Err(if line.len() > MAX_JSON {
            ErrorKind::InvalidData
        } else {
            ErrorKind::UnexpectedEof
        }
        .into());
    };
    let json = line.strip_suffix(b"\r").unwrap_or(line);
    if json.len() > MAX_JSON || json.contains(&b'\r') || !output.buffer().is_empty() {
        return Err(ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(json).map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
}

#[cfg(windows)]
mod win {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::{ChildExt, CommandExt};

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED, ResumeThread};

    use super::{Command, ErrorKind, Path, Running, io};

    pub(super) fn prepare(command: &mut Command, executable: &Path) -> io::Result<OwnedHandle> {
        // Command w Windows może uruchomić .cmd i .bat przez powłokę.
        if !executable
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        command
            .creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0)
            .show_window(0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // Nowy, nienazwany job bez dziedziczenia uchwytu. Nigdy nie
        // wyszukujemy procesu lub grupy po nazwie ani numerze PID.
        unsafe {
            let handle = CreateJobObjectW(None, None)?;
            let job = OwnedHandle::from_raw_handle(handle.0);
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )?;
            Ok(job)
        }
    }

    pub(super) fn attach_and_resume(process: &Running) -> io::Result<()> {
        // Oba uchwyty są pożyczone od procesu. Integracja nie może otworzyć
        // procesu pomocniczego przed przypisaniem do prywatnego job.
        unsafe {
            AssignProcessToJobObject(
                HANDLE(process.job.as_raw_handle()),
                HANDLE(process.child.as_raw_handle()),
            )?;
            let thread = process.child.main_thread_handle();
            if ResumeThread(HANDLE(thread.as_raw_handle())) == u32::MAX {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_request_and_one_reply_per_line_on_the_same_pipes() {
        let (requests, stdin) = io::pipe().unwrap();
        let (stdout, mut replies) = io::pipe().unwrap();
        let mut worker = Worker::start(stdin, stdout).unwrap();
        let peer = thread::spawn(move || {
            let mut requests = BufReader::new(requests);
            for terminator in ["\r\n", "\n"] {
                let mut line = String::new();
                requests.read_line(&mut line).unwrap();
                assert_eq!(line, "\"A\\nB\"\n");
                write!(replies, "\"Światła\"{terminator}").unwrap();
            }
        });
        for _ in 0..2 {
            assert_eq!(
                worker.call(&json!("A\nB"), TIMEOUT).unwrap(),
                json!("Światła")
            );
        }
        peer.join().unwrap();
    }

    #[test]
    fn limit_counts_json_bytes_without_the_line_ending() {
        for size in [MAX_JSON, MAX_JSON + 1] {
            let value = Value::String("x".repeat(size - 2));
            let bytes = format!("{value}\r\n");
            let mut reader = BufReader::with_capacity(127, bytes.as_bytes());
            let reply = read_reply(&mut reader);
            let mut worker = Worker::start(io::sink(), &b"true\n"[..]).unwrap();
            let sent = worker.call(&value, TIMEOUT);
            if size == MAX_JSON {
                assert_eq!(reply.unwrap(), value);
                assert_eq!(sent.unwrap(), Value::Bool(true));
            } else {
                assert_eq!(reply.unwrap_err().kind(), ErrorKind::InvalidData);
                assert_eq!(sent.unwrap_err().kind(), ErrorKind::InvalidInput);
            }
        }
    }

    #[test]
    fn rejects_incomplete_malformed_and_unsolicited_replies() {
        for bytes in [
            &b""[..],
            b"{}",
            b"\n",
            b"\xff\n",
            b"{bad}\n",
            b"{}\r \n",
            b"{} {}\n",
            b"{}\n{}\n",
        ] {
            assert!(read_reply(&mut BufReader::new(bytes)).is_err());
        }
        let mut endless = BufReader::new(io::repeat(b'x'));
        assert_eq!(
            read_reply(&mut endless).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_silent_peer_times_out_without_waiting_for_eof() {
        let (stdout, replies) = io::pipe().unwrap();
        let mut worker = Worker::start(io::sink(), stdout).unwrap();
        let result = worker.call(&Value::Null, Duration::from_millis(30));
        drop(replies);
        assert_eq!(result.unwrap_err().kind(), ErrorKind::TimedOut);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_shell_scripts_before_spawn() {
        for path in [r"C:\plugin.cmd", r"C:\plugin.bat", r"C:\plugin.exe.cmd"] {
            let error = win::prepare(&mut Command::new(path), Path::new(path)).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput);
        }
    }
}
