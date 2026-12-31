//! Private, same-session editor for a running audio engine. No generic config,
//! paths, launch operations, hardware access, sample capture or SDK forwarding.
//! Mutations execute on the engine queue, against the snapshot read by the Hub.
use super::{
    Cable, Channels, ChatMixSource, Denoiser, Device, Equalizer, Lane, Mic, Use, program_key,
};
use crate::{equalizer::BandKind, mobile::model::token, sdk_pipe};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io,
    sync::mpsc::{SyncSender, sync_channel},
    time::{Duration, Instant},
};

const PATH: &str = r"\\.\pipe\nginehub-audio-editor-v1";
const LIMIT: usize = 96 * 1024;
const TIMEOUT: Duration = Duration::from_millis(750);

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub version: String,
    pub apps_version: String,
    pub source: ChatMixSource,
    pub outputs: Vec<(String, String)>,
    pub output: Option<String>,
    pub inputs: Vec<(String, String)>,
    pub input: Option<String>,
    pub cables: Vec<(String, String)>,
    pub routes: [Option<String>; 3],
    pub take_defaults: bool,
    pub mic_default: bool,
    pub mic_muted: bool,
    pub follow_default: bool,
    pub duck: bool,
    pub duck_level: u8,
    pub floor: u8,
    pub volume: [u8; 2],
    pub muted: [bool; 2],
    pub clean: Option<bool>,
    pub denoiser: Denoiser,
    pub nvidia: bool,
    pub strength: u8,
    pub high_pass: bool,
    pub gate: bool,
    pub threshold: i8,
    pub stabilize: bool,
    pub amount: u8,
    pub monitor: u8,
    pub app_volumes: Vec<u8>,
    pub builtins: usize,
    pub eq: [Equalizer; 3],
    pub presets: Vec<String>,
    pub apps: Vec<(String, Route)>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Route {
    Game,
    Chat,
    Direct,
}

#[derive(Serialize, Deserialize)]
pub enum Edit {
    Source(ChatMixSource),
    Output(usize),
    Input(Option<usize>),
    Cable(Use, Option<usize>),
    Defaults(bool),
    MicDefault(bool),
    MicMuted(bool),
    FollowDefault,
    Duck(bool),
    DuckLevel(u8),
    Floor(u8),
    Volume(usize, u8),
    Mute(usize, bool),
    Clean(bool),
    Denoiser(Denoiser),
    Strength(u8),
    HighPass(bool),
    Gate(bool),
    Threshold(i8),
    Stabilize(bool),
    Amount(u8),
    Preset(usize, usize),
    Enable(usize, bool),
    Gain(usize, i8),
    Band(usize, usize, i8),
    Assign(usize, Route),
    AppVolume(usize, u8),
    Monitor(u8),
    BandEnabled(usize, usize, bool),
    Frequency(usize, usize, u16),
    Width(usize, usize, u16),
    Shape(usize, usize, BandKind),
    Name(usize, String),
    SavePreset(usize),
    DeletePreset(usize),
    Reset(usize),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Operation {
    Read,
    Apply {
        expected: String,
        edits: Vec<Edit>,
    },
    PreviewEq {
        expected: String,
        edits: Vec<Edit>,
        channel: usize,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    apps: bool,
    operation: Operation,
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    State(Box<Snapshot>),
    PreviewEq(Box<Equalizer>),
    Applied,
    Conflict,
    Unavailable,
    Invalid,
}

pub fn read(apps: bool) -> Option<Box<Snapshot>> {
    let command = Command {
        apps,
        operation: Operation::Read,
    };
    match sdk_pipe::exchange(PATH, &command, LIMIT).ok()? {
        Reply::State(s) => Some(s),
        _ => None,
    }
}

pub fn apply(apps: bool, expected: String, edits: Vec<Edit>) -> io::Result<Reply> {
    let command = Command {
        apps,
        operation: Operation::Apply { expected, edits },
    };
    sdk_pipe::exchange(PATH, &command, LIMIT)
}

/// Run exactly the same validation, including preset resolution and band
/// order, against copies. Nothing reaches the mixer or the config file.
pub fn preview_eq(channel: usize, expected: String, edits: Vec<Edit>) -> io::Result<Reply> {
    let command = Command {
        apps: false,
        operation: Operation::PreviewEq {
            expected,
            edits,
            channel,
        },
    };
    sdk_pipe::exchange(PATH, &command, LIMIT)
}

pub struct Query {
    command: Command,
    deadline: Instant,
    reply: SyncSender<Reply>,
}

/// Keep the returned guard alive on the engine's thread.
pub fn listen(send: impl Fn(Query) -> bool + Send + 'static) -> io::Result<impl Drop> {
    listen_at(PATH.into(), send)
}

fn listen_at(path: String, send: impl Fn(Query) -> bool + Send + 'static) -> io::Result<impl Drop> {
    sdk_pipe::Background::start(
        path,
        LIMIT,
        move |bytes| {
            let Ok(command) = serde_json::from_slice(bytes) else {
                return Reply::Invalid;
            };
            let (reply, rx) = sync_channel(1);
            let query = Query {
                command,
                deadline: Instant::now() + TIMEOUT,
                reply,
            };
            if send(query) {
                rx.recv_timeout(TIMEOUT).unwrap_or(Reply::Unavailable)
            } else {
                Reply::Unavailable
            }
        },
        Reply::Invalid,
    )
}

/// Live inputs are supplied by the audio provider alone. Presets and
/// application names are selected by validated indices into this snapshot.
pub struct Editor<'a> {
    pub channels: &'a mut Channels,
    pub mic: &'a mut Mic,
    pub presets: &'a [Equalizer],
    pub custom: &'a mut Vec<Equalizer>,
    pub programs: &'a [String],
    pub outputs: &'a [Device],
    pub inputs: &'a [Device],
    pub cables: &'a [Cable],
}

impl Query {
    pub fn execute(self, editor: Option<Editor<'_>>) -> bool {
        let reply = match editor {
            Some(mut e) if Instant::now() < self.deadline => e.execute(self.command, self.deadline),
            _ => Reply::Unavailable,
        };
        let applied = matches!(reply, Reply::Applied);
        let _ = self.reply.try_send(reply);
        applied
    }
}

fn percent(v: f32) -> u8 {
    (v.clamp(0., 1.) * 100.).round() as u8
}

pub fn adjustable(kind: BandKind) -> bool {
    matches!(
        kind,
        BandKind::LowShelf | BandKind::HighShelf | BandKind::Peak
    )
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control)
}

impl Editor<'_> {
    fn destinations(&self) -> impl Iterator<Item = &Device> {
        let busy = [
            &self.channels.game.device,
            &self.channels.chat.device,
            &self.mic.output,
        ];
        self.outputs.iter().filter(move |o| {
            !o.is_virtual && !o.id.is_empty() && !busy.iter().any(|d| d.as_ref() == Some(&o.id))
        })
    }

    fn microphones(&self) -> impl Iterator<Item = &Device> {
        self.inputs
            .iter()
            .filter(|d| !d.is_virtual && !d.id.is_empty())
    }
    fn wired(&self) -> impl Iterator<Item = &Device> {
        self.cables
            .iter()
            .filter(|c| c.exit.is_some())
            .map(|c| &c.entrance)
            .filter(|d| {
                !d.id.is_empty() && d.is_virtual && self.channels.output.as_ref() != Some(&d.id)
            })
    }
    pub fn snapshot(&self, include_apps: bool) -> Snapshot {
        let c = &self.channels;
        let m = &self.mic;
        let apps = if include_apps {
            self.programs
                .iter()
                .chain(&c.game_apps)
                .chain(&c.chat_apps)
                .chain(&c.bypass_apps)
                .map(|s| program_key(s))
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 150
                        && !s.contains(['\\', '/', ':'])
                        && !s.chars().any(char::is_control)
                })
                .take(128)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|name| {
                    let route = match c.lane(&name) {
                        Some(Lane::Game) => Route::Game,
                        Some(Lane::Chat) => Route::Chat,
                        None => Route::Direct,
                    };
                    (name, route)
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut s = Snapshot {
            version: String::new(),
            apps_version: String::new(),
            source: c.mix_source,
            outputs: self
                .destinations()
                .take(64)
                .map(|d| (token(&d.id), d.name.clone()))
                .collect(),
            output: c.output.as_deref().map(token),
            inputs: self
                .microphones()
                .take(64)
                .map(|d| (token(&d.id), d.name.clone()))
                .collect(),
            input: m.input.as_deref().map(token),
            cables: self
                .wired()
                .take(64)
                .map(|d| (token(&d.id), d.name.clone()))
                .collect(),
            routes: [&c.game.device, &c.chat.device, &m.output].map(|id| id.as_deref().map(token)),
            take_defaults: c.take_defaults,
            mic_default: m.take_default,
            mic_muted: m.muted,
            follow_default: c.follow_default,
            duck: c.duck,
            duck_level: percent(c.duck_level),
            floor: percent(c.dial_floor),
            volume: [percent(c.game.volume), percent(c.chat.volume)],
            muted: [c.game.muted, c.chat.muted],
            clean: c.chat.device.as_ref().map(|_| c.chat.clean),
            denoiser: m.denoiser,
            nvidia: m.nvidia_path.is_some(),
            strength: percent(m.strength),
            high_pass: m.high_pass,
            gate: m.gate,
            threshold: m.gate_db.round() as i8,
            stabilize: m.stabilizer,
            amount: percent(m.stabilizer_amount),
            monitor: percent(m.monitor),
            builtins: self.presets.len(),
            app_volumes: Vec::new(),
            eq: [c.game.eq.clone(), c.chat.eq.clone(), m.eq.clone()],
            presets: self
                .presets
                .iter()
                .chain(self.custom.iter().take(128))
                .map(|p| p.name.chars().take(80).collect())
                .collect(),
            apps: Vec::new(),
        };
        // Include the route and full presets even if the labels have not changed.
        s.version = token(
            &serde_json::to_string(&(
                &s,
                &c.output,
                &c.game.device,
                &c.chat.device,
                &m.input,
                &m.output,
                self.presets,
                &self.custom,
            ))
            .expect("static audio configuration"),
        );
        s.app_volumes = apps
            .iter()
            .map(|(name, _)| percent(c.volumes.get(name).copied().unwrap_or(1.)))
            .collect();
        s.apps_version = token(
            &serde_json::to_string(&(&s.version, &apps, &s.app_volumes)).expect("audio routes"),
        );
        s.apps = apps;
        s
    }

    /// Edit an in-memory mixer through the same engine path as IPC. The local
    /// caller owns the supplied settings, no session or endpoint is opened.
    pub fn edit_mixer(
        &mut self,
        expected: String,
        edits: Vec<Edit>,
        preview_eq: Option<usize>,
    ) -> Reply {
        let operation = match preview_eq {
            Some(channel) => Operation::PreviewEq {
                expected,
                edits,
                channel,
            },
            None => Operation::Apply { expected, edits },
        };
        self.execute(
            Command {
                apps: false,
                operation,
            },
            Instant::now() + TIMEOUT,
        )
    }

    fn execute(&mut self, command: Command, deadline: Instant) -> Reply {
        let current = self.snapshot(command.apps);
        let (expected, edits, preview) = match command.operation {
            Operation::Read => return Reply::State(Box::new(current)),
            Operation::Apply { expected, edits } => (expected, edits, None),
            Operation::PreviewEq {
                expected,
                edits,
                channel,
            } => (expected, edits, Some(channel)),
        };
        let version = if command.apps {
            &current.apps_version
        } else {
            &current.version
        };
        if *version != expected {
            return Reply::Conflict;
        }
        if edits.is_empty() || edits.len() > 128 {
            return Reply::Invalid;
        }
        let mut c = self.channels.clone();
        let mut m = self.mic.clone();
        let mut custom = self.custom.clone();
        let mut assigned = BTreeSet::new();
        let scalar = |v: u8| f32::from(v) / 100.;
        for edit in edits {
            let eq = [&mut c.game.eq, &mut c.chat.eq, &mut m.eq];
            match edit {
                Edit::Source(v) => c.mix_source = v,
                Edit::Output(i) if i < current.outputs.len() => {
                    let mut devices = self
                        .destinations()
                        .filter(|d| token(&d.id) == current.outputs[i].0);
                    let Some(output) = devices.next() else {
                        return Reply::Conflict;
                    };
                    if devices.next().is_some() {
                        return Reply::Conflict;
                    }
                    c.output = Some(output.id.clone());
                    c.follow_default = false;
                }
                Edit::Input(None) => m.input = None,
                Edit::Input(Some(i)) if i < current.inputs.len() => {
                    let mut matching = self
                        .microphones()
                        .filter(|d| token(&d.id) == current.inputs[i].0);
                    let Some(device) = matching.next() else {
                        return Reply::Conflict;
                    };
                    if matching.next().is_some() {
                        return Reply::Conflict;
                    }
                    m.input = Some(device.id.clone());
                }
                Edit::Cable(role, Some(i)) if role != Use::Free && i < current.cables.len() => {
                    let mut matching = self.wired().filter(|d| token(&d.id) == current.cables[i].0);
                    let Some(device) = matching.next() else {
                        return Reply::Conflict;
                    };
                    if matching.next().is_some() {
                        return Reply::Conflict;
                    }
                    if !assigned.insert(i) {
                        return Reply::Invalid;
                    }
                    super::assign_cable(&mut c, &mut m, &device.id, role);
                }
                Edit::Cable(role, None) => match role {
                    Use::Game => c.game.device = None,
                    Use::Chat => c.chat.device = None,
                    Use::Mic => m.output = None,
                    Use::Free => return Reply::Invalid,
                },
                Edit::MicMuted(v) => m.muted = v,
                Edit::Defaults(v) if !v || c.game.device.is_some() || c.chat.device.is_some() => {
                    c.take_defaults = v;
                    if v {
                        c.follow_default = false;
                    }
                }
                Edit::MicDefault(v)
                    if !v || self.wired().any(|d| m.output.as_ref() == Some(&d.id)) =>
                {
                    m.take_default = v
                }
                Edit::FollowDefault => {
                    c.follow_default = true;
                    c.take_defaults = false;
                }
                Edit::Duck(v) => c.duck = v,
                Edit::DuckLevel(v) if v <= 100 => c.duck_level = scalar(v),
                Edit::Floor(v) if v <= 90 => c.dial_floor = scalar(v),
                Edit::Volume(0, v) if v <= 100 => c.game.volume = scalar(v),
                Edit::Volume(1, v) if v <= 100 => c.chat.volume = scalar(v),
                Edit::Mute(0, v) => c.game.muted = v,
                Edit::Mute(1, v) => c.chat.muted = v,
                Edit::Clean(v) if c.chat.device.is_some() => c.chat.clean = v,
                Edit::Denoiser(v) if v != Denoiser::Nvidia || current.nvidia => m.denoiser = v,
                Edit::Strength(v) if v <= 100 => m.strength = scalar(v),
                Edit::HighPass(v) => m.high_pass = v,
                Edit::Gate(v) => m.gate = v,
                Edit::Threshold(v) if (-80..=0).contains(&v) => m.gate_db = f32::from(v),
                Edit::Stabilize(v) => m.stabilizer = v,
                Edit::Amount(v) if v <= 100 => m.stabilizer_amount = scalar(v),
                Edit::Preset(i, p) if i < eq.len() && p < current.presets.len() => {
                    let Some(v) = self.presets.iter().chain(self.custom.iter()).nth(p) else {
                        return Reply::Invalid;
                    };
                    *eq[i] = v.clone()
                }
                Edit::AppVolume(index, v) if v <= 100 && index < current.apps.len() => {
                    let (name, route) = &current.apps[index];
                    if matches!(route, Route::Direct) {
                        return Reply::Invalid;
                    }
                    if v == 100 {
                        c.volumes.remove(name);
                    } else {
                        c.volumes.insert(name.clone(), scalar(v));
                    }
                }
                Edit::Monitor(v) if v <= 100 => m.monitor = if v < 2 { 0. } else { scalar(v) },
                Edit::Name(i, name) if i < eq.len() && valid_name(&name) => {
                    eq[i].name = name.trim().to_owned()
                }
                Edit::Reset(i) if i < eq.len() => *eq[i] = Equalizer::default(),
                Edit::SavePreset(i) if i < eq.len() && valid_name(&eq[i].name) => {
                    if let Some(old) = custom.iter_mut().find(|p| p.name == eq[i].name) {
                        *old = eq[i].clone();
                    } else if custom.len() < 128 {
                        custom.push(eq[i].clone());
                    } else {
                        return Reply::Invalid;
                    }
                }
                Edit::DeletePreset(i) if i < eq.len() => {
                    let Some(index) = custom.iter().position(|p| p.name == eq[i].name) else {
                        return Reply::Invalid;
                    };
                    custom.remove(index);
                }
                Edit::BandEnabled(i, b, on) if i < eq.len() && b < crate::equalizer::BANDS => {
                    eq[i].bands[b].on = on
                }
                Edit::Shape(i, b, kind) if i < eq.len() && b < crate::equalizer::BANDS => {
                    eq[i].bands[b].kind = kind
                }
                Edit::Frequency(i, b, hz)
                    if i < eq.len()
                        && b < crate::equalizer::BANDS
                        && (20..=20000).contains(&hz) =>
                {
                    eq[i].bands[b].freq = f32::from(hz)
                }
                Edit::Width(i, b, q)
                    if i < eq.len() && b < crate::equalizer::BANDS && (20..=1000).contains(&q) =>
                {
                    eq[i].bands[b].q = f32::from(q) / 100.
                }
                Edit::Enable(i, v) if i < eq.len() => eq[i].on = v,
                Edit::Gain(i, v) if i < eq.len() && (-24..=24).contains(&v) => {
                    eq[i].gain = f32::from(v)
                }
                Edit::Band(i, b, v) if i < eq.len() && (-18..=18).contains(&v) => {
                    let Some(band) = eq[i].bands.get_mut(b) else {
                        return Reply::Invalid;
                    };
                    if !adjustable(band.kind) {
                        return Reply::Invalid;
                    }
                    band.gain = f32::from(v);
                }
                Edit::Assign(index, route) if index < current.apps.len() => c.assign(
                    &current.apps[index].0,
                    match route {
                        Route::Game => Some(Lane::Game),
                        Route::Chat => Some(Lane::Chat),
                        Route::Direct => None,
                    },
                ),
                _ => return Reply::Invalid,
            }
        }
        if Instant::now() >= deadline {
            return Reply::Unavailable;
        }
        if let Some(channel) = preview {
            return match channel {
                0 => Reply::PreviewEq(Box::new(c.game.eq)),
                1 => Reply::PreviewEq(Box::new(c.chat.eq)),
                2 => Reply::PreviewEq(Box::new(m.eq)),
                _ => Reply::Invalid,
            };
        }
        if (self.channels.game.device.is_some() || self.channels.chat.device.is_some())
            && c.game.device.is_none()
            && c.chat.device.is_none()
        {
            c.take_defaults = false;
        }
        if self.mic.output.is_some() && m.output.is_none() {
            m.take_default = false;
        }
        *self.channels = c;
        *self.mic = m;
        *self.custom = custom;
        Reply::Applied
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_editor_protocol_commits_only_valid_current_edits() {
        let path = format!("{PATH}-test-{}", std::process::id());
        let (tx, rx) = sync_channel(1);
        let _guard = listen_at(path.clone(), move |query| tx.send(query).is_ok()).unwrap();
        let engine = std::thread::spawn(move || {
            let mut channels = Channels::default();
            let mut mic = Mic::default();
            for _ in 0..3 {
                let query = rx.recv_timeout(Duration::from_secs(3)).unwrap();
                query.execute(Some(Editor {
                    channels: &mut channels,
                    mic: &mut mic,
                    presets: &[],
                    custom: &mut vec![],
                    programs: &[],
                    outputs: &[],
                    inputs: &[],
                    cables: &[],
                }));
            }
            channels.game.volume
        });
        let send = |operation| {
            sdk_pipe::exchange::<Reply>(
                &path,
                &Command {
                    apps: false,
                    operation,
                },
                LIMIT,
            )
            .unwrap()
        };
        let Reply::State(s) = send(Operation::Read) else {
            panic!("missing state")
        };
        assert!(s.apps.is_empty());
        let volume = |n| Operation::Apply {
            expected: s.version.clone(),
            edits: vec![Edit::Volume(0, n)],
        };
        assert!(matches!(send(volume(50)), Reply::Applied));
        assert!(matches!(send(volume(100)), Reply::Conflict));
        assert_eq!(engine.join().unwrap(), 0.5);
    }

    fn edit(editor: &mut Editor<'_>, expected: String, apps: bool, edits: Vec<Edit>) -> Reply {
        editor.execute(
            Command {
                apps,
                operation: Operation::Apply { expected, edits },
            },
            Instant::now() + TIMEOUT,
        )
    }

    #[test]
    fn no_partial_update_or_unlisted_names_and_no_stale_assignment() {
        let mut channels = Channels::default();
        let mut mic = Mic::default();
        let programs = vec!["player.exe".to_owned(), "C:\\bad\\directory".to_owned()];
        let mut editor = Editor {
            channels: &mut channels,
            mic: &mut mic,
            presets: &[],
            custom: &mut vec![],
            programs: &programs,
            outputs: &[],
            inputs: &[],
            cables: &[],
        };
        let visible = editor.snapshot(true);
        assert!(visible.apps.iter().all(|(name, _)| !name.contains("bad")));
        let i = visible
            .apps
            .iter()
            .position(|(name, _)| name == "player")
            .unwrap();
        let hidden = editor.snapshot(false);
        assert!(hidden.apps.is_empty());
        assert!(matches!(
            edit(
                &mut editor,
                hidden.version,
                false,
                vec![Edit::Mute(0, true), Edit::Assign(i, Route::Chat)]
            ),
            Reply::Invalid
        ));
        assert!(!editor.channels.game.muted);
        assert!(matches!(
            edit(
                &mut editor,
                visible.apps_version.clone(),
                true,
                vec![Edit::Assign(i, Route::Chat)]
            ),
            Reply::Applied
        ));
        assert_eq!(editor.channels.lane("player.exe"), Some(Lane::Chat));
        assert!(matches!(
            edit(
                &mut editor,
                visible.apps_version,
                true,
                vec![Edit::Assign(i, Route::Direct)]
            ),
            Reply::Conflict
        ));
    }

    #[test]
    fn output_is_selected_by_identity_even_with_identical_names() {
        let output = |id: &str| Device {
            id: id.into(),
            name: "USB".into(),
            is_virtual: false,
            driver_effects: false,
        };
        let devices = [
            output("a"),
            output("b"),
            output("busy"),
            Device {
                is_virtual: true,
                ..output("cable")
            },
        ];
        let mut channels = Channels::default();
        channels.chat.device = Some("busy".to_owned());
        let mut mic = Mic::default();
        let mut e = Editor {
            channels: &mut channels,
            mic: &mut mic,
            presets: &[],
            custom: &mut vec![],
            programs: &[],
            outputs: &devices,
            inputs: &[],
            cables: &[],
        };
        let before = e.snapshot(false);
        assert_eq!(before.outputs.len(), 2);
        assert_ne!(before.outputs[0].0, before.outputs[1].0);
        assert!(matches!(
            edit(&mut e, before.version.clone(), false, vec![Edit::Output(2)]),
            Reply::Invalid
        ));
        e.outputs = &devices[1..];
        assert!(matches!(
            edit(&mut e, before.version, false, vec![Edit::Output(0)]),
            Reply::Conflict
        ));
        let v = e.snapshot(false).version;
        assert!(matches!(
            edit(&mut e, v, false, vec![Edit::Output(0)]),
            Reply::Applied
        ));
        assert_eq!(e.channels.output.as_deref(), Some("b"));
    }

    #[test]
    fn eq_preview_resolves_presets_and_does_not_commit_drafts() {
        let mut channels = Channels::default();
        let mut mic = Mic::default();
        let mut editor = Editor {
            channels: &mut channels,
            mic: &mut mic,
            presets: &[Equalizer {
                gain: -3.,
                ..Default::default()
            }],
            custom: &mut vec![],
            programs: &[],
            outputs: &[],
            inputs: &[],
            cables: &[],
        };
        let before = editor.snapshot(false);
        let mut preview = |expected: String, hz| {
            editor.execute(
                Command {
                    apps: false,
                    operation: Operation::PreviewEq {
                        expected,
                        channel: 2,
                        edits: vec![
                            Edit::Preset(2, 0),
                            Edit::Band(2, 1, -8),
                            Edit::Frequency(2, 1, hz),
                        ],
                    },
                },
                Instant::now() + TIMEOUT,
            )
        };
        assert!(matches!(preview("stale".into(), 800), Reply::Conflict));
        assert!(matches!(
            preview(before.version.clone(), 20_001),
            Reply::Invalid
        ));
        let Reply::PreviewEq(eq) = preview(before.version.clone(), 800) else {
            panic!()
        };
        assert_eq!(
            (eq.gain, eq.bands[1].gain, eq.bands[1].freq),
            (-3., -8., 800.)
        );
        assert_eq!(editor.snapshot(false).version, before.version);
    }

    #[test]
    fn engine_rechecks_limits_and_preset_identity() {
        let mut channels = Channels::default();
        let mut mic = Mic::default();
        let presets = vec![Equalizer {
            name: "A".into(),
            gain: -2.,
            ..Default::default()
        }];
        let mut editor = Editor {
            channels: &mut channels,
            mic: &mut mic,
            presets: &presets,
            custom: &mut vec![],
            programs: &[],
            outputs: &[],
            inputs: &[],
            cables: &[],
        };
        let before = editor.snapshot(false).version;
        for invalid in [
            Edit::Band(0, 10, 0),
            Edit::Band(0, 0, 19),
            Edit::Gain(1, -25),
            Edit::Threshold(-81),
            Edit::Preset(0, 1),
            Edit::Volume(1, 101),
            Edit::Denoiser(Denoiser::Nvidia),
        ] {
            assert!(matches!(
                edit(&mut editor, before.clone(), false, vec![invalid]),
                Reply::Invalid
            ));
        }
        assert!(matches!(
            edit(
                &mut editor,
                before,
                false,
                vec![
                    Edit::Preset(0, 0),
                    Edit::Threshold(-55),
                    Edit::Denoiser(Denoiser::Off),
                    Edit::Band(2, 2, 2),
                    Edit::Source(ChatMixSource::Slider)
                ]
            ),
            Reply::Applied
        ));
        assert_eq!(editor.channels.game.eq, presets[0]);
        assert_eq!(editor.channels.mix_source, ChatMixSource::Slider);
        assert_eq!(editor.mic.gate_db, -55.);
        assert_eq!(editor.mic.eq.bands[2].gain, 2.);
        assert_eq!(editor.mic.denoiser, Denoiser::Off);
    }

    #[test]
    fn edits_and_custom_presets_commit_together_and_never_change_builtins() {
        let mut channels = Channels::default();
        let mut mic = Mic::default();
        let presets = [Equalizer::default()];
        let mut editor = Editor {
            channels: &mut channels,
            mic: &mut mic,
            presets: &presets,
            custom: &mut vec![],
            programs: &[],
            outputs: &[],
            inputs: &[],
            cables: &[],
        };
        let version = editor.snapshot(false).version;
        assert!(matches!(
            edit(
                &mut editor,
                version.clone(),
                false,
                vec![Edit::DeletePreset(0)]
            ),
            Reply::Invalid
        ));
        assert!(matches!(
            edit(
                &mut editor,
                version.clone(),
                false,
                vec![
                    Edit::Name(0, "Test".into()),
                    Edit::SavePreset(0),
                    Edit::Width(0, 0, 1001)
                ]
            ),
            Reply::Invalid
        ));
        assert!(editor.custom.is_empty());
        assert!(matches!(
            edit(
                &mut editor,
                version,
                false,
                vec![
                    Edit::Name(0, "Test".into()),
                    Edit::Width(0, 0, 42),
                    Edit::Frequency(0, 0, 222),
                    Edit::BandEnabled(0, 1, false),
                    Edit::Shape(0, 1, BandKind::LowPass),
                    Edit::SavePreset(0)
                ]
            ),
            Reply::Applied
        ));
        assert_eq!(editor.custom[0].bands[0].freq, 222.);
        assert_eq!(editor.custom[0].bands[0].q, 0.42);
        assert!(!editor.custom[0].bands[1].on);
        let version = editor.snapshot(false).version;
        assert!(matches!(
            edit(&mut editor, version, false, vec![Edit::DeletePreset(0)]),
            Reply::Applied
        ));
        assert!(editor.custom.is_empty());
        assert_eq!(presets[0], Equalizer::default());
    }

    #[test]
    fn routes_only_allow_physical_inputs_and_one_job_per_known_cable() {
        let device = |id: &str, virtual_device| Device {
            id: id.to_owned(),
            name: id.to_owned(),
            is_virtual: virtual_device,
            driver_effects: false,
        };
        let inputs = [
            device("private hardware id", false),
            device("loopback", true),
        ];
        let cables = [Cable {
            entrance: device("virtual input", true),
            exit: Some(device("loopback", true)),
        }];
        let mut editor = Editor {
            channels: &mut Channels::default(),
            mic: &mut Mic::default(),
            presets: &[],
            custom: &mut vec![],
            programs: &[],
            outputs: &[],
            inputs: &inputs,
            cables: &cables,
        };
        let state = editor.snapshot(false);
        assert_eq!(state.inputs.len(), 1);
        assert_ne!(state.inputs[0].0, inputs[0].id);
        assert!(matches!(
            edit(
                &mut editor,
                state.version.clone(),
                false,
                vec![Edit::Input(Some(1))]
            ),
            Reply::Invalid
        ));
        assert!(matches!(
            edit(
                &mut editor,
                state.version.clone(),
                false,
                vec![
                    Edit::Cable(Use::Mic, Some(0)),
                    Edit::Cable(Use::Chat, Some(0))
                ]
            ),
            Reply::Invalid
        ));
        assert_eq!(editor.mic.output, None);
        assert!(matches!(
            edit(
                &mut editor,
                state.version,
                false,
                vec![Edit::Input(Some(0)), Edit::Cable(Use::Mic, Some(0))]
            ),
            Reply::Applied
        ));
        assert_eq!(editor.mic.input.as_ref(), Some(&inputs[0].id));
        let state = editor.snapshot(false);
        assert!(matches!(
            edit(
                &mut editor,
                state.version,
                false,
                vec![Edit::Cable(Use::Chat, Some(0))]
            ),
            Reply::Applied
        ));
        assert_eq!(editor.mic.output, None);
        assert_eq!(
            editor.channels.chat.device.as_ref(),
            Some(&cables[0].entrance.id)
        );
    }
}
