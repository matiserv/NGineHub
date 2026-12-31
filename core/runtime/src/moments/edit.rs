use super::{Clip, Track};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Percentage for each audio stream in file order. A zero gain mutes it.
    pub gains: Vec<u32>,
}

impl Edit {
    pub fn new(clip: &Clip) -> Self {
        Self {
            start_ms: 0,
            end_ms: clip.duration_ms,
            gains: clip
                .tracks
                .iter()
                .map(|t| {
                    if *t == Track::Mix && clip.tracks.len() > 1 {
                        0
                    } else {
                        100
                    }
                })
                .collect(),
        }
    }

    pub fn valid(&self, clip: &Clip) -> bool {
        self.start_ms < self.end_ms
            && self.end_ms <= clip.duration_ms
            && self.end_ms - self.start_ms >= clip.duration_ms.min(100)
            && clip.duration_ms <= 90_000
            && self.gains.len() == clip.tracks.len()
            && self.gains.iter().all(|&value| value <= 150)
            && (clip.tracks.len() <= 1 || self.gains[0] == 0)
    }
}
