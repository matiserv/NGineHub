//! Remux existing access units. Verify by reopening the MP4 and decoding its
//! first frame before the caller can publish the movie to the library.
mod labels;
use super::{
    encode::{attributes, audio_type, sample, video_type},
    *,
};
use std::path::Path;
use windows::core::HSTRING;

pub fn save(segments: &[Arc<Segment>], movie: &Path, poster: &Path) -> Result<()> {
    let _runtime = Runtime::new()?;
    let first = segments.first().context("empty movie")?;
    ensure!(
        segments
            .windows(2)
            .all(|pair| pair[0].end_ms == pair[1].start_ms
                && pair[0].format == pair[1].format
                && pair[0].tracks == pair[1].tracks),
        "discontinuous movie"
    );
    let path = HSTRING::from(movie.as_os_str());
    mux(segments, first, &path).context("MP4")?;
    labels::set(movie, &first.tracks).context("MP4 audio labels")?;
    let image = thumbnail(&path, first.format).context("decode saved video")?;
    image.save_with_format(poster, image::ImageFormat::Jpeg)?;
    Ok(())
}

fn mux(segments: &[Arc<Segment>], first: &Segment, path: &HSTRING) -> Result<()> {
    let start = first.video.first().context("empty H.264 stream")?.pts;
    let end = segments.last().unwrap().end_ms as i64 * MILLIS;
    // SAFETY: stream IDs are returned by AddStream and samples have the same
    // media types as the targets. No encoder or decoder runs in this step.
    unsafe {
        let config = attributes()?;
        config.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        config.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        let writer = MFCreateSinkWriterFromURL(path, None, &config)?;
        let video = video_type(first.format, true)?;
        if !first.header.is_empty() {
            video.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &first.header)?;
        }
        let picture = writer.AddStream(&video)?;
        writer.SetInputMediaType(picture, &video, None)?;
        let mut sound = vec![];
        for (index, source) in first.tracks.iter().enumerate() {
            ensure!(
                segments.iter().any(|s| !s.audio[index].is_empty()),
                "empty AAC stream"
            );
            let audio = audio_type(true)?;
            let id = writer
                .AddStream(&audio)
                .with_context(|| format!("AddStream {source:?}"))?;
            writer.SetInputMediaType(id, &audio, None)?;
            sound.push((
                id,
                segments
                    .iter()
                    .flat_map(move |s| s.audio[index].iter())
                    .peekable(),
            ));
        }
        writer.BeginWriting()?;
        let mut frames = segments.iter().flat_map(|s| s.video.iter()).peekable();
        while let Some(p) = frames.next() {
            let next = frames.peek().map_or(end, |p| p.pts);
            ensure!(next > p.pts, "zero frame duration");
            let frame = sample(&p.data, p.pts - start, next - p.pts)?;
            if p.idr() {
                frame.SetUINT32(&MFSampleExtension_CleanPoint, 1)?;
            }
            writer.WriteSample(picture, &frame)?;
            for (track, audio) in &mut sound {
                while let Some(a) = audio.next_if(|a| a.pts < next) {
                    let unit = sample(&a.data, a.pts - start, a.duration.min(end - a.pts))?;
                    unit.SetUINT32(&MFSampleExtension_CleanPoint, 1)?;
                    writer.WriteSample(*track, &unit)?;
                }
            }
        }
        writer.Finalize()?;
    }
    Ok(())
}

fn read_one(reader: &IMFSourceReader, stream: u32) -> Result<IMFMediaBuffer> {
    for _ in 0..8 {
        let mut frame = None;
        let mut flags = 0;
        // SAFETY: this is a synchronous source reader with valid output slots.
        unsafe {
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut frame))?;
            if let Some(sample) = frame {
                return Ok(sample.ConvertToContiguousBuffer()?);
            }
        }
        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
            break;
        }
    }
    anyhow::bail!("missing decoded sample")
}

pub(super) fn thumbnail(path: &HSTRING, format: Format) -> Result<image::RgbImage> {
    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    // SAFETY: fresh reader with a fully finalized MP4 and synchronous delivery.
    unsafe {
        let config = attributes()?;
        config.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(path, &config)?;
        let rgb = MFCreateMediaType()?;
        rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(VIDEO, None, &rgb)?;
        if format.sound {
            reader.SetCurrentMediaType(AUDIO, None, &audio_type(false)?)?;
            ensure!(
                read_one(&reader, AUDIO)?.GetCurrentLength()? > 0,
                "missing audio"
            );
        }
        let buffer = read_one(&reader, VIDEO)?;
        let stride = reader
            .GetCurrentMediaType(VIDEO)?
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map_or(-(format.width as i32 * 4), |s| s as i32);
        let pitch = stride.unsigned_abs() as usize;
        ensure!(
            pitch >= format.width as usize * 4
                && pitch * format.height as usize <= buffer.GetCurrentLength()? as usize,
            "short frame"
        );
        let (w, h) = (
            format.width.min(480),
            (format.height * format.width.min(480) / format.width).max(1),
        );
        let mut src = std::ptr::null_mut();
        buffer.Lock(&mut src, None, None)?;
        // SAFETY: pitch and image bounds were validated before Lock. RGB32
        // is stored BGRX, with bottom-up scanlines for a negative stride.
        let bytes = std::slice::from_raw_parts(src, pitch * format.height as usize);
        let result = image::RgbImage::from_fn(w, h, |x, y| {
            let row = y * format.height / h;
            let row = if stride < 0 {
                format.height - 1 - row
            } else {
                row
            };
            let at = row as usize * pitch + (x * format.width / w) as usize * 4;
            image::Rgb([bytes[at + 2], bytes[at + 1], bytes[at]])
        });
        buffer.Unlock()?;
        Ok(result)
    }
}
