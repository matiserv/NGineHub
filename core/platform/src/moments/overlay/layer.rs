//! One native worker while the panel is visible. The caller publishes only
//! revised frames, and refreshes the lease even for unchanged data. A stalled
//! telemetry provider cannot keep the overlay visible after a focus change.
use super::{
    Placement, Popup, Window,
    geometry::{Pixels, locate},
    still_active,
};
use std::{
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::Foundation::HWND;

#[cfg(test)]
mod desktop;

const LEASE: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Layer(Option<Live>);

#[derive(Clone, PartialEq, Eq)]
struct Surface {
    target: Window,
    placement: Placement,
    logical: [u32; 2],
    physical: [u32; 2],
}

struct Frame {
    revision: u64,
    expires: Instant,
    pixels: Option<Vec<u8>>,
}

impl Frame {
    fn new(revision: u64, pixels: Vec<u8>) -> Self {
        Self {
            revision,
            expires: Instant::now() + LEASE,
            pixels: Some(pixels),
        }
    }

    fn keep(&mut self, revision: u64, now: Instant) -> bool {
        if self.revision != revision || now >= self.expires {
            return false;
        }
        self.expires = now + LEASE;
        true
    }
}

struct Live {
    surface: Surface,
    // At most one RGBA buffer is waiting to replace the native bitmap.
    pending: Arc<Mutex<Option<Frame>>>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Live {
    fn start(surface: Surface, frame: Frame) -> Option<Self> {
        let pending = Arc::new(Mutex::new(Some(frame)));
        let queue = pending.clone();
        let geometry = surface.clone();
        let worker = thread::Builder::new()
            .name("game-overlay".into())
            .spawn(move || {
                let _scope = Pixels::enter();
                if let Some(popup) = Popup::create() {
                    geometry.present(&popup, &queue);
                }
            })
            .ok()?;
        Some(Self {
            surface,
            pending,
            worker: Some(worker),
        })
    }

    fn current(&self, surface: &Surface) -> bool {
        self.surface == *surface && self.worker.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Surface {
    fn present(&self, popup: &Popup, pending: &Mutex<Option<Frame>>) {
        let hwnd = HWND(self.target.hwnd as _);
        let mut last = None;
        while still_active(&self.target) {
            let pixels = {
                let Ok(mut pending) = pending.lock() else {
                    break;
                };
                let Some(frame) = pending.as_mut() else { break };
                if Instant::now() >= frame.expires {
                    break;
                }
                frame.pixels.take()
            };
            let Some(at) = locate(hwnd, self.logical, &self.placement) else {
                break;
            };
            if at.size != self.physical {
                break;
            }
            if let Some(bytes) = pixels {
                if !popup.draw(at.size, bytes) {
                    break;
                }
                #[cfg(test)]
                desktop::drawn(popup);
            }
            if last != Some(at) {
                if !still_active(&self.target) || !popup.place(at) {
                    break;
                }
                last = Some(at);
            }
            if !popup.wait() {
                break;
            }
        }
    }
}

impl Layer {
    /// Refresh while content is visible, at least once per second. The paint
    /// callback runs on the caller's thread, and only for a new revision or
    /// surface. A move without a size change reuses the native bitmap.
    pub fn update(
        &mut self,
        target: &Window,
        placement: Placement,
        logical: [u32; 2],
        revision: u64,
        paint: impl FnOnce(u32, u32) -> Vec<u8>,
    ) -> bool {
        let at = {
            let _scope = Pixels::enter();
            still_active(target)
                .then(|| locate(HWND(target.hwnd as _), logical, &placement))
                .flatten()
        };
        let Some(at) = at else {
            self.clear();
            return false;
        };
        let surface = Surface {
            target: target.clone(),
            placement,
            logical,
            physical: at.size,
        };
        if let Some(live) = self.0.as_ref().filter(|live| live.current(&surface)) {
            if let Ok(mut pending) = live.pending.lock()
                && let Some(frame) = pending.as_mut()
                && frame.keep(revision, Instant::now())
            {
                return true;
            }
        } else {
            self.clear();
        }
        let [w, h] = at.size;
        let pixels = paint(w, h);
        if pixels.len() != (w * h * 4) as usize || !still_active(target) {
            self.clear();
            return false;
        }
        let frame = Frame::new(revision, pixels);
        if let Some(live) = self.0.as_ref().filter(|live| live.current(&surface))
            && let Ok(mut pending) = live.pending.lock()
        {
            *pending = Some(frame);
            return true;
        }
        self.clear();
        self.0 = Live::start(surface, frame);
        self.0.is_some()
    }

    /// Wait for removal before another game can acquire the same layer.
    pub fn clear(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lease_renews_a_quiet_panel_without_replaying_or_repainting() {
        let mut frame = Frame::new(1, vec![42]);
        let at = frame.expires - Duration::from_millis(10);
        assert!(frame.keep(1, at));
        assert_eq!(frame.pixels.take().unwrap(), [42]);
        assert!(frame.keep(1, at + Duration::from_millis(50)));
        assert!(frame.pixels.is_none());
        assert!(!frame.keep(2, at + Duration::from_millis(70)));
        assert!(!frame.keep(1, at + Duration::from_secs(2)));
    }

    #[test]
    fn stale_windows_never_paint_or_start_a_worker() {
        let window = Window {
            hwnd: 0,
            pid: 0,
            started: 0,
            path: Default::default(),
            class: String::new(),
            title: String::new(),
        };
        let mut layer = Layer::default();
        assert!(!layer.update(
            &window,
            Placement::default(),
            [488, 340],
            1,
            |_, _| unreachable!()
        ));
        assert!(layer.0.is_none());
        layer.clear();
    }
}
