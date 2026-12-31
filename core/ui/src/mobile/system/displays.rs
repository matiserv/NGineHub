//! ScreenNGine import and preview use the same decoder and renderer as the
//! device. Temporary uploads and client-provided strings are never saved paths.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const QUOTA: u64 = 512 * 1024 * 1024;
static IMPORT: Mutex<()> = Mutex::new(());

// The device source declarations and battery names live in the PC UI. Take
// one immutable snapshot for both validation and interpretation on the worker.
#[derive(Default)]
pub(super) struct Inputs {
    pub(super) engines: std::collections::HashSet<String>,
    pub(super) batteries: Vec<(String, String)>,
}
static INPUTS: std::sync::LazyLock<std::sync::RwLock<Arc<Inputs>>> =
    std::sync::LazyLock::new(Default::default);
pub(super) fn refresh(cx: &App) {
    let engines = screen::displays()
        .into_iter()
        .filter_map(|(id, _, _)| crate::screens::supports_app_content(&id, cx).then_some(id))
        .collect();
    let batteries = crate::status::shown(cx)
        .into_iter()
        .map(|s| (ngine_core::telemetry::battery_key(&s.key), s.text()))
        .collect();
    *INPUTS.write().unwrap() = Arc::new(Inputs { engines, batteries });
}
pub(super) fn inputs() -> Arc<Inputs> {
    INPUTS.read().unwrap().clone()
}

pub(super) fn frame(
    req: &Request,
    layout: &Layout,
    display: Display,
    preview: bool,
) -> Result<screen::Frame> {
    first(
        req,
        layout,
        display,
        preview,
        &mut screen::Renderer::default(),
    )
    .map(|(_, f)| f)
}

fn first(
    req: &Request,
    layout: &Layout,
    display: Display,
    preview: bool,
    engine: &mut screen::Renderer,
) -> Result<(Layout, screen::Frame)> {
    let mut scene = layout.preview();
    if preview {
        // Never project desktop notifications, song titles or microphone data
        // into an editor preview. Use Studio's example inputs for these widgets.
        scene.notifications = false;
        scene.app_content = false;
        scene.blank_after = 0;
    }
    let start = Instant::now();
    loop {
        access(req)?;
        let frame = if preview {
            engine.render_example(&scene, display)
        } else {
            engine.render(&scene, display)
        };
        if engine.media_ready() {
            if frame.width != display.width || frame.height != display.height {
                return Err(Failure::Unavailable);
            }
            access(req)?;
            return Ok((scene, frame));
        }
        if start.elapsed() >= Duration::from_secs(3)
            || scene
                .widgets
                .iter()
                .any(|w| w.kind == Kind::Media && engine.media_failed(&w.text))
        {
            return Err(Failure::Unavailable);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn animated(w: &Widget) -> bool {
    match w.kind {
        Kind::Motion(_) | Kind::Aurora | Kind::Instrument(screen::Instrument::Spectrum(_)) => true,
        Kind::Media => Path::new(&w.text)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "gif" | "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "wmv"
                )
            }),
        _ => false,
    }
}

pub(super) fn preview(req: &Request, layout: &Layout, display: Display) -> Outcome {
    let mut engine = screen::Renderer::default();
    let (scene, mut frame) = first(req, layout, display, true, &mut engine)?;
    // Bound the entire strip, leaving large panels at their native resolution.
    let count = if scene.widgets.iter().any(animated) {
        (2_500_000 / (display.width * display.height)).clamp(1, 10)
    } else {
        1
    };
    let mut frames = vec![];
    let started = Instant::now();
    for index in 0..count {
        if index != 0 {
            let at = Duration::from_millis(u64::from(index) * 100);
            std::thread::sleep(at.saturating_sub(started.elapsed()));
            access(req)?;
            frame = engine.render_example(&scene, display);
        }
        let rgb =
            image::RgbImage::from_raw(frame.width, frame.height, std::mem::take(&mut frame.rgb))
                .ok_or(Failure::Unavailable)?;
        frames.push(image::DynamicImage::ImageRgb8(rgb).into_rgba8());
    }
    access(req)?;
    super::super::frames(frames, 100)
}

fn matches_format(bytes: &[u8], ext: &str) -> bool {
    use image::ImageFormat::{Bmp, Gif, Jpeg, Png, WebP};
    match ext {
        "mp4" | "mov" | "m4v" => bytes.get(4..8) == Some(b"ftyp"),
        "webm" => bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
        _ => matches!(
            (image::guess_format(bytes), ext),
            (Ok(Bmp), "bmp")
                | (Ok(Gif), "gif")
                | (Ok(Jpeg), "jpg" | "jpeg")
                | (Ok(Png), "png")
                | (Ok(WebP), "webp")
        ),
    }
}

fn digest(path: &Path, ext: &str) -> Result<String> {
    let mut file = File::open(path).map_err(|_| Failure::Unavailable)?;
    let len = file.metadata().map_err(|_| Failure::Unavailable)?.len();
    if !(1..=MAX_BYTES).contains(&len) {
        return Err(Failure::Invalid);
    }
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    let mut count = 0u64;
    loop {
        let n = file.read(&mut buffer).map_err(|_| Failure::Unavailable)?;
        if n == 0 {
            break;
        }
        if count == 0 && !matches_format(&buffer[..n], ext) {
            return Err(Failure::Invalid);
        }
        hash.update(&buffer[..n]);
        count += n as u64;
        if count > len {
            return Err(Failure::Invalid);
        }
    }
    if count != len {
        return Err(Failure::Invalid);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) struct Pending {
    rollback: Option<PathBuf>,
    _guard: MutexGuard<'static, ()>,
}

impl Pending {
    pub(super) fn commit(&mut self) {
        self.rollback = None;
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(path) = self.rollback.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn stage(dir: &Path, source: &Path, ext: &str) -> Result<(Pending, PathBuf)> {
    let hash = digest(source, ext)?;
    let path = dir.join(format!("{hash}.{ext}"));
    let mut pending = Pending {
        rollback: None,
        _guard: IMPORT.lock().map_err(|_| Failure::Unavailable)?,
    };
    fs::create_dir_all(dir).map_err(|_| Failure::Unavailable)?;
    if path.exists() {
        if digest(&path, ext)? != hash {
            return Err(Failure::Conflict);
        }
        return Ok((pending, path));
    }
    let used = fs::read_dir(dir)
        .map_err(|_| Failure::Unavailable)?
        .try_fold(0u64, |sum, entry| {
            let n = entry
                .and_then(|e| e.metadata())
                .map_err(|_| Failure::Unavailable)?
                .len();
            Ok(sum.saturating_add(n))
        })?;
    let len = source.metadata().map_err(|_| Failure::Unavailable)?.len();
    if used.saturating_add(len) > QUOTA {
        return Err(Failure::Unavailable);
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| Failure::Unavailable)?;
    let mut input = File::open(source).map_err(|_| Failure::Unavailable)?;
    if std::io::copy(&mut input, &mut tmp).map_err(|_| Failure::Unavailable)? != len {
        return Err(Failure::Unavailable);
    }
    tmp.persist_noclobber(&path)
        .map_err(|_| Failure::Unavailable)?;
    pending.rollback = Some(path.clone());
    Ok((pending, path))
}

pub(super) fn import(req: &Request, next: &mut Layout, display: Display) -> Result<Pending> {
    let (source, ext) = req.upload().ok_or(Failure::Invalid)?;
    let root = ngine_platform::data_dir()
        .map_err(|_| Failure::Unavailable)?
        .join("screen-media");
    let (pending, path) = stage(&root, source, ext)?;
    let mut media = gallery::fresh(Kind::Media, display);
    media.text = path.to_str().ok_or(Failure::Invalid)?.to_owned();
    gallery::insert(&mut next.widgets, media);
    if !next.valid() {
        return Err(Failure::Invalid);
    }
    // Require a decodable frame before committing the new layout. No output
    // driver is opened here, even for a panel supporting persistent transfer.
    frame(req, next, display, true)?;
    Ok(pending)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_are_content_addressed_and_rollback_only_uncommitted_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.png");
        let store = dir.path().join("store");
        image::RgbaImage::new(4, 4).save(&source).unwrap();
        assert!(stage(&store, &source, "jpg").is_err());
        assert!(stage(&store, &source, "../png").is_err());
        let (p, file) = stage(&store, &source, "png").unwrap();
        assert_eq!(file.parent(), Some(store.as_path()));
        assert_ne!(file.file_name(), source.file_name());
        drop(p);
        assert!(!file.exists());
        let (mut p, second) = stage(&store, &source, "png").unwrap();
        p.commit();
        drop(p);
        let (p, third) = stage(&store, &source, "png").unwrap();
        drop(p);
        assert_eq!(third, second);
        assert!(second.exists());
        assert!(!matches_format(b"#EXTM3U\n", "mp4"));
    }
}
