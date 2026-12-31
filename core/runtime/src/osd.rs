//! Windows overlay preferences. No readings, window handles or recording
//! permissions belong in this file. Games inherit changes until customized.
use crate::telemetry::Metric;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Pc,
    Game,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameMetric {
    Rates,
    Average,
    Low1,
    Low01,
    Mean,
    P99,
}

impl FrameMetric {
    pub const ALL: [Self; 6] = [
        Self::Rates,
        Self::Average,
        Self::Low1,
        Self::Low01,
        Self::Mean,
        Self::P99,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Battery,
    Profile,
    Microphone,
    ChatMix,
    Clips,
}

impl Widget {
    pub const ALL: [Self; 5] = [
        Self::Battery,
        Self::Profile,
        Self::Microphone,
        Self::ChatMix,
        Self::Clips,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    pub bar: bool,
    pub performance: bool,
    pub charts: bool,
    pub scope: Scope,
    pub memory_gb: bool,
    pub frames: Vec<FrameMetric>,
    pub presentmon: bool,
    pub widgets: Vec<Widget>,
    pub metrics: Vec<Metric>,
    /// An instance key, never the display name. None chooses a unique
    /// headset or the sole reporting device, never an arbitrary first one.
    pub battery: Option<String>,
    pub microphone: Option<String>,
    pub low: u8,
    pub monitor: String,
    pub corner: u8,
    pub margin: u16,
    pub scale: u16,
    pub opacity: u8,
    pub contrast: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            bar: false,
            performance: false,
            charts: true,
            scope: Scope::Pc,
            memory_gb: false,
            frames: vec![FrameMetric::Rates, FrameMetric::Low1],
            presentmon: true,
            widgets: Widget::ALL.to_vec(),
            metrics: vec![
                Metric::Fps,
                Metric::CpuLoad,
                Metric::CpuTemp,
                Metric::GpuLoad,
                Metric::GpuTemp,
                Metric::Ram,
                Metric::GpuMemory,
            ],
            battery: None,
            microphone: None,
            low: 20,
            monitor: String::new(),
            corner: 1,
            margin: 16,
            scale: 100,
            opacity: 92,
            contrast: false,
        }
    }
}

fn distinct<T: PartialEq>(items: &[T], max: usize) -> bool {
    items.len() <= max
        && items
            .iter()
            .enumerate()
            .all(|(i, x)| !items[..i].contains(x))
}

impl Layout {
    pub fn valid(&self) -> bool {
        self.corner < 4
            && self.margin <= 128
            && (60..=200).contains(&self.scale)
            && (30..=100).contains(&self.opacity)
            && (1..=50).contains(&self.low)
            && self.monitor.len() <= 128
            && !self.monitor.chars().any(char::is_control)
            && self
                .battery
                .as_deref()
                .is_none_or(|id| !id.is_empty() && id.len() <= 2048)
            && self
                .microphone
                .as_deref()
                .is_none_or(|id| !id.is_empty() && id.len() <= 2048)
            && distinct(&self.widgets, Widget::ALL.len())
            && distinct(&self.metrics, Metric::ALL.len())
            && distinct(&self.frames, FrameMetric::ALL.len())
            && !self.metrics.is_empty()
            && (!self.widgets.is_empty() || (self.performance && !self.bar))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub path: PathBuf,
    pub layout: Option<Layout>,
    pub csv: Option<PathBuf>,
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub default_layout: Layout,
    pub games: Vec<Game>,
    /// Ctrl+Alt+Fn. Zero skips registration.
    pub visibility_key: u8,
    pub performance_key: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            default_layout: Layout::default(),
            games: vec![],
            visibility_key: 9,
            performance_key: 10,
        }
    }
}

const FILE: &str = "overlay-v1.json";
const MAX_SIZE: u64 = 512 * 1024;
pub const MAX_GAMES: usize = 128;

impl Settings {
    pub fn game(&self, path: &Path) -> Option<&Game> {
        self.games.iter().find(|g| same_path(&g.path, path))
    }
    pub fn layout<'a>(&'a self, game: Option<&'a Game>) -> &'a Layout {
        game.and_then(|g| g.layout.as_ref())
            .unwrap_or(&self.default_layout)
    }
    pub fn valid(&self) -> bool {
        self.default_layout.valid()
            && self.visibility_key <= 12
            && self.performance_key <= 12
            && (self.visibility_key == 0 || self.visibility_key != self.performance_key)
            && self.games.len() <= MAX_GAMES
            && self.games.iter().enumerate().all(|(i, g)| {
                g.path.is_absolute()
                    && g.path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                    && g.layout.as_ref().is_none_or(Layout::valid)
                    && g.csv.as_deref().is_none_or(crate::osd_metrics::valid_csv)
                    && !self.games[..i].iter().any(|other| {
                        same_path(&other.path, &g.path)
                            || g.csv
                                .as_ref()
                                .zip(other.csv.as_ref())
                                .is_some_and(|(a, b)| same_path(a, b))
                    })
            })
    }
    pub fn load() -> io::Result<Self> {
        Self::read(&ngine_platform::data_dir()?.join(FILE))
    }
    fn read(path: &Path) -> io::Result<Self> {
        let f = match std::fs::File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        if f.metadata()?.len() > MAX_SIZE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let data: Self = serde_json::from_reader(io::BufReader::new(f))?;
        data.valid()
            .then_some(data)
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
    pub fn save(&self, expected: &Self) -> io::Result<()> {
        self.write(&ngine_platform::data_dir()?.join(FILE), expected)
    }
    fn write(&self, path: &Path, expected: &Self) -> io::Result<()> {
        if !self.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        lock.try_lock()?;
        if &Self::read(path)? != expected {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        crate::atomic_file::replace(tmp.into_temp_path(), path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game(dir: &str) -> Game {
        Game {
            path: format!(r"C:\{dir}\game.exe").into(),
            layout: None,
            csv: None,
        }
    }

    #[test]
    fn exact_path_inherits_until_override_and_conflicts_do_not_erase_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let empty = Settings::read(&file).unwrap();
        assert!(!empty.enabled);
        let mut s = empty.clone();
        s.games = vec![game("one"), game("two")];
        s.games[1].layout = Some(Layout {
            corner: 2,
            ..Layout::default()
        });
        s.default_layout.corner = 3;
        assert_eq!(s.layout(s.game(Path::new(r"c:\one\GAME.EXE"))).corner, 3);
        assert_eq!(s.layout(s.game(Path::new(r"C:\two\game.exe"))).corner, 2);
        assert!(s.game(Path::new(r"C:\three\game.exe")).is_none());
        s.write(&file, &empty).unwrap();
        assert_eq!(
            empty.write(&file, &empty).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(Settings::read(&file).unwrap(), s);
        std::fs::write(&file, b"{").unwrap();
        assert!(empty.write(&file, &empty).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{");
    }
    #[test]
    fn old_layouts_inherit_units_and_new_overrides_round_trip() {
        let defaults: Layout = serde_json::from_str(r#"{"performance":true}"#).unwrap();
        assert_eq!(defaults.scope, Scope::Pc);
        assert!(!defaults.memory_gb);
        let mut custom = Layout {
            scope: Scope::Both,
            memory_gb: true,
            frames: FrameMetric::ALL.to_vec(),
            presentmon: false,
            ..defaults
        };
        assert!(custom.valid());
        assert_eq!(
            serde_json::from_str::<Layout>(&serde_json::to_string(&custom).unwrap()).unwrap(),
            custom
        );
        custom.frames[0] = FrameMetric::Mean;
        assert!(!custom.valid());
    }

    #[test]
    fn invalid_layout_duplicate_shortcuts_and_shared_log_are_rejected() {
        let mut s = Settings {
            games: vec![game("one"), game("two")],
            ..Settings::default()
        };
        s.games[0].csv = Some(r"C:\game\fps.csv".into());
        assert!(s.valid());
        s.games[1].csv = Some(r"c:\game\FPS.CSV".into());
        assert!(!s.valid());
        s.games[1].csv = None;
        s.performance_key = s.visibility_key;
        assert!(!s.valid());
        s.performance_key = 0;
        s.default_layout.widgets.push(Widget::Profile);
        assert!(!s.valid());
        s.default_layout.widgets.pop();
        s.default_layout.scale = 0;
        assert!(!s.valid());
    }
}
