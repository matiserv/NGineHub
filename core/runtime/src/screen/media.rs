//! Decoders run outside both the editor and HID workers. Only the current
//! fitted frame is retained. An animated file cannot grow a queue of frames.
use super::{Kind, Widget};
use image::{
    AnimationDecoder, ImageReader, RgbaImage,
    imageops::{self, FilterType},
};
use std::{
    collections::BTreeMap,
    io::BufReader,
    path::Path,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

#[cfg(any(windows, target_os = "linux"))]
mod video;

type Key = (String, u32, u32);
#[derive(Default)]
struct State {
    frame: Option<Arc<RgbaImage>>,
    failed: bool,
}
#[derive(Default)]
pub(super) struct Sources(BTreeMap<Key, Arc<Mutex<State>>>);

impl Sources {
    pub fn retain(&mut self, widgets: &[Widget], width: u32, height: u32) {
        self.0.retain(|(path, w, h), _| {
            widgets.iter().any(|widget| {
                widget.kind == Kind::Media
                    && widget.text == *path
                    && super::paint::size(widget, width, height) == (*w, *h)
            })
        });
    }
    pub fn frame(&mut self, path: &str, w: u32, h: u32) -> Option<Arc<RgbaImage>> {
        if path.is_empty() {
            return None;
        }
        let key = (path.to_owned(), w, h);
        if !self.0.contains_key(&key) {
            // The same photo may be used more than once at different sizes.
            if self.0.len() >= 8 {
                self.0.clear();
            }
            let state = Arc::new(Mutex::new(State::default()));
            let output = Arc::downgrade(&state);
            let name = path.to_owned();
            let spawn = std::thread::Builder::new()
                .name("screen-media".into())
                .spawn(move || {
                    let target = Target { w, h, output };
                    if decode(Path::new(&name), &target).is_none() {
                        if let Some(output) = target.output.upgrade() {
                            output.lock().unwrap().failed = true;
                        }
                    }
                });
            if spawn.is_err() {
                state.lock().unwrap().failed = true;
            }
            self.0.insert(key.clone(), state);
        }
        self.0.get(&key)?.lock().ok()?.frame.clone()
    }
    pub fn failed(&self, path: &str) -> bool {
        self.0
            .iter()
            .any(|((name, _, _), state)| name == path && state.lock().is_ok_and(|s| s.failed))
    }
}
struct Target {
    w: u32,
    h: u32,
    output: Weak<Mutex<State>>,
}
impl Target {
    fn dimensions(&self, w: u32, h: u32) -> (u32, u32) {
        let zoom = (self.w as f64 / w as f64).min(self.h as f64 / h as f64);
        (
            ((w as f64 * zoom).round() as u32).clamp(1, self.w),
            ((h as f64 * zoom).round() as u32).clamp(1, self.h),
        )
    }
    fn show(&self, frame: RgbaImage) -> Option<()> {
        if frame.is_empty() || self.output.strong_count() == 0 {
            return None;
        }
        let (w, h) = self.dimensions(frame.width(), frame.height());
        let fitted = if (w, h) == frame.dimensions() {
            frame
        } else {
            imageops::resize(&frame, w, h, FilterType::Triangle)
        };
        let output = self.output.upgrade()?;
        let mut state = output.lock().ok()?;
        if state.frame.as_deref() != Some(&fitted) {
            state.frame = Some(Arc::new(fitted));
        }
        Some(())
    }
    fn wait(&self, until: Instant) -> Option<()> {
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if self.output.strong_count() == 0 {
                return None;
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
        Some(())
    }
}

fn decode(path: &Path, target: &Target) -> Option<()> {
    if !path.is_absolute() {
        return None;
    }
    #[cfg(windows)]
    if !matches!(path.components().next()?,std::path::Component::Prefix(p) if matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return None;
    }
    let info = path.metadata().ok()?;
    if !info.is_file() || info.len() == 0 {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    #[cfg(any(windows, target_os = "linux"))]
    if matches!(
        ext.as_str(),
        "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "wmv"
    ) {
        return video::play(path, target);
    }
    if info.len() > 64 * 1024 * 1024
        || !matches!(
            ext.as_str(),
            "bmp" | "gif" | "jpeg" | "jpg" | "png" | "webp"
        )
    {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    reader.limits(limits.clone());
    let (w, h) = ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if w as u64 * h as u64 > 20_000_000 {
        return None;
    }
    if reader.format() != Some(image::ImageFormat::Gif) {
        return target.show(reader.decode().ok()?.into_rgba8());
    }
    use image::ImageDecoder;
    loop {
        let mut decoder =
            image::codecs::gif::GifDecoder::new(BufReader::new(std::fs::File::open(path).ok()?))
                .ok()?;
        decoder.set_limits(limits.clone()).ok()?;
        let mut count = 0;
        for frame in decoder.into_frames() {
            let frame = frame.ok()?;
            let (n, d) = frame.delay().numer_denom_ms();
            let delay = Duration::from_millis((n / d.max(1)).clamp(20, 600_000) as u64);
            target.show(frame.into_buffer())?;
            target.wait(Instant::now() + delay)?;
            count += 1;
        }
        if count <= 1 {
            return (count == 1).then_some(());
        }
    }
}
