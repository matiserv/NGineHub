//! Video only. No audio endpoint, shell, URL or network-backed playlist.
use super::{Duration, Instant, Path, RgbaImage, Target};

#[cfg(windows)]
pub(super) fn play(path: &Path, target: &Target) -> Option<()> {
    use windows::{
        Foundation::TimeSpan,
        Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
            ColorManagementMode, ExifOrientationMode,
        },
        Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision},
        Storage::StorageFile,
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        core::HSTRING,
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
    let _apartment = Apartment;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_str()?))
        .ok()?
        .join()
        .ok()?;
    let clip = MediaClip::CreateFromFileAsync(&file).ok()?.join().ok()?;
    let ticks = clip.OriginalDuration().ok()?.Duration;
    let format = clip.GetVideoEncodingProperties().ok()?;
    let (width, height) = (format.Width().ok()?, format.Height().ok()?);
    if ticks <= 0 || width == 0 || height == 0 || width as u64 * height as u64 > 36_000_000 {
        return None;
    }
    let (w, h) = target.dimensions(width, height);
    let movie = MediaComposition::new().ok()?;
    movie.Clips().ok()?.Append(&clip).ok()?;
    let start = Instant::now();
    loop {
        if target.output.strong_count() == 0 {
            return Some(());
        }
        let now = Instant::now();
        let wanted = TimeSpan {
            Duration: ((start.elapsed().as_nanos() / 100) % ticks as u128) as i64,
        };
        let thumb = movie
            .GetThumbnailAsync(
                wanted,
                w as i32,
                h as i32,
                VideoFramePrecision::NearestFrame,
            )
            .ok()?
            .join()
            .ok()?;
        let decoder = BitmapDecoder::CreateAsync(&thumb).ok()?.join().ok()?;
        let (width, height) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
        if width as u64 * height as u64 > 4_194_304 {
            return None;
        }
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Rgba8,
                BitmapAlphaMode::Straight,
                &BitmapTransform::new().ok()?,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )
            .ok()?
            .join()
            .ok()?
            .DetachPixelData()
            .ok()?;
        target.show(RgbaImage::from_raw(width, height, pixels.to_vec())?)?;
        target.wait(now + Duration::from_millis(66).max(target.period()))?;
    }
}

#[cfg(target_os = "linux")]
pub(super) fn play(path: &Path, target: &Target) -> Option<()> {
    use std::{
        io::Read,
        process::{Child, Command, Stdio},
    };
    struct Decoder(Child);
    impl Drop for Decoder {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let (w, h) = (target.w, target.h);
    let filter = format!(
        "fps=15,scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
    );
    // The path is never interpolated into an option. A regular descriptor
    // remains seekable through procfs for MP4s with a trailing movie header.
    let mut ffmpeg = Decoder(
        Command::new("/usr/bin/ffmpeg")
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-stream_loop",
                "-1",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf",
                "-threads",
                "2",
                "-i",
                "/proc/self/fd/0",
                "-map",
                "0:v:0",
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &filter,
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "pipe:1",
            ])
            .stdin(std::fs::File::open(path).ok()?)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?,
    );
    let out = ffmpeg.0.stdout.as_mut()?;
    loop {
        let now = Instant::now();
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        out.read_exact(&mut pixels).ok()?;
        target.show(RgbaImage::from_raw(w, h, pixels)?)?;
        target.wait(now + Duration::from_nanos(1_000_000_000 / 15).max(target.period()))?;
    }
}
