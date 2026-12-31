//! A continuous sink writer per stream. The sample grabber delivers H.264 and
//! raw AAC access units into memory; the MP4 muxer only runs on actual saves.
use super::*;
use std::sync::mpsc::{self, Receiver, SyncSender};
use windows::Win32::Foundation::E_FAIL;
use windows::core::{GUID, Ref, Result as WinResult, implement};

#[implement(IMFSampleGrabberSinkCallback)]
struct Packets(SyncSender<Packet>);

impl IMFClockStateSink_Impl for Packets_Impl {
    fn OnClockStart(&self, _: i64, _: i64) -> WinResult<()> {
        Ok(())
    }
    fn OnClockStop(&self, _: i64) -> WinResult<()> {
        Ok(())
    }
    fn OnClockPause(&self, _: i64) -> WinResult<()> {
        Ok(())
    }
    fn OnClockRestart(&self, _: i64) -> WinResult<()> {
        Ok(())
    }
    fn OnClockSetRate(&self, _: i64, _: f32) -> WinResult<()> {
        Ok(())
    }
}

impl IMFSampleGrabberSinkCallback_Impl for Packets_Impl {
    fn OnSetPresentationClock(&self, _: Ref<IMFPresentationClock>) -> WinResult<()> {
        Ok(())
    }
    fn OnShutdown(&self) -> WinResult<()> {
        Ok(())
    }

    fn OnProcessSample(
        &self,
        _: *const GUID,
        _: u32,
        pts: i64,
        duration: i64,
        data: *const u8,
        len: u32,
    ) -> WinResult<()> {
        if len == 0 {
            return Ok(());
        }
        if data.is_null() || len > 8 * 1024 * 1024 {
            return Err(E_FAIL.into());
        }
        // SAFETY: MF lends exactly len bytes for this callback. Copy before returning.
        let data = unsafe { std::slice::from_raw_parts(data, len as usize) }.into();
        self.0
            .try_send(Packet {
                pts,
                duration,
                data,
            })
            .map_err(|_| E_FAIL.into())
    }
}

pub(super) fn attributes() -> Result<IMFAttributes> {
    let mut store = None;
    // SAFETY: valid empty out parameter.
    unsafe {
        MFCreateAttributes(&mut store, 6)?;
    }
    store.context("MF attributes")
}

pub(super) fn video_type(fmt: Format, encoded: bool) -> Result<IMFMediaType> {
    // SAFETY: the media type is private until it has all required attributes.
    unsafe {
        let media = MFCreateMediaType()?;
        media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        let subtype = if encoded {
            MFVideoFormat_H264
        } else {
            MFVideoFormat_NV12
        };
        media.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        media.SetUINT64(
            &MF_MT_FRAME_SIZE,
            (u64::from(fmt.width) << 32) | u64::from(fmt.height),
        )?;
        media.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fmt.fps) << 32) | 1)?;
        media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        if encoded {
            media.SetUINT32(
                &MF_MT_AVG_BITRATE,
                if fmt.fps == 60 { 12_000_000 } else { 6_000_000 },
            )?;
            media.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
        } else {
            media.SetUINT32(&MF_MT_DEFAULT_STRIDE, fmt.width)?;
            media.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        }
        Ok(media)
    }
}

pub(super) fn audio_type(encoded: bool) -> Result<IMFMediaType> {
    // SAFETY: PCM input and low complexity AAC output are both 48 kHz stereo.
    unsafe {
        let media = MFCreateMediaType()?;
        media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        let subtype = if encoded {
            MFAudioFormat_AAC
        } else {
            MFAudioFormat_PCM
        };
        media.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        media.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        media.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
        media.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        media.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            if encoded { 16_000 } else { 192_000 },
        )?;
        media.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, if encoded { 1 } else { 4 })?;
        if encoded {
            media.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            media.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        }
        Ok(media)
    }
}

pub(super) fn sample(data: &[u8], pts: i64, duration: i64) -> Result<IMFSample> {
    let count = u32::try_from(data.len())?;
    // SAFETY: this new MF buffer has capacity count. No fallible work or early
    // returns between locking the buffer and releasing its pointer.
    unsafe {
        let buffer = MFCreateMemoryBuffer(count)?;
        let mut dest = std::ptr::null_mut();
        buffer.Lock(&mut dest, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), dest, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(count)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(pts)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

pub(super) struct Encoder {
    writer: IMFSinkWriter,
    receiver: Receiver<Packet>,
    activate: IMFActivate,
}

impl Encoder {
    pub fn new(fmt: Format, video: bool, manager: Option<&IMFDXGIDeviceManager>) -> Result<Self> {
        let (send, receiver) = mpsc::sync_channel(192);
        let callback: IMFSampleGrabberSinkCallback = Packets(send).into();
        let (output, input) = if video {
            (video_type(fmt, true)?, video_type(fmt, false)?)
        } else {
            (audio_type(true)?, audio_type(false)?)
        };
        // SAFETY: the grabber holds a reference to the thread-safe callback.
        // Its single fixed stream has index zero. Shutdown releases the sink.
        unsafe {
            let activate = MFCreateSampleGrabberSinkActivate(&output, &callback)?;
            activate.SetUINT32(&MF_SAMPLEGRABBERSINK_IGNORE_CLOCK, 1)?;
            let sink: IMFMediaSink = activate.ActivateObject()?;
            let config = attributes()?;
            config.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let codec = attributes()?;
            if video {
                if let Some(manager) = manager {
                    config.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, manager)?;
                }
                config.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                codec.SetUINT32(&CODECAPI_AVEncMPVGOPSize, fmt.fps)?;
                codec.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
                codec.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
            }
            let writer = MFCreateSinkWriterFromMediaSink(&sink, &config)?;
            let encoder = Self {
                writer,
                receiver,
                activate,
            };
            encoder
                .writer
                .SetInputMediaType(0, &input, &codec)
                .context("MF input format")?;
            encoder
                .writer
                .BeginWriting()
                .context("MF encoder startup")?;
            Ok(encoder)
        }
    }

    pub fn push(&self, sample: &IMFSample) -> Result<()> {
        // SAFETY: BeginWriting has succeeded for the matching stream.
        unsafe {
            self.writer.WriteSample(0, sample)?;
        }
        Ok(())
    }

    pub fn drain(&self) -> impl Iterator<Item = Packet> + '_ {
        self.receiver.try_iter()
    }

    pub fn finish(&self) -> Result<()> {
        // SAFETY: invoked once, after all frames for this track.
        unsafe {
            self.writer.Finalize()?;
        }
        Ok(())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: ShutdownObject releases the grabber even when capture fails.
        unsafe {
            let _ = self.activate.ShutdownObject();
        }
    }
}
