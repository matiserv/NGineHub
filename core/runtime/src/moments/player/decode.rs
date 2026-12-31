//! Synchronous readers shared by the Hub's playback thread and the MP4 exporter.
//! Keep a Runtime alive until all readers on that thread have been released.
use super::{Clip, Frame};
use crate::moments::Track;
use anyhow::{Context, Result, bail, ensure};
use std::{marker::PhantomData, path::Path, rc::Rc};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{
            COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, StructuredStorage::PROPVARIANT,
        },
    },
    core::{GUID, HSTRING, Interface},
};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const MAX_TRACKS: usize = 4;
pub(super) const FRAMES_PER_MS: usize = 48;

/// Balances both COM and Media Foundation calls on the originating worker.
pub struct Runtime(PhantomData<Rc<()>>);

impl Runtime {
    pub fn new() -> Result<Self> {
        // SAFETY: this guard is thread-affine and balances S_FALSE as well.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self(PhantomData))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: see Runtime::new.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn reader(path: &Path, processing: Option<&GUID>) -> Result<IMFSourceReader> {
    ensure!(path.is_absolute() && path.is_file(), "missing clip");
    // SAFETY: this is a synchronous source reader over a local, finalized MP4.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.context("source reader attributes")?;
        if let Some(mode) = processing {
            attributes.SetUINT32(mode, 1)?;
        }
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attributes)?;
        // A selected but unread stream can accumulate decoded packets.
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        Ok(reader)
    }
}

fn read(reader: &IMFSourceReader, stream: u32) -> Result<Option<(i64, IMFSample)>> {
    for _ in 0..32 {
        let (mut flags, mut pts, mut sample) = (0, 0, None);
        // SAFETY: all synchronous outputs live until ReadSample returns.
        unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut pts),
                Some(&mut sample),
            )?;
        }
        ensure!(
            flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0,
            "source reader error"
        );
        if let Some(sample) = sample {
            return Ok(Some((pts, sample)));
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
    }
    bail!("too many empty media samples")
}

/// The pointer returned by Lock is valid only inside the callback.
fn with_bytes<T>(sample: &IMFSample, f: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
    struct Locked(IMFMediaBuffer);
    impl Drop for Locked {
        fn drop(&mut self) {
            // SAFETY: constructed only after successful Lock.
            unsafe {
                let _ = self.0.Unlock();
            }
        }
    }
    let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
    // SAFETY: hold the lock for the entire borrow, use the valid length
    // (not the allocation's capacity) and do not expose mutable aliases.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        buffer.Lock(&mut ptr, None, Some(&mut len))?;
        let _lock = Locked(buffer);
        ensure!(!ptr.is_null() && len != 0, "empty media buffer");
        f(std::slice::from_raw_parts(ptr, len as usize))
    }
}

pub struct Video {
    reader: IMFSourceReader,
    pub width: u32,
    pub height: u32,
    pub fps: (u32, u32),
    stride: i32,
}

fn pair(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

fn preview_size(width: u32, height: u32) -> (u32, u32) {
    if width <= 960 && height <= 540 {
        (width, height)
    } else if width * 540 > height * 960 {
        (960, (height * 960 / width).max(2) & !1)
    } else {
        ((width * 540 / height).max(2) & !1, 540)
    }
}

impl Video {
    /// Keep the native H.264 media type, including sequence headers, so a
    /// full-length edit can send compressed samples straight to the MP4 sink.
    pub fn h264(path: &Path) -> Result<(Self, IMFMediaType)> {
        let reader = reader(path, None)?;
        // SAFETY: only the native video stream is selected on this reader.
        unsafe {
            reader.SetStreamSelection(VIDEO, true)?;
            let native = reader.GetNativeMediaType(VIDEO, 0)?;
            ensure!(
                native.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_H264,
                "expected H.264"
            );
            reader.SetCurrentMediaType(VIDEO, None, &native)?;
            let dimensions = pair(native.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let video = Self::from_reader(reader, &native, dimensions)?;
            Ok((video, native))
        }
    }

    /// Decode at source resolution. The exporter passes NV12 straight to the
    /// H.264 encoder, avoiding a round-trip through the preview image.
    pub fn open(path: &Path, nv12: bool) -> Result<Self> {
        Self::create(path, nv12, false)
    }

    pub(super) fn preview(path: &Path) -> Result<Self> {
        Self::create(path, false, true).or_else(|_| Self::open(path, false))
    }

    fn create(path: &Path, nv12: bool, scale: bool) -> Result<Self> {
        let mode = if scale {
            Some(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING)
        } else if nv12 {
            None
        } else {
            Some(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING)
        };
        let reader = reader(path, mode)?;
        // SAFETY: type negotiation is performed on the worker before reading.
        unsafe {
            reader.SetStreamSelection(VIDEO, true)?;
            let native = reader.GetNativeMediaType(VIDEO, 0)?;
            let (w, h) = pair(native.GetUINT64(&MF_MT_FRAME_SIZE)?);
            ensure!(
                (1..=8192).contains(&w) && (1..=8192).contains(&h),
                "invalid video dimensions"
            );
            let media = MFCreateMediaType()?;
            media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            let subtype = if nv12 {
                MFVideoFormat_NV12
            } else {
                MFVideoFormat_RGB32
            };
            media.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            if scale {
                let (w, h) = preview_size(w, h);
                media.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
            }
            reader.SetCurrentMediaType(VIDEO, None, &media)?;
            Self::from_reader(reader, &native, (w, h))
        }
    }

    fn from_reader(
        reader: IMFSourceReader,
        native: &IMFMediaType,
        (w, h): (u32, u32),
    ) -> Result<Self> {
        // SAFETY: the worker has negotiated this reader's only active stream.
        unsafe {
            let actual = reader.GetCurrentMediaType(VIDEO)?;
            let (width, height) = pair(actual.GetUINT64(&MF_MT_FRAME_SIZE)?);
            ensure!(
                width > 0 && width <= w && w <= 8192 && height > 0 && height <= h && h <= 8192,
                "unexpected frame size"
            );
            let fps = pair(native.GetUINT64(&MF_MT_FRAME_RATE)?);
            ensure!(fps.0 != 0 && fps.1 != 0, "invalid frame rate");
            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map_or(-(width as i32 * 4), |s| s as i32);
            Ok(Self {
                reader,
                width,
                height,
                fps,
                stride,
            })
        }
    }

    /// The reader may resume from an earlier keyframe. Inspect the returned PTS.
    pub fn seek(&self, ms: u64) -> Result<()> {
        let ticks = i64::try_from(ms)?
            .checked_mul(10_000)
            .context("invalid seek")?;
        // SAFETY: GUID_NULL selects 100 ns units and the VT_I8 position is
        // live for this synchronous call.
        unsafe {
            self.reader
                .SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(ticks))?;
        }
        Ok(())
    }

    /// Returns presentation time in 100 ns units and the negotiated sample.
    pub fn read(&self) -> Result<Option<(i64, IMFSample)>> {
        read(&self.reader, VIDEO)
    }

    pub(super) fn frame(&self, sample: &IMFSample) -> Result<Frame> {
        // Advanced MF conversion commonly omits MF_MT_DEFAULT_STRIDE on
        // top-down images. Ask the actual sample for its signed row pitch.
        // SAFETY: the read-only lock covers the full lifetime of the image
        // borrow. Only validated pixel rows are accessed before Unlock2D.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            if let Ok(image) = buffer.cast::<IMF2DBuffer2>() {
                let (mut top, mut base) = (std::ptr::null_mut(), std::ptr::null_mut());
                let (mut stride, mut len) = (0, 0);
                image.Lock2DSize(
                    MF2DBuffer_LockFlags_Read,
                    &mut top,
                    &mut stride,
                    &mut base,
                    &mut len,
                )?;
                struct Locked(IMF2DBuffer2);
                impl Drop for Locked {
                    fn drop(&mut self) {
                        // SAFETY: constructed only after successful Lock2DSize.
                        unsafe {
                            let _ = self.0.Unlock2D();
                        }
                    }
                }
                let _lock = Locked(image);
                let pitch = stride.unsigned_abs() as usize;
                let start = if stride < 0 {
                    (top as usize).checked_sub(pitch * (self.height as usize - 1))
                } else {
                    Some(top as usize)
                };
                let offset = start
                    .and_then(|s| s.checked_sub(base as usize))
                    .context("invalid image offset")?;
                ensure!(
                    !base.is_null() && offset <= len as usize,
                    "invalid image allocation"
                );
                let bytes = std::slice::from_raw_parts(base.add(offset), len as usize - offset);
                return self.copy_frame(bytes, stride);
            }
        }
        with_bytes(sample, |bytes| self.copy_frame(bytes, self.stride))
    }

    fn copy_frame(&self, bytes: &[u8], stride: i32) -> Result<Frame> {
        let pitch = stride.unsigned_abs() as usize;
        ensure!(
            pitch >= self.width as usize * 4 && pitch * self.height as usize <= bytes.len(),
            "short video sample"
        );
        let (width, height) = preview_size(self.width, self.height);
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let y = y * self.height / height;
            let row = if stride < 0 { self.height - 1 - y } else { y };
            let offset = row as usize * pitch;
            let line = &bytes[offset..offset + self.width as usize * 4];
            if width == self.width {
                bgra.extend_from_slice(line);
            } else {
                // Older systems may lack the MF video resizer.
                for x in 0..width {
                    let i = (x * self.width / width) as usize * 4;
                    bgra.extend_from_slice(&line[i..i + 4]);
                }
            }
        }
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Ok(Frame {
            width,
            height,
            bgra,
        })
    }
}

/// MF assigns synthetic stream identifiers and may enumerate MP4 tracks in
/// reverse order. Read the actual MPEG-4 ES_ID written by the muxer instead.
/// Returns the offset of the two-byte big-endian ES_ID in a complete stsd
/// box. The recorder and decoder both use this exact layout.
pub fn audio_id_offset(desc: &[u8]) -> Result<usize> {
    // The Windows MP4 sink writes stsd (one entry), mp4a v0 and an esds box.
    ensure!(
        desc.get(4..8) == Some(b"stsd")
            && desc.get(20..24) == Some(b"mp4a")
            && desc.get(56..60) == Some(b"esds")
            && desc.get(64) == Some(&3),
        "missing AAC stream descriptor"
    );
    // ISO/IEC 14496-1 descriptor length is encoded in one to four bytes.
    let esds_end = 52 + u32::from_be_bytes(desc[52..56].try_into()?) as usize;
    let mut len = 0;
    for i in 65..69 {
        let byte = *desc.get(i).context("short AAC stream descriptor")?;
        len = (len << 7) | usize::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            ensure!(
                len >= 3 && i + 1 + len <= esds_end && esds_end <= desc.len(),
                "invalid AAC descriptor size"
            );
            return Ok(i + 1);
        }
    }
    bail!("invalid AAC stream descriptor")
}

fn audio_id(desc: &[u8]) -> Result<u16> {
    let offset = audio_id_offset(desc)?;
    Ok(u16::from_be_bytes([desc[offset], desc[offset + 1]]))
}

/// 48 kHz stereo PCM. At most four 90-second tracks, no video frame cache.
/// Each channel pair is placed by presentation timestamp so gaps are silent.
#[derive(Default)]
pub struct Audio {
    tracks: Vec<Vec<i16>>,
}

impl Audio {
    pub fn open(clip: &Clip) -> Result<Self> {
        Self::decode_selected(clip, |_| true, || false)
    }

    /// Validate every stream ID, but only allocate and decode the tracks
    /// contributing to the mix. Muted sources keep their indices.
    pub fn for_export(clip: &Clip, edit: &crate::moments::Edit) -> Result<Self> {
        ensure!(edit.valid(clip), "invalid audio selection");
        if edit.gains.iter().all(|gain| *gain == 0) {
            return Ok(Self::default());
        }
        Self::decode_selected(clip, |i| edit.gains[i] != 0, || false)
    }

    pub(super) fn load(clip: &Clip, cancelled: impl Fn() -> bool) -> Result<Self> {
        // The player never layers the compatibility mix over separate stems.
        Self::decode_selected(clip, |i| i > 0 || clip.tracks.len() == 1, cancelled)
    }

    fn decode_selected(
        clip: &Clip,
        selected: impl Fn(usize) -> bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        ensure!(
            clip.tracks.len() <= MAX_TRACKS && clip.duration_ms <= 90_000,
            "invalid clip"
        );
        let probe = reader(&clip.movie, None)?;
        let mut streams = Vec::new();
        // SAFETY: use physical stream indices (including non-default AAC
        // streams). FIRST_AUDIO_STREAM would always read the mix.
        unsafe {
            for id in 0..16 {
                let ty = match probe.GetNativeMediaType(id, 0) {
                    Ok(ty) => ty,
                    Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER => break,
                    Err(e) => return Err(e.into()),
                };
                if ty.GetGUID(&MF_MT_MAJOR_TYPE)? == MFMediaType_Audio {
                    let track = if clip.tracks.len() > 1 {
                        let mut desc = [0; 512];
                        let mut len = 0;
                        ty.GetBlob(&MF_MT_MPEG4_SAMPLE_DESCRIPTION, &mut desc, Some(&mut len))?;
                        audio_id(&desc[..len as usize])?
                    } else {
                        2
                    }; // v1 clips may have no ES_ID
                    streams.push((track, id));
                }
            }
        }
        streams.sort_unstable();
        if streams.is_empty() && clip.tracks == [Track::Mix] {
            return Ok(Self::default()); // silent v1 file
        }
        ensure!(
            streams.len() == clip.tracks.len(),
            "audio tracks do not match clip metadata"
        );
        let frames = clip.duration_ms as usize * FRAMES_PER_MS;
        let mut tracks = Vec::new();
        let mut first = Some(probe);
        for (i, (track, stream)) in streams.into_iter().enumerate() {
            ensure!(track as usize == i + 2, "unexpected AAC track ID");
            if !selected(i) {
                tracks.push(Vec::new());
                continue;
            }
            let source = match first.take() {
                Some(reader) => reader,
                None => reader(&clip.movie, None)?,
            };
            // SAFETY: exactly one selected audio stream, decoded to the
            // recorder's native 16-bit stereo PCM format.
            unsafe {
                source.SetStreamSelection(stream, true)?;
                let pcm = MFCreateMediaType()?;
                pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                pcm.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                pcm.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
                source.SetCurrentMediaType(stream, None, &pcm)?;
            }
            let mut samples = vec![0; frames * 2];
            let mut found = false;
            while let Some((pts, sample)) = read(&source, stream)? {
                ensure!(!cancelled(), "cancelled playback");
                let offset = pts
                    .saturating_mul(48)
                    .saturating_add(5_000)
                    .div_euclid(10_000);
                if offset >= frames as i64 {
                    break;
                }
                with_bytes(&sample, |bytes| {
                    ensure!(bytes.len().is_multiple_of(4), "partial stereo frame");
                    let from = offset.min(0).unsigned_abs() as usize * 4;
                    if from < bytes.len() {
                        let dst = &mut samples[offset.max(0) as usize * 2..];
                        let size = (bytes.len() - from).min(std::mem::size_of_val(dst));
                        // SAFETY: both slices have at least size bytes, they
                        // cannot overlap, and Windows PCM and i16 are LE.
                        unsafe {
                            std::ptr::copy_nonoverlapping(
                                bytes[from..].as_ptr(),
                                dst.as_mut_ptr().cast::<u8>(),
                                size,
                            );
                        }
                        found = true;
                    }
                    Ok(())
                })?;
            }
            ensure!(found, "missing decoded audio");
            tracks.push(samples);
        }
        Ok(Self { tracks })
    }

    pub fn silent(&self) -> bool {
        self.tracks.is_empty()
    }

    /// Exactly two interleaved samples per requested frame. Clamp once,
    /// after summing, so tracks can cancel each other without clipping.
    pub fn mix(&self, start_frame: usize, count_frames: usize, gains: &[u32]) -> Vec<i16> {
        let mut sum = vec![0_i32; count_frames * 2];
        for (samples, &gain) in self.tracks.iter().zip(gains) {
            if gain == 0 {
                continue;
            }
            if let Some(src) = samples.get(start_frame.saturating_mul(2)..) {
                for (out, &s) in sum.iter_mut().zip(src) {
                    *out += s as i32 * gain.min(150) as i32;
                }
            }
        }
        sum.into_iter()
            .map(|s| (s / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_comes_from_the_mpeg4_descriptor() {
        let mut stsd = [0; 100];
        stsd[4..8].copy_from_slice(b"stsd");
        stsd[20..24].copy_from_slice(b"mp4a");
        stsd[52..56].copy_from_slice(&48u32.to_be_bytes());
        stsd[56..60].copy_from_slice(b"esds");
        stsd[64..71].copy_from_slice(&[3, 0x80, 0x80, 0x80, 31, 0, 5]);
        assert_eq!(audio_id(&stsd).unwrap(), 5);
        assert!(audio_id(&stsd[..70]).is_err());
        stsd[65..68].copy_from_slice(&[31, 0, 2]);
        assert_eq!(audio_id(&stsd).unwrap(), 2);
        stsd[64] = 0;
        assert!(audio_id(&stsd).is_err());
    }

    #[test]
    fn gains_mute_compatibility_mix_and_preserve_stereo_alignment() {
        let audio = Audio {
            tracks: vec![
                vec![30000; 4],
                vec![100, 200, 300, 400],
                vec![10, 20, 30, 40],
            ],
        };
        assert_eq!(audio.mix(0, 2, &[0, 100, 0]), [100, 200, 300, 400]);
        assert_eq!(audio.mix(1, 2, &[0, 50, 150]), [195, 260, 0, 0]);
        assert_eq!(audio.mix(0, 1, &[0, 0, 0]), [0, 0]);
        assert_eq!(audio.mix(2, 1, &[100, 100, 100]), [0, 0]);
        assert_eq!(Audio::default().mix(0, 2, &[]), [0; 4]);
    }

    #[test]
    fn mix_clips_only_after_all_tracks_are_summed() {
        let audio = Audio {
            tracks: vec![vec![30000, -30000], vec![-20000, 20000]],
        };
        assert_eq!(audio.mix(0, 1, &[150, 0]), [i16::MAX, i16::MIN]);
        assert_eq!(audio.mix(0, 1, &[150, 100]), [25000, -25000]);
    }

    #[test]
    fn preview_fits_both_dimensions_and_never_enlarges() {
        assert_eq!(preview_size(1920, 1080), (960, 540));
        assert_eq!(preview_size(1080, 1920), (302, 540));
        assert_eq!(preview_size(320, 180), (320, 180));
    }
}
