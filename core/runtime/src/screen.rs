//! ScreenNGine. Layouts are resolution-independent. Every driver receives
//! pixels in physical row order and handles its own wire format and release.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::{LazyLock, Mutex};

mod capture;
mod media;
pub use capture::{fps_log, set_fps_log};
mod paint;
mod telemetry;
#[cfg(test)]
mod tests;
pub mod workers;
pub use paint::Renderer;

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
    Date,
    Media,
    CpuLoad,
    CpuTemp,
    GpuLoad,
    GpuTemp,
    Ram,
    Fps,
    Track,
    Rgb,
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
    pub burn_in_shift: bool,
    /// Minutes of Windows session inactivity. Zero disables blanking.
    pub blank_after: u16,
    pub notifications: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            enabled: false,
            brightness: 100,
            rotation: 0,
            background: [0; 3],
            widgets: vec![Widget::default()],
            burn_in_shift: false,
            blank_after: 0,
            notifications: false,
        }
    }
}
impl Layout {
    pub fn valid(&self) -> bool {
        self.brightness <= 100
            && matches!(self.rotation, 0 | 90 | 180 | 270)
            && self.widgets.len() <= 64
            && self
                .widgets
                .iter()
                .filter(|w| w.kind == Kind::Media)
                .count()
                <= 4
            && self.widgets.iter().all(|w| {
                w.x < 1000
                    && w.y < 1000
                    && (1..=1000).contains(&w.width)
                    && (1..=1000).contains(&w.height)
                    && w.text.len() <= 4096
                    && !w.text.contains('\0')
            })
    }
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
            .chunks_exact(3)
            .map(|p| if luminance(p) >= 128 { 255 } else { 0 })
            .collect()
    }
}
fn luminance(rgb: &[u8]) -> u8 {
    ((54 * u16::from(rgb[0]) + 183 * u16::from(rgb[1]) + 19 * u16::from(rgb[2]) + 128) >> 8) as u8
}

type Displays = BTreeMap<String, (String, Display)>;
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
    if !display.valid() || id.trim().is_empty() || name.trim().is_empty() {
        return;
    }
    SCAN.with_borrow_mut(|pending| {
        let item = (name.to_owned(), display);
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
        .map(|(id, (name, d))| (id.clone(), name.clone(), *d))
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
    use std::io::Read;
    let mut json = Vec::new();
    std::fs::File::open(path)?
        .take(1_048_577)
        .read_to_end(&mut json)?;
    if json.len() > 1_048_576 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let layout: Layout = serde_json::from_slice(&json)?;
    if !layout.valid() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(layout)
}

pub fn saved(id: &str) -> Layout {
    path(id).and_then(|path| read(&path)).unwrap_or_default()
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
        return write(path, layout);
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    crate::lights::watch::changed();
    Ok(())
}
pub fn overridden(id: &str) -> bool {
    temporary(id).is_some()
}

/// Changes from another process and lease expiry are checked on every load.
pub fn load(id: &str) -> Layout {
    protected(saved(id), temporary(id))
}
fn protected(user: Layout, override_layout: Option<Layout>) -> Layout {
    let Some(mut layout) = override_layout else {
        return user;
    };
    layout.burn_in_shift = user.burn_in_shift;
    layout.blank_after = user.blank_after;
    layout.notifications = user.notifications;
    layout
}

mod notice;
pub use notice::notify;

pub fn save(id: &str, layout: &Layout) -> io::Result<()> {
    write(path(id)?, layout)
}
fn write(path: std::path::PathBuf, layout: &Layout) -> io::Result<()> {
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
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&bytes)?;
    file.as_file().sync_all()?;
    file.persist(&path).map_err(|e| e.error)?;
    crate::lights::watch::changed();
    Ok(())
}
