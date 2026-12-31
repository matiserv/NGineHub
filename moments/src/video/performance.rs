//! Bounded recorder diagnostics. A timestamp travels with each submitted
//! frame until its H.264 packet reaches the ring builder, including time
//! blocked in WriteSample. No texture, packet or game identity is retained.
use super::SECOND;
use anyhow::{Result, ensure};
use ngine_core::moments::Performance;
use std::{collections::VecDeque, time::Instant};

#[derive(Default)]
struct Interval {
    start_ms: u64,
    encoded: u64,
    lost: u64,
    bytes: u64,
    latency_us: u64,
    timed: u64,
}

pub(super) struct Meter {
    reading: Performance,
    interval: Interval,
    next: Option<u64>,
    pending: VecDeque<(u64, Instant)>,
    changed_intervals: u8,
}

impl Meter {
    pub fn new(target_fps: u32) -> Self {
        Self {
            reading: Performance {
                target_fps,
                ..Default::default()
            },
            interval: Interval::default(),
            next: None,
            pending: VecDeque::new(),
            changed_intervals: 0,
        }
    }

    pub fn input(&mut self, slot: u64, elapsed_ms: u64, now: Instant) -> Result<()> {
        // The mux queue also limits the keyframe gap to five seconds.
        // Ensure the same bound if a driver stops delivering packets entirely.
        ensure!(
            self.pending.len() < self.reading.target_fps as usize * 5,
            "H.264 output stalled"
        );
        if let Some(next) = self.next {
            self.lost(slot.saturating_sub(next));
        } else {
            // Startup before WGC delivers its first frame isn't a lost frame.
            self.interval.start_ms = elapsed_ms;
        }
        self.pending.push_back((slot, now));
        self.next = Some(slot + 1);
        Ok(())
    }

    fn lost(&mut self, count: u64) {
        self.reading.dropped += count;
        self.interval.lost += count;
    }

    pub fn output(&mut self, pts: i64, size: usize, now: Instant) {
        // The recorder requests zero B-frames and the queue requires
        // monotonically increasing presentation times. Only count an encoder
        // loss when a later output has overtaken a submitted sample.
        let frame = (pts.max(0) as u64 * u64::from(self.reading.target_fps) + SECOND as u64 / 2)
            / SECOND as u64;
        while let Some(&(slot, sent)) = self.pending.front() {
            if slot > frame {
                break;
            }
            self.pending.pop_front();
            if slot == frame {
                self.interval.latency_us += now.saturating_duration_since(sent).as_micros() as u64;
                self.interval.timed += 1;
                break;
            }
            self.lost(1);
        }
        self.reading.encoded += 1;
        self.interval.encoded += 1;
        self.interval.bytes += size as u64;
    }

    pub fn sample(&mut self, ms: u64, repeated: u64, ring_bytes: usize) -> Performance {
        let r = &mut self.reading;
        r.elapsed_ms = ms;
        r.repeated = repeated;
        r.buffer_bytes = ring_bytes as u64;
        r.pending = self.pending.len() as u32;
        let duration = ms.saturating_sub(self.interval.start_ms);
        if self.next.is_none() || duration < 1000 {
            return *r;
        }
        let interval = std::mem::replace(
            &mut self.interval,
            Interval {
                start_ms: ms,
                ..Default::default()
            },
        );
        let fps = ((interval.encoded * 10_000 + duration / 2) / duration) as u32;
        r.fps_tenths = Some(fps);
        r.bitrate_kbps = Some(((interval.bytes * 8 + duration / 2) / duration) as u32);
        r.latency_ms = interval
            .latency_us
            .checked_div(interval.timed)
            .map(|mean| ((mean + 500) / 1000) as u32);
        // Require two consecutive one-second windows both to trigger and to
        // clear the warning. A delayed packet or static image is not overload.
        let pressure = fps < r.target_fps * 9
            || interval.lost * 20_000 > duration * u64::from(r.target_fps)
            || r.pending * 2 > r.target_fps
            || r.latency_ms.is_some_and(|delay| delay > 500);
        if pressure == r.overloaded {
            self.changed_intervals = 0;
        } else {
            self.changed_intervals += 1;
            if self.changed_intervals == 2 {
                r.overloaded = pressure;
                if pressure {
                    r.overload_events = r.overload_events.saturating_add(1);
                }
                self.changed_intervals = 0;
            }
        }
        *r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn push(m: &mut Meter, slot: u64, base: Instant, deliver: bool) {
        let ms = slot * 1_000 / 30;
        let at = base + Duration::from_millis(ms);
        m.input(slot, ms, at).unwrap();
        if deliver {
            m.output(
                slot as i64 * SECOND / 30,
                25_000,
                at + Duration::from_millis(12),
            );
        }
    }

    #[test]
    fn static_window_is_full_speed_and_startup_is_not_a_drop() {
        let base = Instant::now();
        let mut m = Meter::new(30);
        assert_eq!(m.sample(1000, 0, 0).fps_tenths, None);
        for i in 30..60 {
            push(&mut m, i, base, true);
        }
        let stats = m.sample(2000, 29, 1000);
        assert_eq!(stats.fps_tenths, Some(300));
        assert_eq!(stats.bitrate_kbps, Some(6000));
        assert_eq!(stats.latency_ms, Some(12));
        assert_eq!(stats.buffer_bytes, 1000);
        assert_eq!((stats.encoded, stats.dropped, stats.repeated), (30, 0, 29));
        assert!(!stats.overloaded);
    }

    #[test]
    fn distinguish_poll_stall_from_encoder_backlog_and_confirmed_loss() {
        let base = Instant::now();
        let mut m = Meter::new(30);
        push(&mut m, 0, base, true);
        push(&mut m, 3, base, false);
        let stats = m.sample(110, 0, 0);
        assert_eq!((stats.dropped, stats.pending), (2, 1));
        push(&mut m, 4, base, true);
        let stats = m.sample(150, 0, 0);
        assert_eq!((stats.encoded, stats.dropped, stats.pending), (2, 3, 0));
    }

    #[test]
    fn transient_slowdown_is_not_an_overload_and_hysteresis_counts_episodes_once() {
        let base = Instant::now();
        let mut m = Meter::new(30);
        let mut period = 0;
        let mut tick = |bad: bool| {
            let start = period * 30;
            for slot in (start..start + 30).step_by(if bad { 2 } else { 1 }) {
                push(&mut m, slot, base, true);
            }
            period += 1;
            let p = m.sample(period * 1000, 0, 0);
            (p.overloaded, p.overload_events)
        };
        assert_eq!(tick(true), (false, 0));
        assert_eq!(tick(false), (false, 0));
        assert_eq!(tick(true), (false, 0));
        assert_eq!(tick(true), (true, 1));
        assert_eq!(tick(true), (true, 1));
        assert_eq!(tick(false), (true, 1));
        assert_eq!(tick(false), (false, 1));
        assert_eq!(tick(true), (false, 1));
        assert_eq!(tick(true), (true, 2));
    }

    #[test]
    fn hung_encoder_is_bounded_and_reports_no_fabricated_latency() {
        let base = Instant::now();
        let mut m = Meter::new(30);
        for slot in 0..150 {
            push(&mut m, slot, base, false);
        }
        let stats = m.sample(5000, 0, 0);
        assert_eq!(stats.pending, 150);
        assert_eq!(stats.fps_tenths, Some(0));
        assert_eq!(stats.latency_ms, None);
        assert!(m.input(150, 5000, base).is_err());
    }
}
