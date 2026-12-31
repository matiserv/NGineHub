//! Audio-only edits copy the full compressed H.264 stream. A trim always
//! renders just the selected range, without earlier keyframes or hidden audio.
use super::{
    encode::{attributes, audio_type, sample, video_type},
    *,
};
use ngine_core::moments::{
    Clip, Edit, Failure, data_root, library,
    player::decode::{Audio, Video},
    protocol::{self, ExportReply, ExportRequest, VERSION},
};
use std::{io, path::Path};
use windows::core::HSTRING;

pub(crate) fn serve() {
    let mut pipe = io::stdout().lock();
    let mut run = || {
        let request: ExportRequest = protocol::read(&mut io::stdin().lock())
            .map_err(|_| Failure::Process)?
            .ok_or(Failure::Process)?;
        if request.version != VERSION {
            return Err(Failure::Version);
        }
        let root = data_root().map_err(|_| Failure::Storage)?;
        library::export(&root, &request.id, &request.edit, |clip, movie, poster| {
            render(clip, &request.edit, movie, poster, |progress| {
                // An accepted export can finish after the Hub closes for
                // an update. A broken progress pipe does not cancel the save.
                let _ = protocol::send(&mut pipe, &ExportReply::Progress(progress));
                Ok(())
            })
            .map_err(|_| Failure::Export)
        })
    };
    let reply = match run() {
        Ok(id) => ExportReply::Done(id),
        Err(error) => ExportReply::Failed(error),
    };
    let _ = protocol::send(&mut pipe, &reply);
}

fn render(
    clip: &Clip,
    edit: &Edit,
    movie: &Path,
    poster: &Path,
    mut progress: impl FnMut(u8) -> Result<()>,
) -> Result<bool> {
    ensure!(edit.valid(clip), "invalid edit");
    let _runtime = Runtime::new()?;
    progress(1)?;
    let (video, native) = if edit.start_ms == 0 && edit.end_ms == clip.duration_ms {
        let (reader, media) = Video::h264(&clip.movie).context("open H.264")?;
        (reader, Some(media))
    } else {
        (Video::open(&clip.movie, true).context("decode trim")?, None)
    };
    let audio = Audio::for_export(clip, edit)?;
    let fps = video.fps.0.checked_div(video.fps.1).context("frame rate")?;
    ensure!((1..=120).contains(&fps), "frame rate");
    let format = Format {
        width: video.width,
        height: video.height,
        fps,
        sound: !audio.silent(),
    };
    let path = HSTRING::from(movie.as_os_str());
    let mut output = Output::new(
        &path,
        format,
        format.sound.then_some(&audio),
        edit,
        native.as_ref(),
    )?;
    if native.is_some() {
        output.copy_video(&video, &mut progress)?;
    } else {
        output.trim(&video, &mut progress)?;
    }
    output.finish().context("finalize export")?;
    progress(97)?;
    let image = movie::thumbnail(&path, format).context("verify export")?;
    image.save_with_format(poster, image::ImageFormat::Jpeg)?;
    progress(99)?;
    Ok(format.sound)
}

struct Output<'a> {
    writer: IMFSinkWriter,
    format: Format,
    picture: u32,
    sound: Option<(u32, &'a Audio)>,
    edit: &'a Edit,
    audio_frame: usize,
}

impl<'a> Output<'a> {
    fn new(
        path: &HSTRING,
        format: Format,
        audio: Option<&'a Audio>,
        edit: &'a Edit,
        native: Option<&IMFMediaType>,
    ) -> Result<Self> {
        // SAFETY: media types match the decoder output and mixer. The runtime
        // guard in render outlives the writer and all its samples.
        unsafe {
            let config = attributes()?;
            config.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            config.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            config.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            let writer = MFCreateSinkWriterFromURL(path, None, &config)?;
            let picture = if let Some(video) = native {
                let stream = writer.AddStream(video)?;
                writer.SetInputMediaType(stream, video, None)?;
                stream
            } else {
                let stream = writer.AddStream(&video_type(format, true)?)?;
                writer.SetInputMediaType(stream, &video_type(format, false)?, None)?;
                stream
            };
            let sound = if let Some(audio) = audio {
                let track = writer.AddStream(&audio_type(true)?)?;
                writer.SetInputMediaType(track, &audio_type(false)?, None)?;
                Some((track, audio))
            } else {
                None
            };
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                format,
                picture,
                sound,
                edit,
                audio_frame: 0,
            })
        }
    }

    fn copy_video(
        &mut self,
        video: &Video,
        progress: &mut impl FnMut(u8) -> Result<()>,
    ) -> Result<()> {
        let end = self.edit.end_ms as i64 * MILLIS;
        let mut reported = 1;
        let mut written = false;
        while let Some((pts, packet)) = video.read()? {
            // SAFETY: stream input and output are the reader's exact native
            // type. Preserve decode and presentation timestamps and sync flags.
            unsafe {
                self.writer.WriteSample(self.picture, &packet)?;
            }
            written = true;
            let at = pts.clamp(0, end);
            self.audio_until(at)?;
            report(at, end, &mut reported, progress)?;
        }
        ensure!(written, "empty H.264 stream");
        self.audio_until(end)
    }

    fn trim(&mut self, video: &Video, progress: &mut impl FnMut(u8) -> Result<()>) -> Result<()> {
        let edit = self.edit;
        let start = edit.start_ms as i64 * MILLIS;
        let end = edit.end_ms as i64 * MILLIS;
        if edit.start_ms != 0 {
            video.seek(edit.start_ms)?;
        }
        let mut current = video.read()?.context("empty video stream")?;
        let mut written = false;
        let mut reported = 1;
        // Keep the frame displayed at the in-point. Cut both boundary durations,
        // including the case where the range ends before the next keyframe.
        loop {
            let next = video.read()?;
            let until = next.as_ref().map_or(end, |(pts, _)| (*pts).min(end));
            if until > start && current.0 < end {
                let from = if written { current.0 } else { start };
                ensure!(from >= start && until > from, "non-monotonic video");
                self.frame(current.1, from - start, until - start)?;
                written = true;
                report(until - start, end - start, &mut reported, progress)?;
            }
            if until >= end {
                break;
            }
            current = next.context("unexpected end of video")?;
        }
        ensure!(written, "empty cut");
        Ok(())
    }

    fn frame(&mut self, frame: IMFSample, start: i64, end: i64) -> Result<()> {
        // SAFETY: use only the decoded NV12 buffer, never copy source decode
        // timestamps or flags into the new timeline.
        unsafe {
            let picture = MFCreateSample()?;
            let pixels = frame.ConvertToContiguousBuffer()?;
            let (y, uv) = plane_offsets(self.format, pixels.GetCurrentLength()?)?;
            if uv == y {
                picture.AddBuffer(&pixels)?;
            } else {
                // The system H.264 decoder may return a 1088-line surface
                // for a 1080-line frame. The encoder expects UV right after
                // the visible Y rows, without the macroblock padding.
                picture.AddBuffer(&MFCreateMediaBufferWrapper(&pixels, 0, y)?)?;
                picture.AddBuffer(&MFCreateMediaBufferWrapper(&pixels, uv, y / 2)?)?;
                picture.ConvertToContiguousBuffer()?;
            }
            picture.SetSampleTime(start)?;
            picture.SetSampleDuration(end - start)?;
            self.writer.WriteSample(self.picture, &picture)?;
        }
        self.audio_until(end)
    }

    fn audio_until(&mut self, end: i64) -> Result<()> {
        if let Some((track, audio)) = self.sound {
            let target = (end * 48_000 / SECOND) as usize;
            while self.audio_frame < target {
                let count = (target - self.audio_frame).min(4096);
                let samples = audio.mix(
                    self.edit.start_ms as usize * 48 + self.audio_frame,
                    count,
                    &self.edit.gains,
                );
                ensure!(samples.len() == 2 * count, "short stereo mix");
                let bytes: Vec<_> = samples.into_iter().flat_map(i16::to_le_bytes).collect();
                let time = |frame: usize| frame as i64 * SECOND / 48_000;
                let pts = time(self.audio_frame);
                self.audio_frame += count;
                let pcm = sample(&bytes, pts, time(self.audio_frame) - pts)?;
                // SAFETY: track was configured for 48 kHz stereo i16 PCM above.
                unsafe {
                    self.writer.WriteSample(track, &pcm)?;
                }
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<()> {
        // SAFETY: consumes the only writer handle. Finalize drains the encoders.
        unsafe {
            self.writer.Finalize()?;
        }
        Ok(())
    }
}

fn report(
    at: i64,
    duration: i64,
    reported: &mut u8,
    progress: &mut impl FnMut(u8) -> Result<()>,
) -> Result<()> {
    let percent = 3 + (at * 92 / duration) as u8;
    if percent >= *reported + 2 {
        progress(percent)?;
        *reported = percent;
    }
    Ok(())
}

fn plane_offsets(format: Format, size: u32) -> Result<(u32, u32)> {
    let rows = format.height;
    let visible = format.width * rows;
    let padded = format.width * rows.next_multiple_of(16);
    ensure!(
        format.width.is_multiple_of(16) && rows.is_multiple_of(2),
        "unsupported NV12 dimensions"
    );
    ensure!(
        size == visible * 3 / 2 || size == padded * 3 / 2,
        "unexpected NV12 layout"
    );
    Ok((visible, size / 3 * 2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::moments::player::Player;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[test]
    fn nv12_padding_must_not_be_interpreted_as_chroma() {
        let fmt = Format {
            width: 1920,
            height: 1080,
            fps: 60,
            sound: false,
        };
        assert_eq!(
            plane_offsets(fmt, 1920 * 1088 * 3 / 2).unwrap(),
            (1920 * 1080, 1920 * 1088)
        );
        assert_eq!(
            plane_offsets(fmt, 1920 * 1080 * 3 / 2).unwrap(),
            (1920 * 1080, 1920 * 1080)
        );
        assert!(plane_offsets(fmt, 1920 * 1080).is_err());
    }

    fn preview_silent_clip(clip: &Clip) -> Result<()> {
        let player = Player::open(clip);
        let wait_until_paused = || -> Result<_> {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let state = player.snapshot();
                ensure!(state.error.is_none(), "player failed");
                if !state.loading && !state.playing {
                    return Ok(state);
                }
                ensure!(Instant::now() < deadline, "player timed out");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        player.seek(250);
        let state = wait_until_paused()?;
        assert_eq!(state.position_ms, 250);
        let frame = state.frame.context("missing preview")?;
        assert_eq!((frame.width, frame.height), (320, 240));
        assert!(frame.bgra[80 * 320 * 4] > frame.bgra[180 * 320 * 4]);
        let mut edit = Edit::new(clip);
        edit.start_ms = 250;
        edit.end_ms = 550;
        player.edit(edit);
        player.play();
        assert_eq!(wait_until_paused()?.position_ms, 550);
        Ok(())
    }

    #[test]
    fn full_length_keeps_every_compressed_packet_even_when_muting_all_audio() -> Result<()> {
        let _runtime = Runtime::new()?;
        let temp = tempfile::tempdir()?;
        let mut clip = source(temp.path())?;
        let original = packets(&clip.movie)?;
        assert_eq!(original.len(), 87);
        let edit = Edit {
            gains: vec![0, 0, 100, 0],
            ..Edit::new(&clip)
        };
        let movie = temp.path().join("mic.mp4");
        let jpg = temp.path().join("mic.jpg");
        let mut progress = Vec::new();
        assert!(render(&clip, &edit, &movie, &jpg, |n| {
            progress.push(n);
            Ok(())
        })?);
        assert!(progress.windows(2).all(|p| p[0] < p[1]));
        assert_eq!(packets(&movie)?, original);
        clip.movie = movie;
        clip.tracks = vec![Track::Mix];
        only_microphone(&clip)?;
        let silence = Edit {
            gains: vec![0],
            ..Edit::new(&clip)
        };
        let movie = temp.path().join("muted.mp4");
        assert!(!render(
            &clip,
            &silence,
            &movie,
            &temp.path().join("muted.jpg"),
            |_| Ok(())
        )?);
        assert_eq!(packets(&movie)?, original);
        clip.movie = movie;
        clip.tracks.clear();
        assert!(Audio::open(&clip)?.silent());
        Ok(())
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Compressed {
        pts: i64,
        duration: i64,
        key: bool,
        bytes: Vec<u8>,
    }

    fn packets(path: &Path) -> Result<Vec<Compressed>> {
        let (reader, _) = Video::h264(path)?;
        let mut list = Vec::new();
        while let Some((pts, packet)) = reader.read()? {
            // SAFETY: the media buffer stays locked while copying its exact
            // valid length. No pointer crosses Unlock or the test thread.
            unsafe {
                let buf = packet.ConvertToContiguousBuffer()?;
                let mut data = std::ptr::null_mut();
                let mut size = 0;
                buf.Lock(&mut data, None, Some(&mut size))?;
                let bytes = if size == 0 || data.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(data, size as usize).to_vec()
                };
                buf.Unlock()?;
                ensure!(!bytes.is_empty(), "empty sample");
                list.push(Compressed {
                    pts,
                    duration: packet.GetSampleDuration()?,
                    key: packet.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0,
                    bytes,
                });
            }
        }
        Ok(list)
    }

    fn source(folder: &Path) -> Result<Clip> {
        let tracks = vec![Track::Mix, Track::Game, Track::Microphone, Track::Discord];
        let parts = super::super::tests::synthetic_tracks(tracks.clone())?;
        let clip = Clip {
            id: "synthetic".into(),
            game: "test".into(),
            session: 123,
            created_ms: 0,
            duration_ms: 2900,
            bytes: 0,
            markers: vec![],
            pinned: false,
            edited: false,
            tracks,
            movie: folder.join("source.mp4"),
            poster: PathBuf::new(),
        };
        movie::save(&parts, &clip.movie, &folder.join("source.jpg"))?;
        Ok(clip)
    }

    #[test]
    fn cut_rebases_frames_and_exports_only_selected_audio() -> Result<()> {
        let _runtime = Runtime::new()?;
        let temp = tempfile::tempdir()?;
        let path = |name| temp.path().join(name);
        let mut clip = source(temp.path())?;
        let edit = Edit {
            start_ms: 1255,
            end_ms: 2240,
            gains: vec![0, 0, 100, 0],
        };
        let mut progress = Vec::new();
        let exported = path("cut.mp4");
        assert!(render(&clip, &edit, &exported, &path("cut.jpg"), |p| {
            progress.push(p);
            Ok(())
        })?);
        assert!(progress.windows(2).all(|p| p[0] < p[1]));
        let decoder = Video::open(&exported, true)?;
        let mut pts = vec![];
        while let Some((t, _)) = decoder.read()? {
            pts.push(t);
        }
        assert_eq!(pts.first(), Some(&0));
        assert!((29..=31).contains(&pts.len()), "{pts:?}");
        assert!(pts.windows(2).all(|p| p[0] < p[1]));
        assert!(pts.last().unwrap() < &(985 * MILLIS));
        let silent = Edit {
            gains: vec![0; 4],
            ..edit
        };
        assert!(!render(
            &clip,
            &silent,
            &path("silent.mp4"),
            &path("silent.jpg"),
            |_| Ok(())
        )?);
        clip.duration_ms = 985;
        clip.tracks = vec![];
        clip.movie = path("silent.mp4");
        assert!(Audio::open(&clip)?.silent());
        preview_silent_clip(&clip)?;
        clip.tracks = vec![Track::Mix];
        clip.movie = exported;
        only_microphone(&clip)
    }

    fn only_microphone(clip: &Clip) -> Result<()> {
        let pcm = Audio::open(clip)?.mix(4800, 24000, &[100]);
        // The three synthetic stems are 440, 660 and 880 Hz respectively.
        // Check the selected signal and spectral leakage over half a second.
        let mono: Vec<_> = pcm.iter().step_by(2).copied().collect();
        let level = |hz: f64| {
            let (mut x, mut y) = (0., 0.);
            for (i, s) in mono.iter().enumerate() {
                let (a, b) = (std::f64::consts::TAU * hz * i as f64 / 48000.).sin_cos();
                x += a * (*s as f64);
                y += b * (*s as f64);
            }
            x.hypot(y) / mono.len() as f64
        };
        assert!(level(660.) > 500., "missing microphone: {}", level(660.));
        assert!(
            level(440.) < 50. && level(880.) < 50.,
            "muted streams leaked"
        );
        Ok(())
    }
}
