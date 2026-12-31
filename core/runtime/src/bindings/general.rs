//! Hub-wide actions are local. Device imports and the remote API cannot
//! create program launchers or change their arguments.
use super::{Chord, Macro, Playback, Profile, store};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::Path};

#[cfg(windows)]
mod service;
#[cfg(windows)]
pub use service::Service;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct General {
    pub enabled: bool,
    pub macros: Vec<Macro>,
    pub commands: Vec<Command>,
    /// Index zero supplies fallback shortcuts, other profiles override individual chords.
    pub profiles: Vec<Game>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub id: u32,
    pub name: String,
    pub action: CommandAction,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CommandAction {
    Text { text: String, enter: bool },
    Program { path: String, args: String },
}
#[derive(Clone, Debug, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub app: String,
    pub bindings: Vec<Shortcut>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    pub chord: Chord,
    pub target: Target,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Macro(u32),
    Command(u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    Limit,
    Sequence,
    Command,
    Game,
    Shortcut,
    Duplicate,
    Empty,
}

impl Default for General {
    fn default() -> Self {
        Self {
            enabled: false,
            macros: vec![],
            commands: vec![],
            profiles: vec![Game::default()],
        }
    }
}

pub fn key_allowed(k: u16) -> bool {
    super::valid_source(k) && !super::mouse_key(k) && !matches!(k, 0x5b | 0x5c | 0xa0..=0xa5)
}
fn valid_chord(c: Chord) -> bool {
    key_allowed(c.key) && (c.ctrl || c.alt || c.win || (0x70..=0x87).contains(&c.key))
}
fn valid_command(c: &Command) -> bool {
    let line = |s: &str| !s.contains(char::is_control) && s.chars().count() <= 2048;
    c.id != 0
        && super::name_ok(&c.name)
        && match &c.action {
            CommandAction::Text { text, .. } => line(text) && !text.is_empty(),
            CommandAction::Program { path, args } => {
                // A local absolute executable, never a URL, script, command line or search path.
                let bytes = path.as_bytes();
                line(path)
                    && line(args)
                    && bytes.len() > 7
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'\\' | b'/')
                    && path.to_ascii_lowercase().ends_with(".exe")
                    && !path[2..].contains([':', '*', '?', '"', '<', '>', '|'])
            }
        }
}
const MAX_BYTES: usize = 2 * 1024 * 1024;
impl General {
    pub fn label(&self, target: Target) -> Option<&str> {
        match target {
            Target::Macro(id) => self
                .macros
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.name.as_str()),
            Target::Command(id) => self
                .commands
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.name.as_str()),
        }
    }
    pub fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        self.macros
            .iter()
            .map(|m| Target::Macro(m.id))
            .chain(self.commands.iter().map(|m| Target::Command(m.id)))
    }
    pub fn prune(&mut self) {
        let targets: Vec<_> = self.targets().collect();
        for p in &mut self.profiles {
            p.bindings.retain(|b| targets.contains(&b.target));
        }
        if self.profiles.iter().all(|p| p.bindings.is_empty()) {
            self.enabled = false;
        }
    }
    pub fn validate(&self) -> Result<(), Problem> {
        if self.profiles.is_empty()
            || self.profiles.len() > super::MAX_PROFILES
            || self.macros.len() > super::MAX_MACROS
            || self.commands.len() > super::MAX_MACROS
        {
            return Err(Problem::Limit);
        }
        let mut ids = HashSet::new();
        if self
            .macros
            .iter()
            .any(|m| !m.valid() || !ids.insert(m.id) || m.playback != Playback::Once)
        {
            return Err(Problem::Sequence);
        }
        ids.clear();
        if self
            .commands
            .iter()
            .any(|c| !valid_command(c) || !ids.insert(c.id))
        {
            return Err(Problem::Command);
        }
        let mut apps = HashSet::new();
        for (i, p) in self.profiles.iter().enumerate() {
            let name = p.app.to_lowercase();
            if p.app.is_empty() != (i == 0)
                || !apps.insert(name)
                || (Profile {
                    name: "profile".into(),
                    app: p.app.clone(),
                    ..Default::default()
                })
                .validate(false, false)
                .is_err()
            {
                return Err(Problem::Game);
            }
            if p.bindings.len() > super::MAX_BINDINGS {
                return Err(Problem::Limit);
            }
            let mut used = HashSet::new();
            for binding in &p.bindings {
                if !valid_chord(binding.chord) || self.label(binding.target).is_none() {
                    return Err(Problem::Shortcut);
                }
                if !used.insert(binding.chord) {
                    return Err(Problem::Duplicate);
                }
            }
        }
        if self.enabled && self.profiles.iter().all(|p| p.bindings.is_empty()) {
            return Err(Problem::Empty);
        }
        Ok(())
    }
    fn game(&self, exe: &str) -> Option<&Game> {
        let name = exe.to_lowercase();
        self.profiles
            .iter()
            .skip(1)
            .find(|p| p.app.to_lowercase() == name)
    }

    pub fn active(&self, exe: &str) -> Vec<Shortcut> {
        if !self.enabled {
            return vec![];
        }
        let mut merged = self.profiles[0].bindings.clone();
        if let Some(game) = self.game(exe) {
            for b in &game.bindings {
                if let Some(other) = merged.iter_mut().find(|other| other.chord == b.chord) {
                    *other = *b
                } else {
                    merged.push(*b)
                }
            }
        }
        merged
    }
    fn read(path: &Path) -> io::Result<Self> {
        let value: Self = match store::read(path, MAX_BYTES) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        value.validate().map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(value)
    }
    pub fn load() -> io::Result<Self> {
        Self::read(&store::folder()?.join("general.json"))
    }
    pub fn save(&self, old: &Self) -> io::Result<()> {
        self.write(&store::folder()?.join("general.json"), old)
    }
    fn write(&self, path: &Path, old: &Self) -> io::Result<()> {
        self.validate().map_err(|_| io::ErrorKind::InvalidData)?;
        std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        lock.try_lock()?;
        if &Self::read(path)? != old {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        store::write(path, self, MAX_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::{PAUSE_KEY, Step};

    fn shortcut(key: u16, target: Target) -> Shortcut {
        Shortcut {
            chord: Chord {
                key,
                alt: true,
                ..Default::default()
            },
            target,
        }
    }

    fn sample() -> General {
        General {
            enabled: true,
            macros: vec![Macro {
                id: 1,
                name: "Series".into(),
                playback: Playback::Once,
                steps: vec![
                    Step::Tap(0x41),
                    Step::Delay(25),
                    Step::Tap(1),
                    Step::Tap(0x42),
                ],
            }],
            commands: vec![
                Command {
                    id: 1,
                    name: "Message".into(),
                    action: CommandAction::Text {
                        text: "Cześć 🎮".into(),
                        enter: true,
                    },
                },
                Command {
                    id: 2,
                    name: "Player".into(),
                    action: CommandAction::Program {
                        path: r"C:\My Tools\player.EXE".into(),
                        args: r#"--open "two words""#.into(),
                    },
                },
            ],
            profiles: vec![
                Game {
                    app: String::new(),
                    bindings: vec![
                        shortcut(0x33, Target::Macro(1)),
                        shortcut(0x34, Target::Command(2)),
                    ],
                },
                Game {
                    app: "Game.exe".into(),
                    bindings: vec![
                        shortcut(0x33, Target::Command(1)),
                        shortcut(0x35, Target::Macro(1)),
                    ],
                },
            ],
        }
    }

    #[test]
    fn game_overrides_only_matching_chords_and_falls_back_on_exit() {
        let mut config = sample();
        assert_eq!(config.validate(), Ok(()));
        assert_eq!(
            config.active("GaME.EXE"),
            vec![
                shortcut(0x33, Target::Command(1)),
                shortcut(0x34, Target::Command(2)),
                shortcut(0x35, Target::Macro(1))
            ]
        );
        assert_eq!(config.active("other.exe"), config.profiles[0].bindings);
        assert_eq!(config.active(""), config.profiles[0].bindings);
        config.enabled = false;
        assert!(config.active("Game.exe").is_empty());
    }
    #[test]
    fn pruning_does_not_reassign_removed_actions_when_ids_are_reused() {
        let mut config = sample();
        config.macros.clear();
        config.prune();
        config.macros = sample().macros;
        assert_eq!(config.active(""), [shortcut(0x34, Target::Command(2))]);
        assert_eq!(config.active("game.exe").len(), 2);
        config.commands.clear();
        config.prune();
        assert!(!config.enabled);
        assert!(config.profiles.iter().all(|p| p.bindings.is_empty()));
        assert_eq!(config.validate(), Ok(()));
    }
    #[test]
    fn reject_invalid_actions_profiles_and_duplicate_hotkeys() {
        let mut config = sample();
        let dup = config.profiles[0].bindings[0];
        config.profiles[0].bindings.push(dup);
        assert_eq!(config.validate(), Err(Problem::Duplicate));
        config.profiles[0].bindings.pop();
        config.profiles.push(Game {
            app: "game.EXE".into(),
            ..Default::default()
        });
        assert_eq!(config.validate(), Err(Problem::Game));
        config.profiles.pop();
        config.macros[0].steps.clear();
        assert_eq!(config.validate(), Err(Problem::Sequence));
        config.macros.clear();
        assert_eq!(config.validate(), Err(Problem::Shortcut));
        config.prune();
        config.commands[0].action = CommandAction::Text {
            text: "one\ntwo".into(),
            enter: false,
        };
        assert_eq!(config.validate(), Err(Problem::Command));
        for path in [
            "cmd.exe",
            r"\\server\app.exe",
            r"C:\tool.cmd",
            r"C:\tool.exe:stream.exe",
            r"C:\app.exe /k other.exe | bad.exe",
        ] {
            config.commands[0].action = CommandAction::Program {
                path: path.into(),
                args: String::new(),
            };
            assert_eq!(config.validate(), Err(Problem::Command));
        }
    }
    #[test]
    fn do_not_register_typing_mouse_buttons_modifiers_or_stop_key() {
        let mut config = sample();
        for key in [0x41, 0x33, 0x20, 0x1b, 0x09] {
            config.profiles[0].bindings[0].chord = Chord {
                key,
                shift: true,
                ..Default::default()
            };
            assert_eq!(config.validate(), Err(Problem::Shortcut));
        }
        for key in [1, 2, 4, 0xa0, 0x5b, PAUSE_KEY] {
            config.profiles[0].bindings[0] = shortcut(key, Target::Macro(1));
            assert_eq!(config.validate(), Err(Problem::Shortcut));
        }
        config.profiles[0].bindings[0].chord = Chord {
            key: 0x70,
            ..Default::default()
        };
        assert_eq!(config.validate(), Ok(()));
    }
    #[test]
    fn round_trip_rejects_stale_saves_and_preserves_a_broken_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("general.json");
        let blank = General::read(&path).unwrap();
        let config = sample();
        config.write(&path, &blank).unwrap();
        assert_eq!(General::read(&path).unwrap(), config);
        assert_eq!(
            blank.write(&path, &blank).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        std::fs::write(&path, "{").unwrap();
        assert!(config.write(&path, &config).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
    }
}
