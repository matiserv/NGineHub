//! Shared-mode WASAPI render clock. Only the playback worker owns a client.
//! A silent clip or disconnected endpoint uses the same timeline on Instant.
use super::{
    Edit,
    decode::{Audio, FRAMES_PER_MS},
};
use anyhow::{Result, ensure};
use std::time::Instant;
use windows::Win32::{
    Media::Audio::*,
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

pub(super) struct Clock {
    sink: Option<Sink>,
    anchor: Instant,
    start_ms: u64,
    unavailable: bool,
}

impl Clock {
    pub fn start(ms: u64, audio: &Audio) -> Self {
        let sink = if audio.silent() {
            None
        } else {
            Sink::open(ms).ok()
        };
        Self {
            unavailable: sink.is_none() && !audio.silent(),
            anchor: Instant::now(),
            start_ms: ms,
            sink,
        }
    }

    pub fn tick(&mut self, audio: &Audio, edit: &Edit) -> (u64, bool) {
        if let Some(sink) = &mut self.sink {
            match sink.feed(audio, edit) {
                Ok(ms) => {
                    self.start_ms = ms;
                    self.anchor = Instant::now();
                    return (ms, false);
                }
                Err(_) => {
                    self.sink = None;
                    self.unavailable = true;
                }
            }
        }
        (
            self.start_ms + self.anchor.elapsed().as_millis() as u64,
            self.unavailable,
        )
    }
}

struct Sink {
    render: IAudioRenderClient,
    client: IAudioClient,
    capacity: usize,
    sent: usize,
    running: bool,
}

impl Sink {
    fn open(ms: u64) -> Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 192_000,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: the playback thread owns the COM apartment and all service
        // interfaces. Windows converts the clip's PCM to the device mix format.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let client = device.Activate::<IAudioClient>(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                800_000,
                0,
                &format,
                None,
            )?;
            let capacity = client.GetBufferSize()? as usize;
            ensure!(capacity > 0, "empty render buffer");
            Ok(Self {
                render: client.GetService()?,
                client,
                capacity: capacity.min(80 * FRAMES_PER_MS),
                sent: ms as usize * FRAMES_PER_MS,
                running: false,
            })
        }
    }

    fn feed(&mut self, audio: &Audio, edit: &Edit) -> Result<u64> {
        // SAFETY: one writer, never more frames than the free space, and one
        // ReleaseBuffer for every GetBuffer on the same thread.
        unsafe {
            let queued = self.client.GetCurrentPadding()? as usize;
            let position = self.sent.saturating_sub(queued);
            let end = edit.end_ms as usize * FRAMES_PER_MS;
            let count = self
                .capacity
                .saturating_sub(queued)
                .min(end.saturating_sub(self.sent));
            if count > 0 {
                let samples = audio.mix(self.sent, count, &edit.gains);
                let ptr = self.render.GetBuffer(count as u32)?;
                std::ptr::copy_nonoverlapping(samples.as_ptr().cast::<u8>(), ptr, count * 4);
                self.render.ReleaseBuffer(count as u32, 0)?;
                self.sent += count;
                if !self.running {
                    self.client.Start()?;
                    self.running = true;
                }
            }
            Ok((position / FRAMES_PER_MS) as u64)
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        if self.running {
            // SAFETY: the client is still open, on the worker that started it.
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }
}
