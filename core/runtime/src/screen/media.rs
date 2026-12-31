//! Decoders run outside the editor and HID workers. Keep a single visible
//! frame plus a bounded fitted cache for short GIF loops.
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
use std::{
    cell::Cell,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
type Stamp = (u64, std::time::SystemTime);
fn stamp(path: &Path) -> Option<Stamp> {
    if !local_path(path) {
        return None;
    }
    let meta = path.metadata().ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

const PIXELS: u64 = 2_097_152;
const BUDGET: usize = 96 * 1024 * 1024;
static RESERVED: AtomicUsize = AtomicUsize::new(0);
struct Budget(usize);
impl Budget {
    fn claim(pixels: u64) -> Option<Self> {
        if pixels > PIXELS {
            return None;
        }
        // Full canvas, disposal buffer, working image and fitted loop cache.
        let bytes = pixels as usize * 16 + 4 * 1024 * 1024;
        RESERVED
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |n| {
                (n + bytes <= BUDGET).then_some(n + bytes)
            })
            .ok()?;
        Some(Self(bytes))
    }
}
impl Drop for Budget {
    fn drop(&mut self) {
        RESERVED.fetch_sub(self.0, Ordering::AcqRel);
    }
}
#[derive(Default)]
struct State {
    frame: Option<Arc<RgbaImage>>,
    failed: bool,
    previous: Option<Instant>,
    period: Option<Duration>,
}
#[derive(Default)]
pub(super) struct Sources(BTreeMap<Key, Arc<Mutex<State>>>);

impl Sources {
    // Predecoded slide used only for a user-initiated offline export.
    pub(super) fn slide(&mut self, path: &str, w: u32, h: u32, frame: RgbaImage) -> Option<()> {
        let state = Arc::new(Mutex::new(State::default()));
        Target::new(Arc::downgrade(&state), w, h, PathBuf::new()).show(frame)?;
        self.0.insert((path.to_owned(), w, h), state);
        Some(())
    }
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
                    Target::new(output, w, h, name.into()).follow();
                });
            if spawn.is_err() {
                state.lock().unwrap().failed = true;
            }
            self.0.insert(key.clone(), state);
        }
        let mut state = self.0.get(&key)?.lock().ok()?;
        let now = Instant::now();
        if let Some(last) = state.previous.replace(now) {
            state.period =
                Some((now - last).clamp(Duration::from_millis(50), Duration::from_millis(500)));
        }
        state.frame.clone()
    }
    pub(super) fn ready(&self) -> bool {
        self.0.values().all(|state| state.lock().is_ok_and(|s| s.frame.is_some()))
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
    path: PathBuf,
    observed: Cell<Option<Stamp>>,
    check: Cell<Instant>,
}
impl Target {
    fn new(output: Weak<Mutex<State>>, w: u32, h: u32, path: PathBuf) -> Self {
        Self {
            w,
            h,
            output,
            path,
            observed: Cell::new(None),
            check: Cell::new(Instant::now()),
        }
    }
    fn follow(&self) {
        let mut retry = Duration::from_millis(500);
        while self.output.strong_count() > 0 {
            let before = stamp(&self.path);
            self.observed.set(before);
            self.check.set(Instant::now() + Duration::from_secs(1));
            let success = decode(&self.path, self).is_some();
            if success {
                // Static images stay in memory, but can change in place.
                while self.wait(Instant::now() + Duration::from_secs(1)).is_some() {}
            }
            if self.output.strong_count() == 0 {
                return;
            }
            if before != stamp(&self.path) {
                retry = Duration::from_millis(500);
                continue;
            }
            if let Some(state) = self.output.upgrade() {
                let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                state.failed = true;
                state.frame = None;
            }
            let _ = self.wait(Instant::now() + retry);
            retry = (retry * 2).min(Duration::from_secs(30));
        }
    }
    fn period(&self) -> Duration {
        self.output
            .upgrade()
            .and_then(|state| state.lock().ok()?.period)
            .unwrap_or(Duration::from_millis(100))
    }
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
        self.publish(Arc::new(fitted))
    }
    fn publish(&self, fitted: Arc<RgbaImage>) -> Option<()> {
        let output = self.output.upgrade()?;
        let mut state = output.lock().ok()?;
        state.failed = false;
        if state.frame.as_ref() != Some(&fitted) {
            state.frame = Some(fitted);
        }
        Some(())
    }
    fn wait(&self, until: Instant) -> Option<()> {
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if self.output.strong_count() == 0 {
                return None;
            }
            if Instant::now() >= self.check.get() {
                self.check.set(Instant::now() + Duration::from_secs(1));
                if stamp(&self.path) != self.observed.get() {
                    return None;
                }
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
        Some(())
    }
}

pub(super) fn local_path(path: &Path) -> bool {
    if !path.is_absolute() || path.to_string_lossy().starts_with("//") {
        return false;
    }
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return false;
    }
    true
}
fn local_file(path: &Path) -> Option<u64> {
    if !local_path(path) {
        return None;
    }
    let info = path.metadata().ok()?;
    if !info.is_file() || info.len() == 0 {
        return None;
    }
    Some(info.len())
}

pub(super) fn gif(path: &Path) -> Option<image::codecs::gif::GifDecoder<BufReader<std::fs::File>>> {
    use image::ImageDecoder;
    if local_file(path)? > 32 * 1024 * 1024 {
        return None;
    }
    let mut decoder =
        image::codecs::gif::GifDecoder::new(BufReader::new(std::fs::File::open(path).ok()?))
            .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    decoder.set_limits(limits).ok()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > PIXELS {
        return None;
    }
    Some(decoder)
}

fn decode(path: &Path, target: &Target) -> Option<()> {
    let len = local_file(path)?;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    #[cfg(any(windows, target_os = "linux"))]
    if matches!(
        ext.as_str(),
        "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "wmv"
    ) {
        return video::play(path, target);
    }
    if len > 64 * 1024 * 1024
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
    let _budget = Budget::claim(u64::from(w) * u64::from(h))?;
    let mut frames = Vec::new();
    loop {
        let mut bytes = 0;
        let decoder = gif(path)?;
        let mut count = 0;
        for frame in decoder.into_frames() {
            let frame = frame.ok()?;
            let (n, d) = frame.delay().numer_denom_ms();
            let delay = Duration::from_millis((n / d.max(1)).clamp(20, 600_000) as u64);
            target.show(frame.into_buffer())?;
            if frames.len() == count && count < 128 {
                let current = target.output.upgrade()?.lock().ok()?.frame.clone()?;
                bytes += current.len();
                if bytes <= 4 * 1024 * 1024 {
                    frames.push((current, delay));
                }
            }
            target.wait(Instant::now() + delay.max(target.period()))?;
            count += 1;
        }
        if count <= 1 {
            return (count == 1).then_some(());
        }
        if frames.len() == count {
            loop {
                for (frame, delay) in &frames {
                    target.publish(frame.clone())?;
                    target.wait(Instant::now() + (*delay).max(target.period()))?;
                }
            }
        }
        frames.clear();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animation_budget_and_local_path_reject_oversized_canvas_and_unc() {
        assert!(Budget::claim(3900 * 3900).is_none());
        assert!(!local_path(Path::new("//host/share/test.csv")));
        assert!(!local_path(Path::new(r"\\host\share\test.csv")));
    }

    #[test]
    fn an_absent_media_source_recovers_without_recreating_renderer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        let file = path.to_str().unwrap();
        let mut sources = Sources::default();
        assert!(sources.frame(file, 4, 4).is_none());
        let end = Instant::now() + Duration::from_secs(5);
        while !sources.failed(file) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
        RgbaImage::new(4, 4).save(&path).unwrap();
        while sources.frame(file, 4, 4).is_none() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!sources.failed(file));
    }
}
