use super::*;

/// A key frame is the first frame of the *next* segment. Delay publication
/// until every audio encoder has also delivered its preceding packets.
#[derive(Default)]
pub(super) struct Queue {
    header: Arc<[u8]>,
    video: Vec<Packet>,
    tracks: Vec<Track>,
    audio: Vec<Vec<Packet>>,
    split: Option<usize>,
    bytes: usize,
}

impl Queue {
    pub fn new(tracks: Vec<Track>) -> Self {
        Self {
            audio: tracks.iter().map(|_| Vec::new()).collect(),
            tracks,
            ..Default::default()
        }
    }

    pub fn push(&mut self, packet: Packet, audio_index: Option<usize>) -> Result<()> {
        self.bytes += packet.data.len();
        ensure!(
            self.bytes <= 32 * 1024 * 1024
                && self.video.len() + self.audio.iter().map(Vec::len).sum::<usize>() < 2048,
            "encoder did not produce bounded segments"
        );
        if let Some(index) = audio_index {
            let channel = self.audio.get_mut(index).context("unknown audio track")?;
            ensure!(
                channel.last().is_none_or(|a| a.pts < packet.pts),
                "non-monotonic audio"
            );
            channel.push(packet);
        } else {
            if packet.idr() {
                if self.video.is_empty() {
                    self.header = configuration(&packet.data);
                } else {
                    self.split.get_or_insert(self.video.len());
                }
            } else {
                ensure!(!self.video.is_empty(), "expected initial H.264 keyframe");
            }
            ensure!(
                self.video.last().is_none_or(|v| v.pts < packet.pts),
                "non-monotonic video"
            );
            self.video.push(packet);
        }
        Ok(())
    }

    /// Finalize may deliver several keyframes at once. Preserve all complete
    /// boundaries before flushing the partial tail, just as on a normal tick.
    pub fn finish(&mut self, format: Format, elapsed_ms: u64) -> Result<Vec<Segment>> {
        let mut segments = Vec::new();
        while let Some(segment) = self.take(format, None)? {
            segments.push(segment);
        }
        segments.extend(self.take(format, Some(elapsed_ms))?);
        Ok(segments)
    }

    pub fn take(&mut self, format: Format, finish_ms: Option<u64>) -> Result<Option<Segment>> {
        let Some(first) = self.video.first() else {
            return Ok(None);
        };
        let start = first.pts;
        let (index, end) = if let Some(ms) = finish_ms {
            (
                self.video.len(),
                (ms as i64 * MILLIS).max(self.video.last().unwrap().pts + MILLIS),
            )
        } else if let Some(index) = self.split {
            let end = self.video[index].pts;
            if self
                .audio
                .iter()
                .any(|channel| channel.last().is_none_or(|p| p.pts < end))
            {
                return Ok(None);
            }
            (index, end)
        } else {
            ensure!(
                self.video.last().unwrap().pts - start < 5 * SECOND,
                "H.264 keyframe timeout"
            );
            return Ok(None);
        };
        let video = self.video.drain(..index).collect::<Vec<_>>();
        let audio = self
            .audio
            .iter_mut()
            .map(|channel| {
                let audio_end = channel.partition_point(|p| p.pts < end);
                channel
                    .drain(..audio_end)
                    .filter(|p| p.pts >= start)
                    .collect::<Vec<_>>()
            })
            .collect();
        self.split = self
            .video
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, p)| p.idr())
            .map(|(i, _)| i);
        self.bytes = self
            .video
            .iter()
            .chain(self.audio.iter().flatten())
            .map(|p| p.data.len())
            .sum();
        Ok(Some(Segment {
            start_ms: (start / MILLIS) as u64,
            end_ms: (end / MILLIS) as u64,
            format,
            header: self.header.clone(),
            tracks: self.tracks.clone(),
            video,
            audio,
        }))
    }
}

/// Keep SPS and PPS so saving can start at any later IDR, even if a driver
/// only supplies parameter sets on the very first frame.
fn configuration(bytes: &[u8]) -> Arc<[u8]> {
    let mut result = Vec::new();
    let mut begin = None;
    for (i, chunk) in bytes.windows(4).enumerate() {
        if chunk[..3] != [0, 0, 1] {
            continue;
        }
        if let Some(start) = begin.take() {
            let end = if bytes[i - 1] == 0 { i - 1 } else { i };
            result.extend_from_slice(&[0, 0, 0, 1]);
            result.extend_from_slice(&bytes[start..end]);
        }
        match chunk[3] & 31 {
            7 | 8 => begin = Some(i + 3),
            1..=5 => break,
            _ => {}
        }
    }
    result.into()
}
