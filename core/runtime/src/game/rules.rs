//! User choices apply to the whole game session before its first packet.
//! Groups may render different views, but never elect independent action streams.
use super::{Source, View};
use serde::{Deserialize, Serialize};

/// Only the executable stem is stored with a profile, never a path or a PID.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Title([u8; 128]);

impl Default for Title {
    fn default() -> Self {
        Self([0; 128])
    }
}

impl Title {
    pub fn as_str(&self) -> &str {
        let n = self.0.iter().position(|&b| b == 0).unwrap_or(128);
        std::str::from_utf8(&self.0[..n]).unwrap_or_default()
    }

    pub fn reads_league(&self, source: Source) -> bool {
        self.as_str() == "league of legends" && matches!(source, Source::Ngine | Source::Auto)
    }
    fn parse(name: &str) -> Option<Self> {
        let mut title = Self::default();
        if !name.is_empty() {
            let name = name.trim();
            let name = name
                .len()
                .checked_sub(4)
                .and_then(|i| name.split_at_checked(i))
                .filter(|(_, suffix)| suffix.eq_ignore_ascii_case(".exe"))
                .map_or(name, |(stem, _)| stem);
            if name.is_empty()
                || name.len() > 128
                || name.contains(['/', '\\', ':'])
                || name.chars().any(char::is_control)
            {
                return None;
            }
            title.0[..name.len()].copy_from_slice(name.as_bytes());
            title.0[..name.len()].make_ascii_lowercase();
        }
        Some(title)
    }
}

impl From<&str> for Title {
    fn from(name: &str) -> Self {
        Self::parse(name).unwrap_or_default()
    }
}

impl Serialize for Title {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Title {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Self::parse(&name).ok_or_else(|| serde::de::Error::custom("invalid game title"))
    }
}

pub fn executable(game: &str) -> &str {
    game.strip_prefix('@')
        .and_then(|v| v.split_once('/'))
        .map_or(game, |(_, exe)| exe)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Trigger {
    #[default]
    Any,
    Kill,
    Death,
    Assist,
}

impl Trigger {
    pub const ALL: [Self; 4] = [Self::Any, Self::Kill, Self::Death, Self::Assist];

    pub const KILL: &str = "player.kill";
    pub const DEATH: &str = "player.death";
    pub const ASSIST: &str = "player.assist";

    pub fn topic(topic: &str) -> Self {
        match topic {
            Self::KILL => Self::Kill,
            Self::DEATH => Self::Death,
            Self::ASSIST => Self::Assist,
            _ => Self::Any,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Diagnostics {
    pub selected: String,
    pub games: Vec<String>,
    pub active: u8,
    pub blocked: u8,
    pub primary: Source,
    pub owner: Source,
    pub pictures: u8,
    pub levels: u8,
    pub owners: [Source; 4],
    pub stats: Option<super::EventStats>,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            selected: String::new(),
            games: Vec::new(),
            active: 0,
            blocked: 0,
            primary: Source::Auto,
            owner: Source::Auto,
            pictures: 0,
            levels: 0,
            owners: [Source::Auto; 4],
            stats: None,
        }
    }
}

impl Diagnostics {
    pub fn authority(&self, trigger: Trigger) -> Source {
        self.owners[trigger as usize]
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Rules {
    titles: Vec<(Title, u8)>,
    pins: Vec<(Title, Trigger, Source)>,
    league: bool,
    recording: Option<String>,
}

impl Rules {
    /// Subscribe to actions from this exact process without adding any
    /// sources to the user's RGB profile or changing its output selection.
    pub fn record(&mut self, process: &str) {
        self.recording = Some(process.into());
    }

    pub(super) fn records(&self, process: &str) -> bool {
        self.recording.as_deref() == Some(process)
    }

    /// Studio and the engine must agree on when a listener is needed, even
    /// with no local devices and a game effect assigned only to a group.
    pub fn from_profile(
        profile: &crate::desk::SyncProfile,
        layout: Option<&crate::layout::Layout>,
    ) -> Self {
        let mut rules = Self::default();
        if profile.enabled {
            let groups = layout.into_iter().flat_map(crate::layout::Layout::effects);
            for effect in std::iter::once(profile).chain(groups) {
                if effect.mode == crate::desk::SyncMode::Game {
                    rules.add(
                        effect.game_title,
                        effect.game_view,
                        effect.game_trigger,
                        effect.game_source,
                    );
                }
            }
        }
        rules
    }

    pub fn sources(&self) -> u8 {
        self.titles
            .iter()
            .fold(0, |sources, (_, mask)| sources | mask)
    }

    pub fn add(&mut self, title: Title, view: View, trigger: Trigger, source: Source) {
        if let Some((_, mask)) = self.titles.iter_mut().find(|(t, _)| *t == title) {
            *mask |= source.mask();
        } else {
            self.titles.push((title, source.mask()));
        }
        if view == View::Action && source != Source::Auto {
            self.pins.push((title, trigger, source));
        }
        self.league |= title.reads_league(source);
    }

    pub fn league(&self) -> bool {
        self.league
            || self
                .recording
                .as_deref()
                .is_some_and(|key| Title::from(executable(key)).reads_league(Source::Auto))
    }

    pub(super) fn enabled(&self) -> bool {
        !self.titles.is_empty()
    }

    pub(super) fn accepts(&self, game: &str, source: Source) -> bool {
        self.titles.is_empty()
            || self.titles.iter().any(|(t, mask)| {
                source.mask() & mask != 0
                    && (t.as_str().is_empty() || t.as_str() == executable(game))
            })
    }

    pub(super) fn preference(&self, game: &str, trigger: Trigger) -> Source {
        let name = executable(game);
        self.pins
            .iter()
            .filter(|(t, k, _)| {
                (t.as_str().is_empty() || t.as_str() == name)
                    && (*k == Trigger::Any || *k == trigger)
            })
            .min_by_key(|(t, k, _)| (t.as_str().is_empty(), *k == Trigger::Any))
            .map_or(Source::Auto, |(_, _, s)| *s)
    }
}
