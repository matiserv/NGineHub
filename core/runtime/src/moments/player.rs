//! Native clip preview. A single worker owns Media Foundation and WASAPI.
//! Scrubbing replaces the pending position rather than queuing work per pixel.
pub mod decode;
mod output;

use super::{Clip, Edit, Failure};
use anyhow::{Context, Result, ensure};
use decode::{Audio, Runtime, Video};
use output::Clock;
use std::{
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
use windows::Win32::Media::MediaFoundation::IMFSample;

/// Opaque BGRA8, top-down and tightly packed for GPUI.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Default, Clone)]
pub struct State {
    pub position_ms: u64,
    pub playing: bool,
    pub loading: bool,
    pub error: Option<Failure>,
    pub frame: Option<Arc<Frame>>,
    pub audio_unavailable: bool,
    /// Also true for legacy clips whose metadata assumed one mixed stream.
    pub silent: bool,
}

struct Controls {
    state: State,
    edit: Edit,
    seek: Option<u64>,
    reset: bool,
    closed: bool,
}

impl Controls {
    fn request_seek(&mut self, ms: u64) {
        self.seek = Some(ms);
        self.state.position_ms = ms;
        self.state.loading = true;
        self.reset = true;
    }

    fn keep_in_range(&mut self) {
        if !(self.edit.start_ms..self.edit.end_ms).contains(&self.state.position_ms) {
            self.request_seek(self.edit.start_ms);
        }
    }
}

struct Shared {
    clip: Clip,
    controls: Mutex<Controls>,
    wake: Condvar,
}

pub struct Player(Arc<Shared>);

impl Player {
    /// Returns immediately. No endpoint is opened until Play.
    pub fn open(clip: &Clip) -> Self {
        let shared = Arc::new(Shared {
            clip: clip.clone(),
            controls: Mutex::new(Controls {
                state: State {
                    loading: true,
                    ..Default::default()
                },
                edit: Edit::new(clip),
                seek: None,
                reset: false,
                closed: false,
            }),
            wake: Condvar::new(),
        });
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("moments-preview".into())
            .spawn(move || {
                if worker.run().is_err() {
                    worker.fail();
                }
            });
        if thread.is_err() {
            shared.fail();
        }
        Self(shared)
    }

    fn update(&self, change: impl FnOnce(&mut Controls)) {
        let mut controls = self.0.controls.lock().unwrap();
        if controls.state.error.is_none() {
            change(&mut controls);
            self.0.wake.notify_one();
        }
    }

    pub fn play(&self) {
        self.update(|c| {
            c.keep_in_range();
            c.state.playing = true;
        });
    }

    pub fn pause(&self) {
        self.update(|c| {
            c.state.playing = false;
            c.reset = true;
        });
    }

    /// Paused scrubbing can inspect discarded footage to extend the trim.
    pub fn seek(&self, ms: u64) {
        self.update(|c| {
            let ms = if c.state.playing {
                ms.clamp(c.edit.start_ms, c.edit.end_ms)
            } else {
                ms.min(self.0.clip.duration_ms)
            };
            c.request_seek(ms);
        });
    }

    pub fn edit(&self, edit: Edit) {
        if !edit.valid(&self.0.clip) {
            return;
        }
        self.update(|c| {
            // Discard buffered samples beyond a newly shortened trim. Gains
            // alone simply take effect at the next audio refill.
            c.reset |= c.edit.end_ms != edit.end_ms;
            c.edit = edit;
            if c.state.playing {
                c.keep_in_range();
            }
        });
    }

    pub fn snapshot(&self) -> State {
        self.0.controls.lock().unwrap().state.clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.0.controls.lock().unwrap().closed = true;
        self.0.wake.notify_one();
    }
}

impl Shared {
    fn fail(&self) {
        let mut controls = self.controls.lock().unwrap();
        controls.state.loading = false;
        controls.state.playing = false;
        controls.state.error = Some(Failure::Playback);
    }

    fn run(&self) -> Result<()> {
        ensure!(
            Edit::new(&self.clip).valid(&self.clip),
            "invalid preview range"
        );
        let _runtime = Runtime::new()?;
        let video = Video::preview(&self.clip.movie)?;
        let (_, first) = video.read()?.context("empty video")?;
        let frame = Arc::new(video.frame(&first)?);
        drop(first);
        self.controls.lock().unwrap().state.frame = Some(frame);

        // A missing audio codec must not prevent a visual preview.
        let audio = Audio::load(&self.clip, || self.controls.lock().unwrap().closed);
        let audio_failed = audio.is_err();
        let audio = audio.unwrap_or_default();
        {
            let mut c = self.controls.lock().unwrap();
            c.state.audio_unavailable = audio_failed;
            c.state.silent = !audio_failed && audio.silent();
            c.state.loading = c.seek.is_some();
        }

        let mut preview = Preview {
            video,
            pending: None,
            ended: false,
        };
        let mut clock: Option<Clock> = None;
        loop {
            let mut c = self.controls.lock().unwrap();
            if c.closed {
                return Ok(());
            }
            if c.reset {
                c.reset = false;
                drop(c);
                clock = None;
                continue;
            }
            if let Some(ms) = c.seek.take() {
                drop(c);
                let frame = preview.seek(ms, || {
                    let c = self.controls.lock().unwrap();
                    c.closed || c.seek.is_some()
                })?;
                let mut c = self.controls.lock().unwrap();
                if c.seek.is_none() {
                    c.state.frame = frame;
                    c.state.loading = false;
                }
                continue;
            }
            if !c.state.playing {
                drop(self.wake.wait(c).unwrap());
                continue;
            }
            let start = c.state.position_ms;
            let edit = c.edit.clone();
            drop(c);

            let clock = clock.get_or_insert_with(|| Clock::start(start, &audio));
            let (now, unavailable) = clock.tick(&audio, &edit);
            let ms = now.min(edit.end_ms);
            let frame = preview.advance(ms.min(edit.end_ms - 1))?;
            let mut c = self.controls.lock().unwrap();
            if c.reset || c.closed {
                continue;
            }
            c.state.audio_unavailable = audio_failed || unavailable;
            c.state.position_ms = ms;
            if let Some(frame) = frame {
                c.state.frame = Some(frame);
            }
            if ms >= edit.end_ms {
                c.state.playing = false;
                c.reset = true;
                continue;
            }
            drop(self.wake.wait_timeout(c, Duration::from_millis(8)).unwrap());
        }
    }
}

/// Keep only the next presentation sample. During a seek, decode intervening
/// frames but only copy the one the Hub will actually display.
struct Preview {
    video: Video,
    pending: Option<(i64, IMFSample)>,
    ended: bool,
}

impl Preview {
    fn seek(&mut self, ms: u64, cancelled: impl Fn() -> bool) -> Result<Option<Arc<Frame>>> {
        self.pending = None;
        self.ended = false;
        self.video.seek(ms.saturating_sub(1))?;
        let (_, mut current) = self.video.read()?.context("missing seek frame")?;
        while !cancelled() {
            match self.video.read()? {
                Some((pts, sample)) if pts <= ms as i64 * 10_000 => current = sample,
                other => {
                    self.ended = other.is_none();
                    self.pending = other;
                    return Ok(Some(Arc::new(self.video.frame(&current)?)));
                }
            }
        }
        Ok(None)
    }

    fn advance(&mut self, ms: u64) -> Result<Option<Arc<Frame>>> {
        let mut latest = None;
        // Limit catch-up work per tick so a slow decoder cannot starve the
        // render buffer or make pause and close wait for the rest of the clip.
        for _ in 0..4 {
            if self.ended {
                break;
            }
            if self.pending.is_none() {
                self.pending = self.video.read()?;
                self.ended = self.pending.is_none();
            }
            if self
                .pending
                .as_ref()
                .is_none_or(|(pts, _)| *pts > ms as i64 * 10_000)
            {
                break;
            }
            latest = self.pending.take();
        }
        latest
            .map(|(_, sample)| self.video.frame(&sample).map(Arc::new))
            .transpose()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_scrubs_coalesce_and_play_restarts_at_trim() {
        let mut c = Controls {
            state: State::default(),
            edit: Edit {
                start_ms: 300,
                end_ms: 800,
                gains: vec![],
            },
            seek: None,
            reset: false,
            closed: false,
        };
        c.request_seek(100);
        c.request_seek(400);
        c.keep_in_range();
        assert_eq!(c.seek, Some(400));
        assert!(c.state.loading && c.reset);
        for ms in [250, 800, 900] {
            c.request_seek(ms);
            assert_eq!(c.state.position_ms, ms);
            c.keep_in_range();
            assert_eq!(c.seek, Some(300));
            assert_eq!(c.state.position_ms, 300);
        }
    }
}
