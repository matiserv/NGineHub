//! Capture and encode on the recorder's MTA. Only ordinary owned encoded
//! packets may cross to the file worker. No frames, audio or pixels go over IPC.
mod capture;
mod encode;
pub(crate) mod export;
mod movie;
mod performance;
mod queue;
pub use movie::save;
#[cfg(test)]
pub(crate) mod tests;

use anyhow::{Context, Result, ensure};
use ngine_core::moments::Track;
use std::sync::Arc;
use windows::Win32::{
    Media::MediaFoundation::*,
    System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};

/// Media Foundation uses 100 ns units.
const SECOND: i64 = 10_000_000;
const MILLIS: i64 = SECOND / 1000;

pub(crate) struct Runtime;
impl Runtime {
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: Balanced on the same thread, including initialization failure.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                RoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: Runtime outlives all MF objects on this MTA.
        unsafe {
            let _ = MFShutdown();
            RoUninitialize();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Format {
    width: u32,
    height: u32,
    fps: u32,
    sound: bool,
}

#[derive(Debug)]
struct Packet {
    pts: i64,
    duration: i64,
    data: Box<[u8]>,
}

impl Packet {
    /// Only an H.264 IDR picture can start an independently decodable segment.
    /// NAL units carry Annex B start codes of three or four bytes.
    fn idr(&self) -> bool {
        self.data
            .windows(4)
            .filter(|chunk| chunk[..3] == [0, 0, 1])
            .map(|chunk| chunk[3] & 31)
            .find(|ty| (1..=5).contains(ty))
            == Some(5)
    }
}

pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    format: Format,
    header: Arc<[u8]>,
    video: Vec<Packet>,
    pub tracks: Vec<Track>,
    audio: Vec<Vec<Packet>>,
}

impl Segment {
    pub fn bytes(&self) -> usize {
        self.video
            .iter()
            .chain(self.audio.iter().flatten())
            .map(|p| p.data.len())
            .sum::<usize>()
            + (self.video.capacity() + self.audio.iter().map(Vec::capacity).sum::<usize>())
                * size_of::<Packet>()
            + self.tracks.capacity() * size_of::<Track>()
            + self.audio.capacity() * size_of::<Vec<Packet>>()
            + size_of::<Self>()
            + self.header.len()
    }
}

pub struct Recorder {
    format: Format,
    capture: Option<capture::Capture>,
    video: encode::Encoder,
    audio: Vec<encode::Encoder>,
    queue: queue::Queue,
    meter: performance::Meter,
    next_frame: u64,
    audio_ms: u64,
    // Last to drop, after capture and all encoders.
    _runtime: Runtime,
}

impl Recorder {
    pub fn new(hwnd: isize, high: bool, tracks: Vec<Track>) -> Result<Self> {
        let runtime = Runtime::new()?;
        let (width, height, fps) = if high {
            (1920, 1080, 60)
        } else {
            (1280, 720, 30)
        };
        let format = Format {
            width,
            height,
            fps,
            sound: !tracks.is_empty(),
        };
        let capture = capture::Capture::new(hwnd, format).context("Windows.Graphics.Capture")?;
        let manager = capture.manager()?;
        let video = encode::Encoder::new(format, true, Some(&manager)).context("H.264")?;
        let audio = tracks
            .iter()
            .map(|_| encode::Encoder::new(format, false, None))
            .collect::<Result<_>>()
            .context("AAC")?;
        capture.start()?;
        Ok(Self {
            format,
            capture: Some(capture),
            video,
            audio,
            queue: queue::Queue::new(tracks),
            meter: performance::Meter::new(fps),
            next_frame: 0,
            audio_ms: 0,
            _runtime: runtime,
        })
    }

    pub fn tick(&mut self, elapsed_ms: u64, pcm: &[Vec<i16>]) -> Result<Option<Segment>> {
        let fps = u64::from(self.format.fps);
        let frame = elapsed_ms * fps / 1000;
        if frame >= self.next_frame {
            let at = frame as i64 * SECOND / fps as i64;
            let duration = (frame + 1) as i64 * SECOND / fps as i64 - at;
            if let Some(sample) = self.capture.as_mut().unwrap().next(at, duration)? {
                self.meter
                    .input(frame, elapsed_ms, std::time::Instant::now())?;
                self.video.push(&sample).context("H.264 frame")?;
                // Never burst unbounded duplicate frames to catch up with a stall.
                self.next_frame = frame + 1;
            } else {
                ensure!(elapsed_ms < 3000, "window capture returned no frames");
            }
        }
        self.feed_audio(elapsed_ms, pcm, false)?;
        self.collect()
    }

    fn feed_audio(&mut self, elapsed: u64, pcm: &[Vec<i16>], finish: bool) -> Result<()> {
        if self.audio.is_empty() {
            return Ok(());
        }
        // The mixer holds back a short tail for endpoint jitter. At shutdown,
        // fill the tail with silence without fetching any new input.
        const CHANNEL_SAMPLES_MS: usize = 48 * 2;
        let due = if finish {
            elapsed
        } else {
            elapsed.saturating_sub(crate::audio::LOOKBEHIND_MS)
        };
        let ms = due.saturating_sub(self.audio_ms);
        if ms == 0 {
            return Ok(());
        }
        ensure!(ms <= 2000, "audio clock gap");
        ensure!(
            finish || pcm.len() == self.audio.len(),
            "unexpected audio track count"
        );
        for (index, track) in self.audio.iter().enumerate() {
            let pcm = pcm.get(index).map_or(&[][..], Vec::as_slice);
            let count = ms as usize * CHANNEL_SAMPLES_MS;
            ensure!(
                pcm.len() <= count && pcm.len().is_multiple_of(2),
                "unexpected audio packet length"
            );
            let mut padded;
            let samples = if pcm.len() < count {
                padded = vec![0i16; count - pcm.len()];
                padded.extend_from_slice(pcm);
                &padded[..]
            } else {
                pcm
            };
            // SAFETY: PCM is little-endian i16 on Windows. The byte slice's
            // lifetime is confined to this copy into a new Media Foundation buffer.
            let bytes = unsafe {
                std::slice::from_raw_parts(samples.as_ptr().cast::<u8>(), size_of_val(samples))
            };
            track.push(&encode::sample(
                bytes,
                self.audio_ms as i64 * MILLIS,
                ms as i64 * MILLIS,
            )?)?;
        }
        self.audio_ms = due;
        Ok(())
    }

    fn collect(&mut self) -> Result<Option<Segment>> {
        self.drain()?;
        self.queue.take(self.format, None)
    }

    fn drain(&mut self) -> Result<()> {
        for p in self.video.drain() {
            self.meter
                .output(p.pts, p.data.len(), std::time::Instant::now());
            self.queue.push(p, None)?;
        }
        for (index, audio) in self.audio.iter().enumerate() {
            for p in audio.drain() {
                self.queue.push(p, Some(index))?;
            }
        }
        Ok(())
    }

    pub fn performance(
        &mut self,
        elapsed_ms: u64,
        ring_bytes: usize,
    ) -> ngine_core::moments::Performance {
        let reused = self
            .capture
            .as_ref()
            .map_or(0, |capture| capture.reused_ticks);
        self.meter.sample(elapsed_ms, reused, ring_bytes)
    }

    pub fn close_capture(&mut self) {
        self.capture = None;
    }

    pub fn finish(mut self, elapsed_ms: u64) -> Result<Vec<Segment>> {
        // Close WGC *before* any draining or MP4 work on a focus loss.
        self.close_capture();
        if self.next_frame == 0 {
            return Ok(Vec::new());
        }
        self.video.finish()?;
        self.feed_audio(elapsed_ms, &[], true)?;
        for audio in &self.audio {
            audio.finish()?;
        }
        self.drain()?;
        self.queue.finish(self.format, elapsed_ms)
    }
}
