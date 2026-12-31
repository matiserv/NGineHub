//! An HWND is the only supported source. WGC provides the isolated window
//! surface; the D3D video processor scales and converts it to NV12 on the GPU.
use super::*;
use std::mem::ManuallyDrop;
use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{
                Common::{DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::{Interface, factory},
};

const BGRA: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 2;

pub(super) struct Capture {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    device: IDirect3DDevice,
    gpu: ID3D11Device,
    context: ID3D11VideoContext,
    scale: Scaler,
    last: Option<ID3D11Texture2D>,
    pub(super) reused_ticks: u64,
}

impl Capture {
    pub fn new(hwnd: isize, format: Format) -> Result<Self> {
        ensure!(
            hwnd != 0 && GraphicsCaptureSession::IsSupported()?,
            "window capture unavailable"
        );
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let mut gpu = None;
        let mut context = None;
        // SAFETY: CreateForWindow validates the HWND before creating a capture
        // item. No monitor, picker, desktop surface or inherited HWND is used.
        let (item, gpu, context, device) = unsafe {
            let item: GraphicsCaptureItem = interop.CreateForWindow(HWND(hwnd as _))?;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut gpu),
                None,
                Some(&mut context),
            )?;
            let gpu = gpu.context("D3D11 device")?;
            let context = context.context("D3D11 context")?;
            // WGC, the MF encoder and the recorder share this device.
            let _ = context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let device: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&gpu.cast::<IDXGIDevice>()?)?.cast()?;
            (item, gpu, context.cast::<ID3D11VideoContext>()?, device)
        };
        let size = item.Size()?;
        let scale = Scaler::new(&gpu, &context, size, format)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, BGRA, BUFFERS, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        // Earlier WGC versions only capture the selected HWND. If the
        // secondary-window option exists, fail closed if it stays enabled.
        match session.SetIncludeSecondaryWindows(false) {
            Ok(()) => ensure!(
                !session.IncludeSecondaryWindows()?,
                "secondary windows enabled"
            ),
            Err(error) if error.code() == windows::Win32::Foundation::E_NOINTERFACE => {}
            Err(error) => return Err(error.into()),
        }
        let _ = session.SetIsCursorCaptureEnabled(false);
        Ok(Self {
            session,
            pool,
            device,
            gpu,
            context,
            scale,
            last: None,
            reused_ticks: 0,
        })
    }

    pub fn manager(&self) -> Result<IMFDXGIDeviceManager> {
        let mut manager = None;
        let mut token = 0;
        // SAFETY: use only the reset token issued with this device manager.
        unsafe {
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.context("DXGI manager")?;
            manager.ResetDevice(&self.gpu, token)?;
            Ok(manager)
        }
    }

    pub fn start(&self) -> Result<()> {
        self.session.StartCapture()?;
        Ok(())
    }

    pub fn next(&mut self, pts: i64, duration: i64) -> Result<Option<IMFSample>> {
        // Drop queued older frames first if WGC renders faster than the target.
        let mut newest = None;
        for _ in 0..BUFFERS {
            match self.pool.TryGetNextFrame() {
                Ok(frame) => {
                    if let Some(old) = newest.replace(frame) {
                        old.Close()?;
                    }
                }
                // Rust's WinRT binding represents success + null as Error::empty.
                Err(e) if e.code() == windows::core::Error::empty().code() => break,
                Err(e) => return Err(e.into()),
            }
        }
        let mut fresh = false;
        if let Some(frame) = newest {
            let size = frame.ContentSize()?;
            if self.scale.size != size {
                frame.Close()?;
                drop(frame);
                self.scale = Scaler::new(&self.gpu, &self.context, size, self.scale.format)?;
                self.pool.Recreate(&self.device, BGRA, BUFFERS, size)?;
            } else {
                // SAFETY: retain a reference to the frame until the Blt is issued.
                let input: ID3D11Texture2D = unsafe {
                    frame
                        .Surface()?
                        .cast::<IDirect3DDxgiInterfaceAccess>()?
                        .GetInterface()?
                };
                self.last = Some(self.scale.convert(&self.gpu, &self.context, &input)?);
                fresh = true;
                frame.Close()?;
            }
        }
        // Static windows produce no fresh frame until their content changes.
        let Some(texture) = &self.last else {
            return Ok(None);
        };
        if !fresh {
            self.reused_ticks += 1;
        }
        // SAFETY: this is a private NV12 texture with just one mip level. MF
        // and any pending writer samples retain their own references to it.
        unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(pts)?;
            sample.SetSampleDuration(duration)?;
            Ok(Some(sample))
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct Scaler {
    format: Format,
    size: SizeInt32,
    video: ID3D11VideoDevice,
    types: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

fn fit(size: SizeInt32, format: Format) -> RECT {
    let (width, height) = (format.width as i32, format.height as i32);
    let scale = (width as f64 / size.Width as f64).min(height as f64 / size.Height as f64);
    let w = ((size.Width as f64 * scale).round() as i32 & !1).max(2);
    let h = ((size.Height as f64 * scale).round() as i32 & !1).max(2);
    let left = ((width - w) / 2) & !1;
    let top = ((height - h) / 2) & !1;
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

impl Scaler {
    fn new(
        gpu: &ID3D11Device,
        context: &ID3D11VideoContext,
        size: SizeInt32,
        format: Format,
    ) -> Result<Self> {
        ensure!(
            size.Width > 0
                && size.Height > 0
                && i64::from(size.Height) * i64::from(size.Width) <= 8192 * 4320,
            "window size"
        );
        let video = gpu.cast::<ID3D11VideoDevice>()?;
        let rate = DXGI_RATIONAL {
            Numerator: format.fps,
            Denominator: 1,
        };
        // SAFETY: all views use the same video device. Keep output dimensions
        // constant across WGC resizes so old and new segments can be remuxed.
        unsafe {
            let types =
                video.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                    InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                    InputFrameRate: rate,
                    InputWidth: size.Width as u32,
                    InputHeight: size.Height as u32,
                    OutputFrameRate: rate,
                    OutputWidth: format.width,
                    OutputHeight: format.height,
                    Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
                })?;
            let processor = video.CreateVideoProcessor(&types, 0)?;
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&fit(size, format)));
            context.VideoProcessorSetOutputBackgroundColor(
                &processor,
                false,
                &D3D11_VIDEO_COLOR::default(),
            );
            Ok(Self {
                format,
                size,
                video,
                types,
                processor,
            })
        }
    }

    fn convert(
        &self,
        gpu: &ID3D11Device,
        context: &ID3D11VideoContext,
        input: &ID3D11Texture2D,
    ) -> Result<ID3D11Texture2D> {
        let mut input_view = None;
        let mut output_view = None;
        let mut output = None;
        // SAFETY: the single-view textures use subresource 0. The video stream
        // owns the input view for one call and drops it on every result path.
        unsafe {
            self.video.CreateVideoProcessorInputView(
                input,
                &self.types,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut input_view),
            )?;
            gpu.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: self.format.width,
                    Height: self.format.height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut output),
            )?;
            let output = output.context("NV12 texture")?;
            self.video.CreateVideoProcessorOutputView(
                &output,
                &self.types,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut output_view),
            )?;
            let view = output_view.context("video output")?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input_view),
                ..Default::default()
            };
            let result =
                context.VideoProcessorBlt(&self.processor, &view, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            result?;
            Ok(output)
        }
    }
}
