//! Explicit per-window recording consent, independent of RGB profiles.
mod controller;
mod edit;
pub mod feed;
pub mod library;
pub mod player;
pub mod protocol;

pub use controller::Controller;
pub use edit::Edit;
use ngine_platform::moments::Window;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub path: PathBuf,
    pub class: String,
    pub enabled: bool,
    pub sound: bool,
    #[serde(default)]
    pub discord: bool,
    #[serde(default = "unity")]
    pub discord_volume: u32,
    pub microphone: Option<String>,
    pub game_volume: u32,
    pub mic_volume: u32,
    pub high: bool,
    pub before: u32,
    pub after: u32,
    pub kill: bool,
    pub death: bool,
    pub assist: bool,
    #[serde(default)]
    pub other: bool,
    pub folder: PathBuf,
}

impl Game {
    /// MP4 audio streams in order. The first is a compatibility mix for
    /// ordinary players. The editor uses only the individual tracks.
    pub fn tracks(&self) -> Vec<Track> {
        let mut tracks = Vec::new();
        if self.sound || self.microphone.is_some() || self.discord {
            tracks.push(Track::Mix);
        }
        if self.sound {
            tracks.push(Track::Game);
        }
        if self.microphone.is_some() {
            tracks.push(Track::Microphone);
        }
        if self.discord {
            tracks.push(Track::Discord);
        }
        tracks
    }

    pub fn from_window(window: &Window) -> Self {
        Self {
            path: window.path.clone(),
            class: window.class.clone(),
            enabled: true,
            sound: false,
            discord: false,
            discord_volume: 100,
            high: false,
            microphone: None,
            game_volume: 100,
            mic_volume: 100,
            before: 30,
            after: 10,
            kill: true,
            death: false,
            assist: false,
            other: false,
            folder: ngine_platform::moments::videos(),
        }
    }

    pub fn name(&self) -> String {
        self.path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    pub fn automatic(&self) -> bool {
        self.enabled && (self.kill || self.death || self.assist || self.other)
    }

    pub fn accepts(&self, kind: Kind) -> bool {
        self.enabled
            && match kind {
                Kind::Kill => self.kill,
                Kind::Death => self.death,
                Kind::Assist => self.assist,
                Kind::Other => self.other,
                Kind::Manual => true,
            }
    }

    pub fn matches(&self, w: &Window) -> bool {
        self.enabled && self.path == w.path && self.class == w.class
    }

    pub fn valid(&self) -> bool {
        self.path.is_absolute()
            && self.path.file_name().is_some()
            && self.game_volume <= 150
            && self.mic_volume <= 150
            && self.discord_volume <= 150
            && self
                .microphone
                .as_ref()
                .is_none_or(|id| !id.is_empty() && id.len() <= 2048 && !id.contains('\0'))
            && self.folder.is_absolute()
            && !self.class.is_empty()
            && self.class.len() <= 1024
            && (5..=60).contains(&self.before)
            && (1..=30).contains(&self.after)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub games: Vec<Game>,
    pub fkey: u8,
    pub limit_gb: u32,
    pub auto_delete: bool,
    #[serde(default)]
    pub notifications: bool,
    #[serde(default)]
    pub overlay: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            games: Vec::new(),
            fkey: 8,
            limit_gb: 10,
            auto_delete: false,
            notifications: false,
            overlay: false,
        }
    }
}

impl Config {
    pub fn valid(&self) -> bool {
        (1..=12).contains(&self.fkey)
            && (1..=1000).contains(&self.limit_gb)
            && self.games.len() <= 64
            && self.games.iter().enumerate().all(|(i, g)| {
                g.valid()
                    && !self.games[..i]
                        .iter()
                        .any(|other| other.path == g.path && other.class == g.class)
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    Off,
    Waiting,
    Starting,
    Buffering,
    Saving,
    Paused,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Failure {
    Playback,
    Export,
    Config,
    Storage,
    Full,
    Audio,
    Video,
    Version,
    Process,
    Window,
    Save,
    Busy,
    Empty,
    Library,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Manual,
    Kill,
    Death,
    Assist,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub at_ms: u64,
    pub kind: Kind,
    pub event_id: u64,
    #[serde(default)]
    pub router_session: u64,
    /// Only extension topics need extra storage. Standard actions are always
    /// resolved through the shared game vocabulary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_topic: Option<String>,
}

impl Marker {
    pub fn topic(&self) -> Option<&str> {
        use crate::game::Trigger;
        match self.kind {
            Kind::Manual => None,
            Kind::Kill => Some(Trigger::KILL),
            Kind::Death => Some(Trigger::DEATH),
            Kind::Assist => Some(Trigger::ASSIST),
            Kind::Other => self.custom_topic.as_deref(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Track {
    Mix,
    Game,
    Microphone,
    Discord,
}

fn unity() -> u32 {
    100
}

// v1 clips were either silent or had one mixed stream. The reader probes
// the actual stream count, so even an older silent MP4 can be opened.
fn legacy_mix() -> Vec<Track> {
    vec![Track::Mix]
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub game: String,
    pub session: u64,
    pub created_ms: u64,
    pub duration_ms: u64,
    pub bytes: u64,
    pub markers: Vec<Marker>,
    pub pinned: bool,
    #[serde(default = "legacy_mix")]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub edited: bool,
    pub movie: PathBuf,
    pub poster: PathBuf,
}

/// H.264 output counters for one recording session. Rates are measured over
/// completed sampling intervals. A static window can reuse its last texture
/// even when the encoder is keeping up at the full target frame rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Performance {
    pub target_fps: u32,
    pub elapsed_ms: u64,
    pub fps_tenths: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub latency_ms: Option<u32>,
    pub encoded: u64,
    pub dropped: u64,
    pub repeated: u64,
    pub pending: u32,
    pub buffer_bytes: u64,
    pub overloaded: bool,
    pub overload_events: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Snapshot {
    pub exporting: Option<String>,
    pub export_percent: u8,
    pub exported: Option<String>,
    pub export_error: Option<Failure>,
    pub config: Config,
    pub clips: std::sync::Arc<Vec<Clip>>,
    pub status: Status,
    /// Window owning this live status. Not persisted in the library.
    pub target: Option<Window>,
    pub game: String,
    pub buffered_ms: u64,
    /// Keep the last reading across focus loss so it is visible in the Hub.
    pub performance: Option<(Game, Performance)>,
    pub hotkey_busy: bool,
    pub mic_muted: bool,
    pub mic_hotkey_busy: bool,
    pub last_saved: Option<String>,
    /// Short tail of confirmed saves, including the original window. Several
    /// clips can finish during a single UI polling interval.
    pub confirmations: std::sync::Arc<std::collections::VecDeque<Confirmation>>,
    pub error: Option<Failure>,
    pub paused: bool,
    pub automatic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    pub clip: String,
    pub window: Window,
    pub session: u64,
    pub at: u64,
}

pub fn data_root() -> std::io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("moments"))
}

pub fn tick_ms() -> u64 {
    // SAFETY: this monotonic clock is shared by the router, hub and recorder.
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}
