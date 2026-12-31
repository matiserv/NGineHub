//! All WASAPI clients produce interleaved stereo PCM at the same nominal
//! sample rate. Their packet cadence and hardware clocks are independent.
use super::{CHANNELS, LOOKBEHIND_MS, MAX_FRAMES, RATE};
use std::collections::VecDeque;

const FRAMES_MS: usize = RATE as usize / 1000;
const JITTER: usize = 12 * FRAMES_MS * CHANNELS;

struct Track {
    enabled: bool,
    gain: i32,
    pending: VecDeque<i16>,
}

impl Track {
    fn new(gain: Option<u32>) -> Self {
        Self {
            enabled: gain.is_some(),
            gain: gain.unwrap_or_default().min(150) as i32,
            pending: VecDeque::new(),
        }
    }

    /// The end of a new packet should be near the current session time.
    /// Keep adjacent packets contiguous through ordinary scheduler jitter.
    /// On a larger gap, fill silence before the next packet. Trim a leading
    /// overlap rather than letting clock drift build up over a long match.
    fn append(&mut self, until_now: usize, input: &[i16]) {
        if self.gain == 0 || input.is_empty() {
            return;
        }
        let even = &input[..input.len() / CHANNELS * CHANNELS];
        let samples = until_now.min(even.len());
        let start = until_now - samples;
        if self.pending.is_empty() || self.pending.len().abs_diff(start) > JITTER {
            self.pending.resize(start, 0);
        }
        self.pending.extend(&even[even.len() - samples..]);
    }

    fn next(&mut self) -> i32 {
        i32::from(self.pending.pop_front().unwrap_or_default()) * self.gain
    }
}

pub struct Mixer {
    game: Track,
    mic: Track,
    discord: Track,
    mic_muted: bool,
    cursor: u64,
    sources: usize,
}

impl Mixer {
    /// One mixer per uninterrupted foreground capture session. On pause or
    /// loss of focus drop all WASAPI streams and this mixer. Do not feed a
    /// previous session's backlog into a new video timeline.
    pub fn new(game_gain: Option<u32>, mic_gain: Option<u32>, discord_gain: Option<u32>) -> Self {
        Self {
            game: Track::new(game_gain),
            mic: Track::new(mic_gain),
            discord: Track::new(discord_gain),
            mic_muted: false,
            cursor: 0,
            sources: [game_gain, mic_gain, discord_gain]
                .into_iter()
                .flatten()
                .count(),
        }
    }

    /// Also discard mic samples queued for alignment. The caller closes
    /// the device while muted and can reopen only the approved endpoint.
    pub fn mute_mic(&mut self, muted: bool) {
        self.mic_muted = muted;
        if muted {
            self.mic.pending.clear();
        }
    }

    /// elapsed_ms is the same monotonic timestamp used by Recorder::tick.
    /// Keep 25 ms in hand so a microphone packet arriving on the next poll
    /// can still coincide with the corresponding game audio. PTS starts at 0.
    /// Order is the profile's track order. Keep the same number of streams
    /// through a mute, device gap or Discord restart, padding with silence.
    pub fn mix_tracks(
        &mut self,
        elapsed_ms: u64,
        game: &[i16],
        mic: &[i16],
        discord: &[i16],
    ) -> Vec<Vec<i16>> {
        if self.sources == 0 {
            return Vec::new();
        }
        let due = elapsed_ms.saturating_sub(LOOKBEHIND_MS);
        if due < self.cursor {
            return Vec::new();
        }
        if due - self.cursor > MAX_FRAMES as u64 / FRAMES_MS as u64 {
            // Recover from long stalls with bounded work. The encoder pads
            // the older gap according to the same elapsed_ms.
            self.game.pending.clear();
            self.mic.pending.clear();
            self.discord.pending.clear();
            self.cursor = due - MAX_FRAMES as u64 / FRAMES_MS as u64;
        }
        let until_now = (elapsed_ms - self.cursor) as usize * FRAMES_MS * CHANNELS;
        self.game.append(until_now, game);
        self.discord.append(until_now, discord);
        if !self.mic_muted {
            self.mic.append(until_now, mic);
        }
        let samples = (due - self.cursor) as usize * FRAMES_MS * CHANNELS;
        self.cursor = due;
        let mut out = (0..=self.sources)
            .map(|_| Vec::with_capacity(samples))
            .collect::<Vec<_>>();
        let limit = |v: i32| (v / 100).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        for _ in 0..samples {
            // Sum in i32 before limiting once. Opposite peaks cancel cleanly.
            let mut combined = 0;
            let mut index = 1;
            for input in [&mut self.game, &mut self.mic, &mut self.discord] {
                if input.enabled {
                    let value = input.next();
                    combined += value;
                    out[index].push(limit(value));
                    index += 1;
                }
            }
            out[0].push(limit(combined));
        }
        out
    }

    #[cfg(test)]
    fn mix(&mut self, elapsed_ms: u64, game: &[i16], mic: &[i16]) -> Vec<i16> {
        self.mix_tracks(elapsed_ms, game, mic, &[])
            .into_iter()
            .next()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MS: usize = FRAMES_MS * CHANNELS;

    #[test]
    fn all_profile_subsets_keep_track_order_when_sources_are_absent() {
        for mask in 0u8..8 {
            let enabled = |bit: u8| (mask & bit != 0).then_some(100);
            let mut mixer = Mixer::new(enabled(1), enabled(2), enabled(4));
            mixer.mix_tracks(10, &[1; 10 * MS], &[2; 10 * MS], &[4; 10 * MS]);
            let mut expected = Vec::new();
            if mask != 0 {
                expected.push(vec![i16::from(mask); 10 * MS]);
                for bit in [1, 2, 4] {
                    if enabled(bit).is_some() {
                        expected.push(vec![i16::from(bit); 10 * MS]);
                    }
                }
            }
            assert_eq!(mixer.mix_tracks(35, &[], &[], &[]), expected, "mask {mask}");
        }
    }

    #[test]
    fn stems_exclude_other_sources_and_queued_muted_audio() {
        let mut mixer = Mixer::new(Some(50), Some(125), Some(75));
        let audio = |v| [v; 10 * MS];
        mixer.mix_tracks(10, &audio(200), &audio(400), &audio(-40));
        let out = mixer.mix_tracks(35, &[], &[], &[]);
        assert_eq!(out, [audio(570), audio(100), audio(500), audio(-30)]);
        mixer.mix_tracks(45, &audio(200), &audio(400), &audio(-40));
        mixer.mute_mic(true);
        let out = mixer.mix_tracks(70, &[], &[], &[]);
        assert!(out[2].iter().all(|v| *v == 0));
        assert_eq!(&out[0][15 * MS..], &audio(70));
        let mut zero = Mixer::new(None, Some(0), Some(0));
        zero.mix_tracks(10, &audio(1), &audio(2), &audio(3));
        assert_eq!(zero.mix_tracks(35, &[], &[], &[]), [audio(0); 3]);
    }

    #[test]
    fn disabled_sources_stay_silent_and_each_gain_is_independent() {
        let game = [200; 10 * MS];
        let mic = [1000; 10 * MS];
        for (g, m, expected) in [
            (Some(50), Some(150), 1600),
            (None, Some(100), 1000),
            (Some(100), None, 200),
            (Some(0), Some(0), 0),
            (None, Some(999), 1500),
        ] {
            let mut mixer = Mixer::new(g, m, None);
            assert!(mixer.mix(10, &game, &mic).is_empty());
            assert_eq!(mixer.mix(35, &[], &[]), [expected; 10 * MS]);
        }
        assert!(Mixer::new(None, None, None).mix(35, &game, &mic).is_empty());
    }

    #[test]
    fn muting_discards_queued_voice_and_keeps_game_gain_and_clock() {
        let mut mixer = Mixer::new(Some(50), Some(125), None);
        mixer.mix(10, &[200; 10 * MS], &[800; 10 * MS]);
        mixer.mute_mic(true);
        assert_eq!(
            mixer.mix(35, &[200; 25 * MS], &[800; 25 * MS]),
            [100; 10 * MS]
        );
        mixer.mute_mic(false);
        assert_eq!(
            mixer.mix(45, &[200; 10 * MS], &[800; 10 * MS]),
            [100; 10 * MS]
        );
        let out = mixer.mix(70, &[], &[]);
        assert_eq!(out[..15 * MS], [100; 15 * MS]);
        assert_eq!(out[15 * MS..], [1100; 10 * MS]);
    }

    #[test]
    fn asynchronous_packets_align_and_the_sum_saturates_once() {
        let mut mixer = Mixer::new(Some(150), Some(150), None);
        let game = [30_000, -30_000, -30_000, 30_000].repeat(5 * MS);
        let mic = [30_000, -30_000, 30_000, -30_000].repeat(5 * MS);
        mixer.mix(10, &game[..10 * MS], &[]);
        mixer.mix(20, &game[10 * MS..], &mic);
        let out = mixer.mix(45, &[], &[]);
        assert_eq!(out, [i16::MAX, i16::MIN, 0, 0].repeat(5 * MS));
    }

    #[test]
    fn a_gap_does_not_move_the_next_sample_or_leak_tail_between_sessions() {
        let mut mixer = Mixer::new(Some(100), None, None);
        let packet = [17; 10 * MS];
        mixer.mix(10, &packet, &[]);
        let out = mixer.mix(100, &packet, &[]);
        assert_eq!(out.len(), 75 * MS);
        assert!(out[10 * MS..].iter().all(|v| *v == 0));
        let out = mixer.mix(125, &[], &[]);
        assert!(out[..15 * MS].iter().all(|v| *v == 0));
        assert_eq!(out[15 * MS..], packet);
        assert!(mixer.mix(3_600_000, &packet, &[]).len() <= MAX_FRAMES * CHANNELS);
        assert!(mixer.mix(0, &[], &[]).is_empty());
        let mut fresh = Mixer::new(None, Some(100), None);
        assert_eq!(fresh.mix(35, &[], &[]), [0; 10 * MS]);
    }

    #[test]
    fn output_clock_is_independent_of_source_drift() {
        let mut mixer = Mixer::new(Some(100), Some(100), None);
        let mut total = 0;
        for i in 1..=1000 {
            total += mixer
                .mix(i * 10, &[12; 10 * MS + 4], &[30; 10 * MS - 4])
                .len();
            assert!(mixer.game.pending.len() < 40 * MS);
            assert!(mixer.mic.pending.len() < 40 * MS);
        }
        assert_eq!(total, (10_000 - LOOKBEHIND_MS as usize) * MS);
    }

    #[test]
    #[ignore = "one hour of synthetic 48 kHz stereo samples, run with optimizations"]
    fn one_hour_of_opposing_clock_drift_packet_jitter_and_stalls() {
        const HOUR_MS: u64 = 3_600_000;
        const SECOND: usize = RATE as usize;
        const PULSES: usize = 3599;
        // The game clock is 100 ppm fast, the mic 100 ppm slow. Without
        // correction they would be 720 ms apart after an hour. Put the same
        // 30 ms pulse on the left and right respectively once each second.
        struct Source {
            rate: u64,
            side: usize,
            cursor: usize,
            pcm: Vec<i16>,
        }
        impl Source {
            fn at(&self, ms: u64) -> usize {
                (ms * RATE as u64 * self.rate / 10_000_000) as usize
            }
            fn packet(&mut self, now: u64) -> &[i16] {
                // 10 ms packets, with a delayed read from the microphone every
                // 47 s. Resume with the queued frames, as WASAPI would do.
                let ready = now / 10 * 10;
                let delayed = self.side == 1 && (500..560).contains(&(ready % 47_000));
                if delayed {
                    return &[];
                }
                let end = self.at(ready);
                let pulse = self.at(ready / 1000 * 1000);
                self.pcm.clear();
                self.pcm.resize((end - self.cursor) * 2, 0);
                if pulse != 0 {
                    let start = pulse.max(self.cursor);
                    for frame in start..end.min(pulse + 30 * FRAMES_MS) {
                        self.pcm[(frame - self.cursor) * 2 + self.side] = 1000;
                    }
                }
                self.cursor = end;
                &self.pcm
            }
        }
        let mut game = Source {
            rate: 10_001,
            side: 0,
            cursor: 0,
            pcm: Vec::new(),
        };
        let mut mic = Source {
            rate: 9_999,
            side: 1,
            cursor: 0,
            pcm: Vec::new(),
        };
        let mut mixer = Mixer::new(Some(100), Some(100), None);
        let mut pulses = [[0usize; 2]; PULSES];
        let (mut now, mut frame) = (0u64, 0usize);
        for delta in [3, 5, 4, 8, 7, 3, 6, 4, 6, 4].into_iter().cycle() {
            // A longer scheduling stall every 37 seconds, between pulses.
            let step = if (250..260).contains(&(now % 37_000)) {
                74
            } else {
                delta
            };
            now = (now + step).min(HOUR_MS);
            let block = mixer.mix(now, game.packet(now), mic.packet(now));
            for sample in block.as_chunks::<2>().0 {
                for side in 0..2 {
                    if sample[side] != 0 {
                        let number = (frame + SECOND / 2) / SECOND;
                        let first = &mut pulses[number - 1][side];
                        if *first == 0 {
                            *first = frame;
                        }
                    }
                }
                frame += 1;
            }
            if now == HOUR_MS {
                break;
            }
        }
        frame += mixer.mix(HOUR_MS + LOOKBEHIND_MS, &[], &[]).len() / 2;
        assert_eq!(frame, SECOND * 3600);
        let mut peak = [0usize; 3];
        for (i, [left, right]) in pulses.into_iter().enumerate() {
            assert!(left != 0 && right != 0, "missing pulse {}", i + 1);
            let expected = (i + 1) * SECOND;
            peak[0] = peak[0].max(left.abs_diff(expected));
            peak[1] = peak[1].max(right.abs_diff(expected));
            peak[2] = peak[2].max(left.abs_diff(right));
        }
        eprintln!("{frame} frames, {PULSES} pulses, peak game/mic/skew in frames: {peak:?}");
        assert!(peak.into_iter().all(|n| n <= 35 * FRAMES_MS));
    }
}
