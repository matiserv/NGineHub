//! Optional local PresentMon console capture for a single foreground PID.
//! No global session takeover, input tracing, elevation or per-frame files.
use crate::{
    osd_metrics::frames::{Stats, Stream},
    process,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read},
    os::windows::{fs::OpenOptionsExt, io::OwnedHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

// Official x64 console asset, pinned by the Windows packaging step as well.
const SHA256: &str = "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";

fn companion(path: &Path) -> io::Result<File> {
    // Hold a read-only share throughout both command launches. Only an
    // adjacent, verified console binary is eligible, never a path from JSON.
    let mut file = File::options().read(true).share_mode(1).open(path)?;
    if file.metadata()?.len() != 980320 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(&bytes) {
        use std::fmt::Write;
        write!(&mut digest, "{byte:02x}").unwrap();
    }
    if digest != SHA256 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

fn command(path: &Path, session: &str) -> Command {
    let mut cmd = Command::new(path);
    cmd.creation_flags(CREATE_NO_WINDOW.0)
        .args(["--session_name", session, "--no_console_stats"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = path.parent() {
        cmd.current_dir(dir);
    }
    cmd
}

fn start(path: &Path, session: &str, pid: u32) -> Command {
    let mut cmd = command(path, session);
    cmd.args([
        "--process_id",
        &pid.to_string(),
        "--output_stdout",
        "--track_frame_type",
        "--no_track_input",
        "--no_track_gpu",
        "--terminate_on_proc_exit",
    ])
    .stdout(Stdio::piped());
    cmd
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Session,
    Unavailable,
}

pub struct Capture {
    child: Child,
    _job: OwnedHandle,
    _file: File,
    name: String,
    path: PathBuf,
    stream: Arc<Mutex<Stream>>,
}

impl Capture {
    pub fn open(pid: u32) -> io::Result<Self> {
        if pid == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = std::env::current_exe()?.with_file_name("PresentMon.exe");
        let file = companion(&path)?;
        let name = format!(
            "NGineHub-{}-{pid}-{:016x}",
            std::process::id(),
            getrandom::u64().map_err(|_| io::ErrorKind::Other)?
        );
        let job = process::child_job()?;
        let mut child = start(&path, &name, pid).spawn()?;
        if let Err(e) = process::attach(&job, &child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.into());
        }
        let mut pipe = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let capture = Self {
            child,
            _job: job,
            _file: file,
            name,
            path,
            stream: Default::default(),
        };
        let stream = capture.stream.clone();
        thread::Builder::new()
            .name("frame-times".into())
            .spawn(move || {
                let mut chunk = [0; 16384];
                while let Ok(n) = pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let Ok(mut reader) = stream.lock() else { break };
                    reader.push(pid, &chunk[..n]);
                }
            })?;
        Ok(capture)
    }
    pub fn stats(&mut self) -> Result<Stats, Failure> {
        if let Some(status) = self.child.try_wait().map_err(|_| Failure::Unavailable)? {
            return Err(if status.code() == Some(6) {
                Failure::Session
            } else {
                Failure::Unavailable
            });
        }
        Ok(self
            .stream
            .lock()
            .map_err(|_| Failure::Unavailable)?
            .stats())
    }
}

/// End just our uniquely named ETW session. If the helper is unresponsive,
/// releasing the private job also releases the process and closes its pipe.
impl Drop for Capture {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            if let Ok(mut stop) = command(&self.path, &self.name)
                .arg("--terminate_existing_session")
                .spawn()
            {
                let until = Instant::now() + Duration::from_millis(650);
                while Instant::now() < until && matches!(stop.try_wait(), Ok(None)) {
                    thread::sleep(Duration::from_millis(10));
                }
                if matches!(stop.try_wait(), Ok(None)) {
                    let _ = stop.kill();
                }
                let _ = stop.wait();
            }
            if matches!(self.child.try_wait(), Ok(None)) {
                let _ = self.child.kill();
            }
        }
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "set NGINE_PRESENTMON_GOLD to a directory of PresentMon 2.6.1 test captures"]
    fn replays_official_d3d9_and_dxgi_captures() {
        let dir = PathBuf::from(std::env::var_os("NGINE_PRESENTMON_GOLD").unwrap());
        // D3D9 reports 18 app frames, one with MsBetweenDisplayChange=NA.
        for (pid, shown, expected) in [(10016, 17, 60.02), (5348, 18, 59.95)] {
            let bytes = std::fs::read(dir.join(format!("intel-v2.6.1-pid{pid}.csv"))).unwrap();
            let mut reader = Stream::default();
            for block in bytes.chunks(512) {
                reader.push(pid, block);
            }
            let stats = reader.stats();
            assert_eq!(stats.application.times_ms.len(), 18);
            assert_eq!(stats.displayed.times_ms.len(), shown);
            assert!((stats.displayed.fps.unwrap() - expected).abs() < 0.01);
            assert!(stats.application.fps.is_some());
            assert_ne!(stats.generated, Some(true));
        }
    }

    #[test]
    fn only_a_private_pid_and_our_session_can_be_started() {
        let cmd = start(Path::new(r"C:\NGineHub\PresentMon.exe"), "NGineHub-42", 42);
        let args = cmd
            .get_args()
            .map(|s| s.to_str().unwrap())
            .collect::<Vec<_>>();
        assert!(args.windows(2).any(|p| p == ["--process_id", "42"]));
        assert!(
            args.windows(2)
                .any(|p| p == ["--session_name", "NGineHub-42"])
        );
        assert!(args.contains(&"--track_frame_type") && args.contains(&"--no_track_input"));
        for option in [
            "--restart_as_admin",
            "--stop_existing_session",
            "--terminate_existing_session",
            "--output_file",
        ] {
            assert!(!args.contains(&option));
        }
        assert!(Capture::open(0).is_err());
    }
    #[test]
    fn never_use_an_unrecognized_companion() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("PresentMon.exe");
        std::fs::write(&file, vec![0; 980320]).unwrap();
        assert_eq!(
            companion(&file).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
