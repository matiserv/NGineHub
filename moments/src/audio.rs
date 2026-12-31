//! Independent, opt-in WASAPI streams, mixed locally on the recorder clock.
//! No stream can fall back to a default microphone or the system mix.
mod discord;
pub use discord::Discord;
mod mixer;
pub use mixer::Mixer;

use anyhow::{Context, Result, ensure};
use std::{
    marker::PhantomData,
    mem::ManuallyDrop,
    rc::Rc,
    sync::{Arc, mpsc},
    time::Duration,
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::{
            Com::{
                BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, HSTRING, Interface, Ref, implement},
};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
// The encoder normally polls every few milliseconds. Never drain an
// unbounded backlog after a stall or chase a stream that never goes idle.
const MAX_FRAMES: usize = RATE as usize / 5;
/// Keep the AAC clock aligned with the live WASAPI input queues.
pub(crate) const LOOKBEHIND_MS: u64 = 25;

struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: both this component and video use the MTA. S_FALSE also
        // increments the reference count and is balanced by Drop.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: !Send guarantees the matching initialization thread.
        unsafe { CoUninitialize() };
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Completion {
    ready: mpsc::Sender<()>,
    // Windows keeps a reference to the handler until completion. The
    // activation blob stays alive even on a timeout in the recorder.
    _params: Arc<AUDIOCLIENT_ACTIVATION_PARAMS>,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for Completion_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.ready.send(());
        Ok(())
    }
}

fn process_params(pid: u32) -> AUDIOCLIENT_ACTIVATION_PARAMS {
    AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    }
}

fn activate(pid: u32) -> Result<IAudioClient> {
    let (ready, wait) = mpsc::channel();
    let params = Arc::new(process_params(pid));
    let blob = BLOB {
        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
        pBlobData: Arc::as_ptr(&params).cast_mut().cast(),
    };
    let handler: IActivateAudioInterfaceCompletionHandler = Completion {
        ready,
        _params: params,
    }
    .into();
    // This variant borrows memory owned by Completion. PROPVARIANT's
    // default Drop would call PropVariantClear and free it with COM.
    let activation = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 { blob },
                ..Default::default()
            }),
        },
    });
    // SAFETY: VT_BLOB references the read-only input kept by handler. The caller
    // holds the operation and retrieves its result only after the callback.
    let op = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*activation),
            &handler,
        )?
    };
    wait.recv_timeout(Duration::from_secs(3))
        .context("process loopback activation timed out")?;
    let (mut hr, mut interface) = (HRESULT::default(), None);
    // SAFETY: both output slots remain valid through this synchronous query.
    unsafe { op.GetActivateResult(&mut hr, &mut interface)? };
    hr.ok()?;
    Ok(interface.context("missing process audio client")?.cast()?)
}

pub struct Audio {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    // Release both interfaces before uninitializing the apartment.
    _apartment: Apartment,
}

pub struct Microphone(Audio);

impl Microphone {
    /// Only the exact endpoint selected in the hub. Friendly names can be
    /// identical or change when a different device is connected.
    pub fn new(id: &str) -> Result<Self> {
        ensure!(
            !id.trim().is_empty() && id.len() <= 4096 && !id.chars().any(char::is_control),
            "invalid microphone ID"
        );
        let apartment = Apartment::new()?;
        // SAFETY: IMMDevice is queried on its owning apartment. GetId returns
        // a COM allocation which is freed even if UTF-16 conversion failed.
        let client = unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDevice(&HSTRING::from(id))?;
            ensure!(
                device.GetState()? == DEVICE_STATE_ACTIVE
                    && device.cast::<IMMEndpoint>()?.GetDataFlow()? == eCapture,
                "selected microphone unavailable"
            );
            let raw = device.GetId()?;
            let actual = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            ensure!(actual? == id, "microphone endpoint changed");
            device.Activate::<IAudioClient>(CLSCTX_ALL, None)?
        };
        Ok(Self(Audio::start(apartment, client, 0)?))
    }

    pub fn drain(&mut self) -> Result<Vec<i16>> {
        self.0.drain()
    }
}

impl Audio {
    pub fn new(pid: u32) -> Result<Self> {
        ensure!(pid != 0, "missing audio process");
        let apartment = Apartment::new()?;
        let client = activate(pid)?;
        Self::start(apartment, client, AUDCLNT_STREAMFLAGS_LOOPBACK)
    }

    fn start(apartment: Apartment, client: IAudioClient, flags: u32) -> Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: the selected process or endpoint has been activated and
        // the format is read synchronously. No alternate source is opened.
        let capture = unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                2_000_000, // 200 ms, measured in 100 ns units.
                0,
                &format,
                None,
            )?;
            let capture = client.GetService::<IAudioCaptureClient>()?;
            client.Start()?;
            capture
        };
        Ok(Self {
            capture,
            client,
            _apartment: apartment,
        })
    }

    /// Interleaved s16 stereo, 48 kHz. A gap without packets is represented
    /// by an empty block. The encoder fills gaps using the video clock.
    pub fn drain(&mut self) -> Result<Vec<i16>> {
        let mut out = Vec::new();
        // SAFETY: this is the only consumer of capture. Every packet read is
        // copied before ReleaseBuffer on this thread. Silent data may be null.
        unsafe {
            while out.len() < MAX_FRAMES * CHANNELS && self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if frames == 0 {
                    break;
                }
                let copied = append_packet(&mut out, data, frames as usize, flags);
                self.capture.ReleaseBuffer(frames)?;
                copied?;
            }
        }
        Ok(out)
    }
}

/// SAFETY: data is the WASAPI buffer for the given number of frames. It
/// remains valid for this call and may be absent only on a silent packet.
unsafe fn append_packet(
    out: &mut Vec<i16>,
    data: *const u8,
    frames: usize,
    flags: u32,
) -> Result<()> {
    ensure!(frames <= MAX_FRAMES, "oversized process audio packet");
    let samples = frames * CHANNELS;
    let offset = out.len();
    let take = samples.min(MAX_FRAMES * CHANNELS - offset);
    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
    ensure!(silent || !data.is_null(), "missing process audio packet");
    out.resize(offset + take, 0);
    if !silent {
        // SAFETY: the WASAPI format guarantees exactly four bytes per frame.
        // Copy bytes so no additional input alignment is assumed.
        unsafe {
            std::ptr::copy_nonoverlapping(data, out[offset..].as_mut_ptr().cast(), take * 2);
        }
    }
    Ok(())
}

impl Drop for Audio {
    fn drop(&mut self) {
        // SAFETY: construction requires a successful Start.
        let _ = unsafe { self.client.Stop() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_requested_process_tree_can_be_selected() {
        assert!(Audio::new(0).is_err());
        for id in ["", "  ", "mic\0other", "x\r"] {
            assert!(Microphone::new(id).is_err());
        }
        let params = process_params(123);
        assert_eq!(
            params.ActivationType,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK
        );
        // SAFETY: process_params initialized this exact union field.
        let selection = unsafe { params.Anonymous.ProcessLoopbackParams };
        assert_eq!(selection.TargetProcessId, 123);
        assert_eq!(
            selection.ProcessLoopbackMode,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
        );
    }

    #[test]
    #[ignore = "requires Windows process loopback, run alone on the silent test process"]
    fn silent_test_process_never_substitutes_another_endpoint() -> Result<()> {
        // This isolated test executable does not produce any audio and has
        // no children. No microphones or hardware render endpoints are used.
        let mut stream = Audio::new(std::process::id())?;
        std::thread::sleep(Duration::from_millis(32));
        // Float-to-integer PCM conversion may dither digital silence by one
        // least-significant bit. Reject any audible signal.
        ensure!(
            stream
                .drain()?
                .iter()
                .all(|sample| sample.unsigned_abs() <= 1)
        );
        Ok(())
    }

    #[test]
    fn stereo_silence_and_bounded_delivery_without_a_device() {
        let frames = [-1024_i16, 300, 2048, -200];
        let mut out = Vec::new();
        // SAFETY: the synthetic interleaved buffer contains two frames. All
        // other calls use silence or check rejection before any pointer read.
        unsafe {
            append_packet(&mut out, frames.as_ptr().cast(), 2, 0).unwrap();
            append_packet(
                &mut out,
                std::ptr::null(),
                2,
                AUDCLNT_BUFFERFLAGS_SILENT.0 as u32,
            )
            .unwrap();
            assert_eq!(out, [-1024, 300, 2048, -200, 0, 0, 0, 0]);
            assert!(append_packet(&mut out, std::ptr::null(), 1, 0).is_err());
            assert!(append_packet(&mut out, std::ptr::null(), MAX_FRAMES + 1, 0).is_err());
            out.resize(MAX_FRAMES * CHANNELS - 2, 0);
            append_packet(&mut out, frames.as_ptr().cast(), 2, 0).unwrap();
            assert_eq!(out.len(), MAX_FRAMES * CHANNELS);
            assert!(out.ends_with(&[-1024, 300]));
        }
    }
}
