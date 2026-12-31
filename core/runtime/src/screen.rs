//! ScreenNGine. Layouts are resolution-independent. Every driver receives
//! pixels in physical row order and handles its own wire format and release.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::{LazyLock, Mutex};

pub(crate) mod capture;
pub mod fallback;
pub mod import;
mod instrument;
pub use instrument::{Demand, Feeds, Instrument};
mod media;
pub use capture::{fps_log, set_fps_log};
mod pages;
pub use pages::{MAX_PAGES, Page, PageRef};
mod paint;
mod upload;
mod views;
pub use upload::{
    Slide, Upload, has_clock, register_upload, streaming_displays, sync_clock, upload, upload_only,
};
pub use views::views;
pub mod playback;
use crate::telemetry;
#[cfg(test)]
mod tests;
pub mod workers;
pub use paint::Renderer;

/// Reuse the display compositor's typeface, ink bounds and bitmap fallback
/// for an alpha-composited in-game label.
#[cfg(windows)]
pub fn label_mask(text: &str, width: u32, height: u32) -> Option<image::GrayImage> {
    paint::mask(text, width.clamp(1, 4096), height.clamp(1, 512))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub round: bool,
    pub mono: bool,
}
impl Display {
    pub fn valid(self) -> bool {
        (1..=4096).contains(&self.width)
            && (1..=4096).contains(&self.height)
            && self.width * self.height <= 4_194_304
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Clock,
    /// Godzina i minuta bez sekund.
    ShortClock,
    /// Godzina nad minutami, dla kwadratowych i pionowych pól.
    StackedClock,
    Analog,
    Binary,
    Date,
    /// Skrót dnia tygodnia, dzień i nazwa miesiąca.
    LongDate,
    Weekday,
    Calendar,
    Moon,
    /// Czas pracy komputera od uruchomienia.
    Uptime,
    Media,
    CpuLoad,
    CpuGraph,
    CpuTemp,
    GpuLoad,
    GpuMemory,
    GpuTemp,
    Ram,
    Fps,
    Track,
    Artist,
    TrackTime,
    TrackBar,
    Rgb,
    Motion(crate::oled::Scene),
    Instrument(Instrument),
    Gradient,
    Aurora,
}

/// Positions in thousandths of the logical canvas, before rotation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Widget {
    pub kind: Kind,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub color: [u8; 3],
    /// Local file for Media, user text for Text, optional live key for Rgb.
    pub text: String,
}
impl Widget {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            x: 0,
            y: 0,
            width: 1000,
            height: 1000,
            color: [255; 3],
            text: String::new(),
        }
    }
}
impl Default for Widget {
    fn default() -> Self {
        Self::new(Kind::Clock)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Layout {
    pub enabled: bool,
    pub brightness: u8,
    pub rotation: u16,
    pub background: [u8; 3],
    pub widgets: Vec<Widget>,
    /// Keep the active canvas at the original JSON keys. Older readers see
    /// the selected page, and older files open as a one-page layout.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page_name: String,
    #[serde(skip_serializing_if = "is_first")]
    pub active_page: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other_pages: Vec<Page>,
    pub burn_in_shift: bool,
    /// Minutes of Windows session inactivity. Zero disables blanking.
    pub blank_after: u16,
    pub notifications: bool,
    /// Local OLED SDK access is granted per physical display by the user.
    /// A temporary project or a role-based legacy setting cannot grant it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub app_content: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            enabled: false,
            brightness: 100,
            rotation: 0,
            background: [0; 3],
            widgets: vec![Widget::default()],
            page_name: String::new(),
            active_page: 0,
            other_pages: Vec::new(),
            burn_in_shift: false,
            blank_after: 0,
            notifications: false,
            app_content: false,
        }
    }
}

fn is_first(index: &usize) -> bool {
    *index == 0
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Row-major RGB24, black outside round panels.
    pub rgb: Vec<u8>,
}
impl Frame {
    /// One byte per pixel, either 0 or 255. Packing depends on the device.
    pub fn mono(&self) -> Vec<u8> {
        self.rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| if luminance(p) >= 128 { 255 } else { 0 })
            .collect()
    }
}
fn luminance(rgb: &[u8]) -> u8 {
    ((54 * u16::from(rgb[0]) + 183 * u16::from(rgb[1]) + 19 * u16::from(rgb[2]) + 128) >> 8) as u8
}

struct Registered {
    upload: Option<Upload>,
    instance: String,
    name: String,
    display: Display,
}
type Displays = BTreeMap<String, Registered>;
static DISPLAYS: LazyLock<Mutex<Displays>> = LazyLock::new(Default::default);
thread_local! { static SCAN:std::cell::RefCell<Option<Displays>>=const{std::cell::RefCell::new(None)}; }

/// Called in the hub's inventory scan, including for displays driven by a
/// separate process. Publish one consistent list and forget unplugged panels.
pub fn discover<T>(scan: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            SCAN.set(None);
        }
    }
    if SCAN.with_borrow(Option::is_some) {
        return scan();
    }
    SCAN.set(Some(Displays::new()));
    let _reset = Reset;
    let result = scan();
    *DISPLAYS.lock().unwrap_or_else(|e| e.into_inner()) = SCAN.take().unwrap_or_default();
    result
}

pub fn register(id: &str, name: &str, display: Display) {
    register_for(id, id, name, display)
}

/// One physical instance can expose multiple independently configured surfaces.
/// The UI never needs to parse a driver's display identifier.
pub fn register_for(id: &str, instance: &str, name: &str, display: Display) {
    register_target(id, instance, name, display, None);
}

fn register_target(id: &str, instance: &str, name: &str, display: Display, upload: Option<Upload>) {
    if !display.valid()
        || id.trim().is_empty()
        || instance.trim().is_empty()
        || name.trim().is_empty()
    {
        return;
    }
    SCAN.with_borrow_mut(|pending| {
        let item = Registered {
            upload,
            instance: instance.to_owned(),
            name: name.to_owned(),
            display,
        };
        if let Some(map) = pending {
            map.insert(id.to_owned(), item);
        } else {
            DISPLAYS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.to_owned(), item);
        }
    });
}

pub fn displays() -> Vec<(String, String, Display)> {
    DISPLAYS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(id, entry)| (id.clone(), entry.name.clone(), entry.display))
        .collect()
}

pub fn display_ids(instance: &str) -> Vec<String> {
    DISPLAYS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|(_, entry)| entry.instance == instance)
        .map(|(id, _)| id.clone())
        .collect()
}

fn path(id: &str) -> io::Result<std::path::PathBuf> {
    if id.trim().is_empty() || id.len() > 4096 || id.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(ngine_platform::data_dir()?
        .join("screens")
        .join(format!("{}.json", crate::adapters::interface_key(id))))
}

fn read(path: &std::path::Path) -> io::Result<Layout> {
    load_file(path, false)
}

/// Read-only playback can omit a future widget. Keep the original file
/// intact and the editor on the strict path so saving cannot erase it.
fn load_file(path: &std::path::Path, playback: bool) -> io::Result<Layout> {
    use std::io::Read;
    let mut json = Vec::new();
    std::fs::File::open(path)?
        .take(1_048_577)
        .read_to_end(&mut json)?;
    if json.len() > 1_048_576 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let layout: Layout = match serde_json::from_slice(&json) {
        Ok(layout) => layout,
        Err(_) if playback => {
            fn known(page: &mut serde_json::Value) {
                if let Some(widgets) = page.get_mut("widgets").and_then(|v| v.as_array_mut()) {
                    widgets.retain(|w| {
                        w.get("kind")
                            .is_none_or(|k| serde_json::from_value::<Kind>(k.clone()).is_ok())
                    });
                }
            }
            let mut data: serde_json::Value = serde_json::from_slice(&json)?;
            known(&mut data);
            if let Some(pages) = data.get_mut("other_pages").and_then(|v| v.as_array_mut()) {
                pages.iter_mut().for_each(known);
            }
            serde_json::from_value(data)?
        }
        Err(e) => return Err(e.into()),
    };
    if !layout.valid() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(layout)
}

/// Only an absent layout can offer migration. Never replace a damaged file
/// with defaults or import an old profile on an I/O failure.
pub fn read_saved(id: &str) -> io::Result<Option<Layout>> {
    read_optional(&path(id)?)
}

fn read_optional(path: &std::path::Path) -> io::Result<Option<Layout>> {
    match read(path) {
        Ok(layout) => Ok(Some(layout)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn saved(id: &str) -> Layout {
    path(id)
        .and_then(|path| load_file(&path, true))
        .unwrap_or_else(|_| initial(id))
}

/// The SteelSeries OLED identifier also works in the standalone engine
/// before its own inventory scan. LCDs keep the original defaults.
pub fn initial(id: &str) -> Layout {
    if id.starts_with("steelseries-oled:") {
        Layout {
            burn_in_shift: true,
            blank_after: 10,
            ..Layout::default()
        }
    } else {
        Layout::default()
    }
}

fn overlay(id: &str) -> io::Result<std::path::PathBuf> {
    Ok(path(id)?.with_extension("live.json"))
}

fn temporary(id: &str) -> Option<Layout> {
    lease(&overlay(id).ok()?, std::time::SystemTime::now())
}
fn lease(path: &std::path::Path, now: std::time::SystemTime) -> Option<Layout> {
    let file = std::fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if info.len() > 1_048_576
        || now.duration_since(info.modified().ok()?).ok()? >= std::time::Duration::from_secs(8)
    {
        return None;
    }
    let layout: Layout = serde_json::from_reader(std::io::BufReader::new(std::io::Read::take(
        file, 1_048_577,
    )))
    .ok()?;
    layout.valid().then_some(layout)
}

/// Each refresh is atomic. An SDK crash cannot leave a permanent takeover.
pub fn override_layout(id: &str, layout: Option<&Layout>) -> io::Result<()> {
    let path = overlay(id)?;
    if let Some(layout) = layout {
        return publish(path, layout, Expected::Temporary).map(|_| ());
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    crate::lights::watch::changed();
    Ok(())
}
/// A heartbeat extends an existing, process-owned file. It does not publish
/// a new layout, sync to durable storage or wake unrelated RGB workers.
pub(crate) fn renew(id: &str) -> io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .open(overlay(id)?)?
        .set_modified(std::time::SystemTime::now())
}
pub fn overridden(id: &str) -> bool {
    temporary(id).is_some()
}

type FileStamp = Option<(std::time::SystemTime, u64)>;
fn stamp(path: &std::path::Path) -> FileStamp {
    let m = path.metadata().ok()?;
    Some((m.modified().ok()?, m.len()))
}
#[derive(Default)]
struct Cached {
    saved: FileStamp,
    temporary: FileStamp,
    merged: Option<Layout>,
}

/// Check changes from other processes and lease expiry without reparsing
/// two unchanged documents on every frame.
pub fn load(id: &str) -> Layout {
    thread_local! {static CACHE:std::cell::RefCell<BTreeMap<String,Cached>>=const{std::cell::RefCell::new(BTreeMap::new())};}
    let Ok(file) = path(id) else {
        return initial(id);
    };
    let live = file.with_extension("live.json");
    let base = stamp(&file);
    let temporary = stamp(&live).filter(|(at, _)| {
        at.elapsed()
            .is_ok_and(|age| age < std::time::Duration::from_secs(8))
    });
    CACHE.with_borrow_mut(|cache| {
        if cache.len() > 128 {
            cache.clear();
        }
        let entry = cache.entry(id.to_owned()).or_default();
        if entry.saved != base || entry.temporary != temporary || entry.merged.is_none() {
            entry.saved = base;
            entry.temporary = temporary;
            let user = base
                .and_then(|_| load_file(&file, true).ok())
                .unwrap_or_else(|| initial(id));
            let overlay = temporary.and_then(|_| lease(&live, std::time::SystemTime::now()));
            entry.merged = Some(protected(user, overlay));
        }
        entry.merged.clone().unwrap_or_else(|| initial(id))
    })
}
fn protected(user: Layout, override_layout: Option<Layout>) -> Layout {
    let Some(mut layout) = override_layout else {
        return user;
    };
    layout.burn_in_shift = user.burn_in_shift;
    layout.blank_after = user.blank_after;
    layout.notifications = user.notifications;
    layout.app_content = user.enabled && user.app_content;
    layout
}

mod notice;
pub use notice::notify;

pub fn save(id: &str, layout: &Layout) -> io::Result<()> {
    write(path(id)?, layout)
}

/// Compare and publish under the same cross-process lock. A missing file and
/// an existing default layout are distinct. Corrupt input is never replaced.
pub fn save_if_unchanged(id: &str, expected: Option<&Layout>, layout: &Layout) -> io::Result<bool> {
    publish(path(id)?, layout, Expected::Same(expected))
}

enum Expected<'a> {
    Any,
    Temporary,
    Same(Option<&'a Layout>),
}

fn write(path: std::path::PathBuf, layout: &Layout) -> io::Result<()> {
    publish(path, layout, Expected::Any).map(|_| ())
}

fn publish(path: std::path::PathBuf, layout: &Layout, expected: Expected<'_>) -> io::Result<bool> {
    if !layout.valid() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let bytes = serde_json::to_vec_pretty(layout)?;
    if bytes.len() > 1_048_576 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let _guard = crate::lights::lock(&path)?;
    if let Expected::Same(previous) = expected
        && read_optional(&path)?.as_ref() != previous
    {
        return Ok(false);
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&bytes)?;
    if !matches!(expected, Expected::Temporary) {
        file.as_file().sync_all()?;
    }
    let until = std::time::Instant::now() + std::time::Duration::from_millis(200);
    loop {
        match file.persist(&path) {
            Ok(_) => break,
            Err(error)
                if cfg!(windows)
                    && matches!(error.error.raw_os_error(), Some(5 | 32))
                    && std::time::Instant::now() < until =>
            {
                file = error.file;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => return Err(error.error),
        }
    }
    crate::lights::watch::changed();
    Ok(true)
}
