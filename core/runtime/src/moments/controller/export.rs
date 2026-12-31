//! Exports have a private worker so that a slow encoder never stalls the
//! recorder's heartbeat, or blocks the UI while the user is previewing a clip.
use super::*;
use protocol::{ExportReply, ExportRequest};

#[derive(Default)]
pub(super) struct State {
    pub source: Option<String>,
    pub result: Option<String>,
    pub percent: u8,
    pub error: Option<Failure>,
}

impl State {
    pub fn finish(&mut self, result: Result<String, Failure>) {
        self.source = None;
        match result {
            Ok(id) => {
                self.result = Some(id);
                self.percent = 100;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

pub(super) struct Job {
    child: Child,
    replies: mpsc::Receiver<ExportReply>,
    updated: Instant,
    terminate_on_drop: bool,
}

impl Job {
    pub fn start(id: String, edit: Edit) -> Result<Self, Failure> {
        let child = launch("momentsngine.exe")
            .and_then(|mut cmd| {
                cmd.arg("--export")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
            })
            .map_err(|_| Failure::Process)?;
        let (sender, replies) = mpsc::sync_channel(32);
        let mut job = Self {
            child,
            replies,
            updated: Instant::now(),
            terminate_on_drop: true,
        };
        let mut output = BufReader::new(job.child.stdout.take().ok_or(Failure::Process)?);
        let request = ExportRequest {
            version: VERSION,
            id,
            edit,
        };
        protocol::send(
            &mut job.child.stdin.take().ok_or(Failure::Process)?,
            &request,
        )
        .map_err(|_| Failure::Process)?;
        std::thread::spawn(move || {
            while let Ok(Some(message)) = protocol::read(&mut output) {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        Ok(job)
    }

    pub fn detach(mut self) {
        self.terminate_on_drop = false;
    }

    pub fn tick(&mut self, state: &Mutex<State>) -> Option<Result<String, Failure>> {
        loop {
            let result = match self.replies.try_recv() {
                Ok(ExportReply::Progress(percent)) if percent < 100 => {
                    self.updated = Instant::now();
                    state.lock().unwrap().percent = percent;
                    continue;
                }
                Ok(ExportReply::Done(id)) => Ok(id),
                Ok(ExportReply::Failed(error)) => Err(error),
                Ok(_) => return Some(Err(Failure::Version)),
                Err(mpsc::TryRecvError::Empty)
                    if self.updated.elapsed() < Duration::from_secs(120) =>
                {
                    return None;
                }
                Err(_) => return Some(Err(Failure::Process)),
            };
            self.terminate_on_drop = false;
            return Some(result);
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if self.terminate_on_drop {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
