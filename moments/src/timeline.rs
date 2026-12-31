//! Monotonic session milliseconds. No media or wall clock is needed to
//! arbitrate overlapping highlights, retries and the post-roll cutoff.
use ngine_core::moments::{Kind, Marker};
use std::collections::VecDeque;

pub const MAX_MS: u64 = 90_000;
pub struct Cut {
    pub start: u64,
    pub end: u64,
    pub markers: Vec<Marker>,
}

pub struct Timeline {
    before: u64,
    after: u64,
    last_auto: ngine_core::moments::feed::Sequence,
    windows: VecDeque<Cut>,
}

impl Timeline {
    pub fn new(before: u32, after: u32) -> Self {
        Self {
            before: u64::from(before) * 1000,
            after: u64::from(after) * 1000,
            last_auto: Default::default(),
            windows: VecDeque::new(),
        }
    }

    pub fn push(&mut self, marker: Marker) {
        if marker.kind != Kind::Manual && !self.last_auto.accept(&marker) {
            return;
        }
        let at = marker.at_ms;
        if let Some(window) = self.windows.back_mut()
            && at >= window.start
            && at <= window.end
            && at < window.start + MAX_MS
        {
            window.end = window.end.max(at + self.after).min(window.start + MAX_MS);
            window.markers.push(marker);
            return;
        }
        self.windows.push_back(Cut {
            start: at.saturating_sub(self.before),
            end: at + self.after,
            markers: vec![marker],
        });
    }

    pub fn due(&mut self, until: u64, force: bool) -> Option<Cut> {
        if self.windows.front()?.end > until && !force {
            return None;
        }
        let mut cut = self.windows.pop_front()?;
        cut.end = cut.end.min(until);
        Some(cut)
    }

    pub fn keep_since(&self, now: u64) -> u64 {
        // Leave headroom for packet delivery, encoder delay and the next IDR.
        let idle = now.saturating_sub(self.before + 5000);
        self.windows.front().map_or(idle, |w| w.start.min(idle))
    }

    pub fn saving(&self) -> bool {
        !self.windows.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn action(t: u64, id: u64) -> Marker {
        Marker {
            at_ms: t * 1000,
            event_id: id,
            router_session: 17,
            custom_topic: None,
            kind: Kind::Kill,
        }
    }

    #[test]
    fn router_restarts_can_reuse_a_number_but_not_replay_a_session() {
        let mut s = Timeline::new(30, 10);
        s.push(action(60, 99));
        let next = Marker {
            router_session: 18,
            ..action(61, 1)
        };
        s.push(next.clone());
        s.push(action(62, 99));
        s.push(next.clone());
        assert_eq!(s.due(71000, false).unwrap().markers, [action(60, 99), next]);
    }

    #[test]
    fn overlapping_kills_share_one_file_but_keep_their_ids() {
        let mut s = Timeline::new(30, 10);
        s.push(action(60, 1));
        s.push(action(66, 2));
        s.push(action(67, 1));
        assert!(s.due(75000, false).is_none());
        let cut = s.due(76000, false).unwrap();
        assert_eq!((cut.start, cut.end), (30000, 76000));
        assert_eq!(cut.markers, [action(60, 1), action(66, 2)]);
        assert!(!s.saving());
    }

    #[test]
    fn maximum_span_starts_a_new_clip_and_focus_loss_shortens_it() {
        let mut s = Timeline::new(30, 10);
        for at in (60..=120).step_by(5) {
            s.push(action(at, at));
        }
        let a = s.due(120000, false).unwrap();
        assert_eq!(a.end - a.start, 90000);
        let b = s.due(121000, true).unwrap();
        assert_eq!(b.end, 121000);
        assert_eq!(b.markers, [action(120, 120)]);
    }

    #[test]
    fn manual_markers_have_no_id_and_early_capture_starts_at_zero() {
        let mut s = Timeline::new(30, 10);
        assert!(s.due(100, true).is_none());
        for at in [0, 1] {
            s.push(Marker {
                kind: Kind::Manual,
                ..action(at, 0)
            })
        }
        let cut = s.due(2000, true).unwrap();
        assert_eq!((cut.start, cut.end, cut.markers.len()), (0, 2000, 2));
    }
}
