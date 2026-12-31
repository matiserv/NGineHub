//! Optional application loopback. Keep process discovery, activation and
//! reconnection away from the video frame loop. Only PCM crosses apartments.
use super::{Apartment, Audio, CHANNELS, MAX_FRAMES, activate};
use anyhow::Result;
use ngine_platform::moments::{DiscordProcess, Window, still_active};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::Media::Audio::AUDCLNT_STREAMFLAGS_LOOPBACK;

const RETRY: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(4);

#[derive(Default)]
struct Buffer(Mutex<Vec<i16>>);
impl Buffer {
    fn append(&self, pcm: &[i16]) {
        if pcm.is_empty() {
            return;
        }
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        const LIMIT: usize = MAX_FRAMES * CHANNELS;
        let pcm = &pcm[pcm.len().saturating_sub(LIMIT)..];
        let discard = (pending.len() + pcm.len()).saturating_sub(LIMIT);
        pending.drain(..discard);
        pending.extend_from_slice(pcm);
    }

    fn take(&self) -> Vec<i16> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

pub struct Discord {
    buffer: Arc<Buffer>,
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl Discord {
    pub fn new(game: Window) -> Result<Self> {
        let buffer = Arc::new(Buffer::default());
        let target = Arc::clone(&buffer);
        let (stop, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("moments-discord".into())
            .spawn(move || {
                while matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) && still_active(&game)
                {
                    // A missing/disconnected application must not interrupt
                    // the other tracks or cause fallback to desktop audio.
                    if let Some(app) = DiscordProcess::find(game.pid)
                        && matches!(capture(&app, &game, &target, &rx), Ok(true))
                    {
                        break;
                    }
                    if !matches!(rx.recv_timeout(RETRY), Err(mpsc::RecvTimeoutError::Timeout)) {
                        break;
                    }
                }
            })?;
        Ok(Self {
            buffer,
            stop,
            worker: Some(worker),
        })
    }

    pub fn drain(&self) -> Vec<i16> {
        self.buffer.take()
    }
}

/// Return true for a session stop and false to retry with a new process.
fn capture(
    app: &DiscordProcess,
    game: &Window,
    buffer: &Buffer,
    stop: &mpsc::Receiver<()>,
) -> Result<bool> {
    let apartment = Apartment::new()?;
    let client = activate(app.pid())?;
    // The original process or foreground session may have ended while
    // activation was in flight. Opening a client does not start capture.
    if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) || !still_active(game) {
        return Ok(true);
    }
    if !app.alive() {
        return Ok(false);
    }
    let mut audio = Audio::start(apartment, client, AUDCLNT_STREAMFLAGS_LOOPBACK)?;
    while matches!(
        stop.recv_timeout(POLL),
        Err(mpsc::RecvTimeoutError::Timeout)
    ) {
        if !still_active(game) {
            return Ok(true);
        }
        if !app.alive() {
            return Ok(false);
        }
        buffer.append(&audio.drain()?);
    }
    Ok(true)
}

impl Drop for Discord {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_bounded_tail_is_retained_and_drains_once() {
        let buf = Buffer::default();
        buf.append(&vec![4; MAX_FRAMES * CHANNELS + 18]);
        buf.append(&[11, 12]);
        let out = buf.take();
        assert_eq!(out.len(), MAX_FRAMES * CHANNELS);
        assert_eq!(&out[out.len() - 4..], &[4, 4, 11, 12]);
        assert!(buf.take().is_empty());
    }
}
