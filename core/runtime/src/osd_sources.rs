//! Applied state from the active engines. Observing a badge must not start a
//! driver, open an audio stream or read a saved profile from disk.
use crate::{
    chatmix,
    live::{self, SharedSection},
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

const HEARTBEAT: Duration = Duration::from_secs(1);
const STALE_MS: u32 = 4_000;
const LIMIT: usize = 12 * 1024;
const HEAD: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Module or device label, then the active profile name.
    pub profiles: Vec<(String, String)>,
    /// None means unknown, including a headset that does not report mute.
    #[serde(skip)]
    pub hardware_mic: Option<bool>,
    #[serde(skip)]
    pub hardware_source: Option<String>,
    pub audio_mic: Option<bool>,
    pub chatmix: Option<chatmix::State>,
}

#[derive(Default, Debug, Serialize, Deserialize)]
struct Report {
    /// Scope of this set of applied profiles. The executable path, input
    /// bindings, endpoint identifiers and process list never enter the map.
    scope: Option<u64>,
    state: Snapshot,
    microphones: Vec<Microphone>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Microphone {
    key: String,
    name: String,
    muted: Option<bool>,
}

fn scope(exe: &str) -> Option<u64> {
    (!exe.is_empty()).then(|| chatmix::route_key(&exe.to_lowercase()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Audio,
    Headset,
    Wheel,
    Assignments,
    Shortcuts,
    Microphone,
}

impl Engine {
    fn key(self) -> &'static str {
        match self {
            Self::Audio => "telemetry/v1/osd/audio",
            Self::Headset => "telemetry/v1/osd/headset",
            Self::Wheel => "telemetry/v1/osd/wheel",
            Self::Assignments => "telemetry/v1/osd/assignments",
            Self::Shortcuts => "telemetry/v1/osd/shortcuts",
            Self::Microphone => "telemetry/v1/osd/mic",
        }
    }
}

fn now() -> u32 {
    crate::moments::tick_ms() as u32
}

fn label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(96).collect()
}

/// Only a process that owns the corresponding engine publishes on its lane.
/// Dropping it invalidates a retained view, including on an abnormal exit.
#[derive(Default)]
pub struct Publisher {
    section: Option<SharedSection>,
    report: Report,
    changed: bool,
    heartbeat: Option<Instant>,
}

impl Publisher {
    pub fn new(engine: Engine) -> Self {
        Self::open(engine.key())
    }

    fn open(key: &str) -> Self {
        let mut writer = Self {
            section: SharedSection::create(key),
            changed: true,
            ..Self::default()
        };
        writer.refresh();
        writer
    }

    /// The caller has already selected and applied the profile. No
    /// executable matching or reading saved settings on the consumer side.
    pub fn profile(&mut self, current: Option<(&str, &str, &str)>) {
        let (game, profiles) = match current {
            Some((game, module, title)) => (game, vec![(module.into(), title.into())]),
            None => ("", Vec::new()),
        };
        self.profiles(game, profiles);
    }

    pub(crate) fn profiles(&mut self, exe: &str, values: Vec<(String, String)>) {
        let values = values
            .into_iter()
            .take(24)
            .map(|(module, title)| (label(&module), label(&title)))
            .filter(|(module, title)| !module.is_empty() && !title.is_empty())
            .collect::<Vec<_>>();
        let target = scope(exe);
        if self.report.scope != target || self.report.state.profiles != values {
            self.report.scope = target;
            self.report.state.profiles = values;
            self.changed = true;
        }
        self.refresh();
    }

    pub fn sound(&mut self, audio: Option<bool>, mix: Option<chatmix::State>) {
        let s = &mut self.report.state;
        if (s.audio_mic, s.chatmix) != (audio, mix) {
            (s.audio_mic, s.chatmix) = (audio, mix);
            self.changed = true;
        }
        self.refresh();
    }

    /// Only stable instance identities may be selected. A USB path or serial
    /// never reaches the overlay or its settings.
    pub fn microphones<'a>(
        &mut self,
        provider: &str,
        sources: impl IntoIterator<Item = (&'a str, &'a str, Option<bool>)>,
    ) {
        let values = sources
            .into_iter()
            .filter(|(id, name, _)| !id.is_empty() && !name.is_empty())
            .take(24)
            .map(|(instance, name, muted)| Microphone {
                key: crate::telemetry::battery_key(&format!("{provider}/{instance}")),
                name: label(name),
                muted,
            })
            .collect::<Vec<_>>();
        if self.report.microphones != values {
            self.report.microphones = values;
            self.changed = true;
        }
        self.refresh();
    }

    /// Called by the engine's existing loop. Idle ticks touch one word at
    /// most once a second. Only an actual change serializes a new payload.
    pub fn refresh(&mut self) {
        let Some(section) = &self.section else { return };
        let words = section.words();
        if self.changed {
            let bytes = serde_json::to_vec(&self.report).unwrap_or_default();
            let version = words[0].load(SeqCst) | 1;
            words[0].store(version, SeqCst);
            let len = if bytes.len() <= LIMIT { bytes.len() } else { 0 };
            words[2].store(len as u32, SeqCst);
            for (dst, src) in words[HEAD..].iter().zip(bytes[..len].chunks(4)) {
                let mut chunk = [0; 4];
                chunk[..src.len()].copy_from_slice(src);
                dst.store(u32::from_le_bytes(chunk), SeqCst);
            }
            words[1].store(now(), SeqCst);
            words[0].store(version.wrapping_add(1), SeqCst);
            self.changed = false;
        } else if self
            .heartbeat
            .is_none_or(|last| last.elapsed() >= HEARTBEAT)
        {
            words[1].store(now(), SeqCst);
        } else {
            return;
        }
        self.heartbeat = Some(Instant::now());
    }
}

fn read(section: &SharedSection, clock: Option<u32>) -> Option<Report> {
    let words = section.words();
    for _ in 0..4 {
        let version = words[0].load(SeqCst);
        if version & 1 != 0 {
            continue;
        }
        let length = words[2].load(SeqCst) as usize;
        if length == 0 || length > LIMIT {
            return None;
        }
        let mut data = Vec::with_capacity(length.next_multiple_of(4));
        for word in &words[HEAD..HEAD + length.div_ceil(4)] {
            data.extend_from_slice(&word.load(SeqCst).to_le_bytes());
        }
        let at = words[1].load(SeqCst);
        if words[0].load(SeqCst) == version {
            // A heartbeat can occur during the copy, just after the caller
            // sampled its clock. Tolerate one scheduler tick in that direction.
            if clock.is_some_and(|t| t.wrapping_sub(at) >= STALE_MS && at.wrapping_sub(t) > 32) {
                return None;
            }
            return serde_json::from_slice(&data[..length]).ok();
        }
    }
    None
}

pub struct Reader(Vec<(Engine, live::Reader)>);
impl Default for Reader {
    fn default() -> Self {
        let sources = [
            Engine::Audio,
            Engine::Headset,
            Engine::Wheel,
            Engine::Assignments,
            Engine::Shortcuts,
            Engine::Microphone,
        ];
        Self(
            sources
                .into_iter()
                .map(|s| (s, live::Reader::new(s.key())))
                .collect(),
        )
    }
}

impl Reader {
    pub fn sample(&mut self, exe: &Path) -> Snapshot {
        self.sample_for(exe, None)
    }

    pub fn microphones(&mut self) -> Vec<(String, String)> {
        self.collect(None)
            .1
            .into_iter()
            .map(|m| (m.key, m.name))
            .collect()
    }

    pub fn sample_for(&mut self, exe: &Path, microphone: Option<&str>) -> Snapshot {
        let target = exe.file_name().and_then(|s| s.to_str()).and_then(scope);
        let (mut out, microphones) = self.collect(target);
        let mut candidates = microphones
            .into_iter()
            .filter(|mic| microphone.is_none_or(|key| mic.key == key));
        if let Some(selected) = candidates.next()
            && candidates.next().is_none()
        {
            out.hardware_source = Some(selected.name);
            out.hardware_mic = selected.muted;
        }
        out
    }

    fn collect(&mut self, target: Option<u64>) -> (Snapshot, Vec<Microphone>) {
        let mut out = Snapshot::default();
        let mut microphones = Vec::new();
        for (engine, reader) in &mut self.0 {
            // Embedded microphone drivers only emit changes. Their live
            // writer token is released on shutdown or process exit.
            let Some(report) = reader
                .shared()
                .and_then(|s| read(s, (*engine != Engine::Microphone).then(now)))
            else {
                continue;
            };
            let state = report.state;
            if *engine == Engine::Audio {
                out.audio_mic = state.audio_mic;
                out.chatmix = state.chatmix.filter(|s| {
                    s.audio_enabled
                        && (-100..=100).contains(&s.balance)
                        && s.game <= 100
                        && s.chat <= 100
                });
            }
            if matches!(engine, Engine::Headset | Engine::Microphone) {
                microphones.extend(report.microphones.into_iter().take(24).filter_map(|m| {
                    let name = label(&m.name);
                    (m.key.len() == 16
                        && m.key.bytes().all(|b| b.is_ascii_hexdigit())
                        && !name.is_empty())
                    .then_some(Microphone { name, ..m })
                }));
            }
            // A device deck without per-game bindings is active in every
            // foreground game. Its worker never looks up executable names.
            if target.is_some()
                && (report.scope == target
                    || (*engine == Engine::Assignments && report.scope.is_none()))
            {
                out.profiles.extend(
                    state
                        .profiles
                        .into_iter()
                        .take(24)
                        .map(|(module, title)| (label(&module), label(&title)))
                        .filter(|(module, title)| !module.is_empty() && !title.is_empty()),
                );
            }
        }
        microphones.sort_by(|a, b| a.name.cmp(&b.name).then(a.key.cmp(&b.key)));
        let mut start = 0;
        while start < microphones.len() {
            let count = microphones[start..]
                .iter()
                .take_while(|m| m.name == microphones[start].name)
                .count();
            if count > 1 {
                for (i, m) in microphones[start..start + count].iter_mut().enumerate() {
                    m.name.push_str(&format!(" #{}", i + 1));
                }
            }
            start += count;
        }
        (out, microphones)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(test: &str, engine: Engine) -> (Publisher, (Engine, live::Reader)) {
        let key = format!("osd/test/{}/{test}/{}", std::process::id(), engine.key());
        let writer = Publisher::open(&key);
        assert!(writer.section.is_some());
        (writer, (engine, live::Reader::new(&key)))
    }

    fn pair(balance: i16) -> chatmix::State {
        chatmix::State {
            audio_enabled: true,
            source: chatmix::Source::Slider,
            balance,
            game: (100 - balance.max(0)) as u8,
            chat: (100 + balance.min(0)) as u8,
        }
    }

    #[test]
    fn profiles_belong_to_the_game_and_expire_with_their_owner() {
        let (mut audio, a) = lane("profile", Engine::Audio);
        let (mut wheel, w) = lane("profile", Engine::Wheel);
        let mut reader = Reader(vec![a, w]);
        let path = Path::new(r"C:\New\orbit.exe");
        audio.profile(Some(("Orbit.exe", "AudioNGine", "Surround")));
        wheel.profile(Some(("orbit.EXE", "LogiNGine", "GT")));
        audio.sound(Some(true), Some(pair(0)));
        assert_eq!(
            reader.sample(path).profiles,
            [
                ("AudioNGine".into(), "Surround".into()),
                ("LogiNGine".into(), "GT".into())
            ]
        );
        let other = reader.sample(Path::new("other.exe"));
        assert!(other.profiles.is_empty());
        assert_eq!(other.audio_mic, Some(true));
        assert_eq!(other.chatmix, Some(pair(0)));
        drop(wheel);
        assert_eq!(reader.sample(path).profiles.len(), 1);
        drop(audio);
        assert_eq!(reader.sample(path), Snapshot::default());
    }

    #[test]
    fn dial_updates_do_not_republish_identical_values_or_leave_an_idle_value() {
        let (mut writer, channel) = lane("mix", Engine::Audio);
        let mut reader = Reader(vec![channel]);
        let path = Path::new("orbit.exe");
        for value in [-100, -42, -4, 0, 7, 42, 100] {
            let dial = chatmix::State {
                source: chatmix::Source::Dial,
                ..pair(value)
            };
            writer.sound(Some(false), Some(dial));
            let revision = || writer.section.as_ref().unwrap().words()[0].load(SeqCst);
            let before = revision();
            writer.sound(Some(false), Some(dial));
            assert_eq!(
                writer.section.as_ref().unwrap().words()[0].load(SeqCst),
                before
            );
            assert_eq!(reader.sample(path).chatmix, Some(dial));
        }
        writer.sound(
            None,
            Some(chatmix::State {
                audio_enabled: false,
                ..pair(42)
            }),
        );
        assert_eq!(reader.sample(path), Snapshot::default());
        writer.sound(Some(false), Some(pair(0)));
        writer.section.as_ref().unwrap().words()[1].store(now().wrapping_sub(STALE_MS), SeqCst);
        assert_eq!(reader.sample(path), Snapshot::default());
    }

    #[test]
    fn named_microphone_never_switches_to_another_receiver() {
        let (mut a, steel) = lane("mics", Engine::Headset);
        let (mut b, hyper) = lane("mics", Engine::Microphone);
        let mut reader = Reader(vec![steel, hyper]);
        let path = Path::new("orbit.exe");
        a.microphones("headset", [("first-id", "Headset", Some(false))]);
        let id = reader.microphones()[0].0.clone();
        assert!(!id.contains("first-id"));
        assert_eq!(reader.sample(path).hardware_mic, Some(false));
        b.microphones("usb", [("second-id", "Headset", Some(true))]);
        let names = reader.microphones();
        assert_eq!(names.len(), 2);
        assert_ne!(names[0].1, names[1].1);
        assert_eq!(reader.sample(path).hardware_mic, None);
        let first = reader.sample_for(path, Some(&id));
        assert_eq!(first.hardware_mic, Some(false));
        assert!(first.hardware_source.unwrap().starts_with("Headset #"));
        drop(a);
        assert_eq!(reader.sample_for(path, Some(&id)).hardware_mic, None);
        assert_eq!(reader.sample(path).hardware_mic, Some(true));
        b.microphones("usb", [("second-id", "Headset", None)]);
        assert_eq!(reader.sample(path).hardware_mic, None);
        b.microphones("usb", []);
        assert!(reader.microphones().is_empty());
    }

    #[test]
    fn partial_corrupt_or_overlong_data_is_never_used() {
        let (mut writer, channel) = lane("invalid", Engine::Wheel);
        let mut reader = Reader(vec![channel]);
        writer.profile(Some(("orbit.exe", "Driver", "a\tb\nc")));
        let path = Path::new("orbit.exe");
        assert_eq!(reader.sample(path).profiles[0].1, "abc");
        let words = writer.section.as_ref().unwrap().words();
        let next = words[0].load(SeqCst);
        words[0].store(next | 1, SeqCst);
        assert_eq!(reader.sample(path), Snapshot::default());
        words[2].store(u32::MAX, SeqCst);
        words[0].store(next, SeqCst);
        assert_eq!(reader.sample(path), Snapshot::default());
        words[2].store(3, SeqCst);
        assert_eq!(reader.sample(path), Snapshot::default());
    }
}
