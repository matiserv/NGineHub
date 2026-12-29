//! Droga dźwięku: kanały → miks → słuchawki oraz mikrofon → czyszczenie → kabel.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use steelngine_core::config::{
    Config, Denoiser, Equalizer, db_to_gain, dial_gain, gain_to_db, taper,
};
use steelngine_core::{EffectState, Health, Meters, Sample, SampleKind};
use steelngine_effect::Shape;

use crate::bridge::bridge;
use crate::dsp::{EqParams, Frame};
use crate::sessions::{self, Direct, Level};
use crate::streams::{ChannelSource, Mixer, VoiceSource, play_voice};
use crate::wasapi;

const RETRY: Duration = Duration::from_secs(1);

/// Parametry, które wątek dźwięku przejmuje bez czekania.
pub struct Shared<T> {
    version: AtomicU32,
    value: Mutex<T>,
}

impl<T: Clone> Shared<T> {
    pub fn new(value: T) -> Self {
        Self {
            version: AtomicU32::new(1),
            value: Mutex::new(value),
        }
    }

    pub fn set(&self, value: T) {
        *self.value.lock().unwrap() = value;
        self.version.fetch_add(1, Relaxed);
    }

    pub fn get(&self) -> T {
        self.value.lock().unwrap().clone()
    }

    /// Nowa wartość, jeśli jest i nikt jej właśnie nie zapisuje.
    pub fn changed(&self, seen: &mut u32) -> Option<T> {
        let version = self.version.load(Relaxed);
        if version == *seen {
            return None;
        }
        let value = self.value.try_lock().ok()?.clone();
        *seen = version;
        Some(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelParams {
    pub gain: f32,
    pub eq: EqParams,
    pub clean: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixParams {
    pub game: ChannelParams,
    pub chat: ChannelParams,
    pub monitor: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicParams {
    pub muted: bool,
    pub denoiser: Denoiser,
    pub strength: f32,
    pub high_pass: bool,
    pub gate: Option<f32>,
    pub stabilizer: Option<f32>,
    pub eq: EqParams,
}

impl MixParams {
    fn new(config: &Config, dial: (u8, u8)) -> Self {
        let channel = |c: &steelngine_core::config::Channel, dial: u8| ChannelParams {
            gain: if c.muted {
                0.0
            } else {
                taper(c.volume) * dial_gain(dial, config.channels.dial_floor)
            },
            eq: (&c.eq).into(),
            clean: c.clean,
        };
        Self {
            game: channel(&config.channels.game, dial.0),
            chat: channel(&config.channels.chat, dial.1),
            monitor: taper(config.mic.monitor),
        }
    }
}

/// Kanał bez kabla gra prosto w słuchawki. Korektor liczy wtedy efekt w Windows,
/// a bez niego zostaje sama głośność całości.
fn direct(config: &Config, dial: (u8, u8)) -> Direct {
    let level = |c: &steelngine_core::config::Channel, dial: u8| {
        c.device.is_none().then(|| {
            let gain = taper(c.volume) * dial_gain(dial, config.channels.dial_floor);
            Level {
                gain: if c.muted { 0.0 } else { gain },
                shape: shape(&c.eq),
            }
        })
    };
    Direct {
        game: level(&config.channels.game, dial.0),
        chat: level(&config.channels.chat, dial.1),
        game_apps: config.channels.game_apps.clone(),
        chat_apps: config.channels.chat_apps.clone(),
        bypass_apps: config.channels.bypass_apps.clone(),
        volumes: config.channels.volumes.clone(),
        duck: config
            .channels
            .duck
            .then(|| taper(config.channels.duck_level)),
    }
}

fn shape(eq: &Equalizer) -> Shape {
    if !eq.on {
        return Shape::default();
    }
    Shape {
        gain: db_to_gain(eq.gain),
        bands: eq.bands,
    }
}

/// Czy ktoś słucha mikrofonu. Bez kabla i odsłuchu nie nagrywamy, bo Windows
/// pokazywałby bez przerwy, że mikrofon jest w użyciu.
fn mic_is_used(config: &Config) -> bool {
    config.mic.output.is_some() || config.mic.monitor > 0.0
}

impl From<&Config> for MicParams {
    fn from(config: &Config) -> Self {
        let mic = &config.mic;
        Self {
            muted: mic.muted,
            denoiser: mic.denoiser,
            strength: mic.strength,
            high_pass: mic.high_pass,
            gate: mic.gate.then(|| db_to_gain(mic.gate_db)),
            stabilizer: mic.stabilizer.then_some(mic.stabilizer_amount),
            eq: (&mic.eq).into(),
        }
    }
}

/// Najwyższy szczyt od ostatniego odczytu.
#[derive(Default)]
pub struct Peak(AtomicU32);

impl Peak {
    pub fn note(&self, frames: &[Frame]) {
        let peak = frames
            .iter()
            .fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
        self.0.fetch_max(peak.to_bits(), Relaxed);
    }

    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Relaxed))
    }

    fn take_db(&self) -> f32 {
        gain_to_db(self.take())
    }
}

pub struct Gauges {
    /// Głos na Czacie: decyduje o ściszaniu Gry.
    pub voice: Peak,
    /// Wzmocnienie Gry na czas rozmowy (bity f32).
    pub duck: AtomicU32,
    pub programs: Mutex<BTreeMap<String, f32>>,
    pub game: Peak,
    pub chat: Peak,
    pub mic_in: Peak,
    pub mic_out: Peak,
    pub denoise_us: AtomicU32,
    pub buffered: AtomicU32,
    pub dropouts: [AtomicU32; 3],
}

impl Default for Gauges {
    fn default() -> Self {
        Self {
            voice: Peak::default(),
            duck: AtomicU32::new(1f32.to_bits()),
            programs: Mutex::default(),
            game: Peak::default(),
            chat: Peak::default(),
            mic_in: Peak::default(),
            mic_out: Peak::default(),
            denoise_us: AtomicU32::default(),
            buffered: AtomicU32::default(),
            dropouts: Default::default(),
        }
    }
}

/// Zdarzenia, o których wątki dźwięku mówią reszcie programu.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Channels(Health),
    Mic(Health),
    Denoiser(&'static str, Option<String>),
    Sample(Sample),
    Programs(Vec<String>),
    /// Ktoś przestawił program w mikserze Windows albo w Game Barze ponad to,
    /// na co pozwalał kanał. `None`: program wrócił do głośności kanału.
    Volume(String, Option<f32>),
    Pending(std::collections::BTreeMap<String, usize>),
    Effect(EffectState),
    Voice(EffectState),
}

pub type Reporter = Arc<dyn Fn(Report) + Send + Sync>;

pub struct Clip {
    pub frames: Vec<f32>,
    pub at: usize,
}

#[derive(Default)]
pub struct SampleBank {
    pub cancelled: AtomicBool,
    pub recording: AtomicBool,
    pub raw: Mutex<Vec<f32>>,
    pub clean: Mutex<[Option<Vec<f32>>; 2]>,
    pub playing: Mutex<Option<Clip>>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// Urządzenia, przy których zmianie trzeba zbudować wątki od nowa.
#[derive(Clone, Debug, Default, PartialEq)]
struct Wiring {
    output: Option<String>,
    game: Option<String>,
    chat: Option<String>,
    mic_input: Option<String>,
    mic_output: Option<String>,
    nvidia: Option<String>,
}

impl From<&Config> for Wiring {
    fn from(config: &Config) -> Self {
        // Kanał nie może słuchać wyjścia, na które sam gra: powstałoby sprzężenie.
        let output = config.channels.output.clone();
        let source = |id: &Option<String>| id.clone().filter(|id| Some(id) != output.as_ref());
        Self {
            game: source(&config.channels.game.device),
            chat: source(&config.channels.chat.device)
                .filter(|id| Some(id) != config.channels.game.device.as_ref()),
            output,
            mic_input: config.mic.input.clone(),
            mic_output: config.mic.output.clone(),
            nvidia: config.mic.nvidia_path.clone(),
        }
    }
}

pub struct Graph {
    mix: Arc<Shared<MixParams>>,
    mic: Arc<Shared<MicParams>>,
    mic_used: Arc<AtomicBool>,
    preview: bool,
    direct: Arc<Shared<Direct>>,
    gauges: Arc<Gauges>,
    samples: Arc<SampleBank>,
    wiring: Wiring,
    workers: Vec<Worker>,
    sessions: Option<Worker>,
    report: Reporter,
}

impl Graph {
    pub fn new(config: &Config, dial: (u8, u8), report: Reporter) -> Self {
        let mut graph = Self {
            mix: Arc::new(Shared::new(MixParams::new(config, dial))),
            mic: Arc::new(Shared::new(config.into())),
            mic_used: Arc::new(AtomicBool::new(mic_is_used(config))),
            preview: false,
            direct: Arc::new(Shared::new(direct(config, dial))),
            gauges: Arc::default(),
            samples: Arc::default(),
            wiring: Wiring::default(),
            workers: Vec::new(),
            sessions: None,
            report,
        };
        graph.rewire(config.into());
        graph
    }

    /// Otwarty panel pokazuje poziom mikrofonu, choć nikt go nie słucha.
    pub fn set_preview(&mut self, on: bool, config: &Config) {
        self.preview = on;
        self.mic_used.store(on || mic_is_used(config), Relaxed);
    }

    pub fn update(&mut self, config: &Config, dial: (u8, u8)) {
        self.set_preview(self.preview, config);
        let mix = MixParams::new(config, dial);
        if mix != self.mix.get() {
            self.mix.set(mix);
        }
        let direct = direct(config, dial);
        if direct != self.direct.get() {
            self.direct.set(direct);
        }
        let mic = MicParams::from(config);
        if mic != self.mic.get() {
            self.mic.set(mic);
        }
        let wiring = Wiring::from(config);
        if wiring != self.wiring {
            self.rewire(wiring);
        }
    }

    pub fn meters(&self) -> Meters {
        let g = &self.gauges;
        Meters {
            game: g.game.take_db(),
            chat: g.chat.take_db(),
            mic_in: g.mic_in.take_db(),
            mic_out: g.mic_out.take_db(),
            denoise_ms: g.denoise_us.load(Relaxed) as f32 / 1000.0,
            buffered_ms: g.buffered.load(Relaxed) as f32 / 48.0,
            dropouts: g.dropouts.iter().map(|d| d.load(Relaxed)).sum(),
            programs: std::mem::take(&mut *g.programs.lock().unwrap())
                .into_iter()
                .map(|(exe, peak)| (exe, gain_to_db(peak)))
                .collect(),
            ducked: f32::from_bits(g.duck.load(Relaxed)) < 0.99,
        }
    }

    pub fn record_sample(&self) {
        self.samples.playing.lock().unwrap().take();
        self.samples.raw.lock().unwrap().clear();
        self.samples.recording.store(true, Relaxed);
        (self.report)(Report::Sample(Sample::Recording));
    }

    pub fn play_sample(&self, kind: SampleKind) {
        let frames = match kind {
            SampleKind::Raw => Some(self.samples.raw.lock().unwrap().clone()),
            SampleKind::DeepFilter => self.samples.clean.lock().unwrap()[0].clone(),
            SampleKind::Nvidia => self.samples.clean.lock().unwrap()[1].clone(),
        };
        *self.samples.playing.lock().unwrap() = frames.map(|frames| Clip { frames, at: 0 });
    }

    /// Otwiera wszystkie urządzenia od nowa, bez zmiany ustawień.
    pub fn reopen(&mut self) {
        self.rewire(self.wiring.clone());
    }

    fn rewire(&mut self, wiring: Wiring) {
        // The session ledger belongs to the playback endpoint only.
        // Reopening capture/monitor bridges must not restore every app.
        let keep = (self.wiring.output == wiring.output)
            .then(|| self.sessions.take())
            .flatten();
        self.stop();
        self.sessions = keep;
        self.wiring = wiring.clone();
        let (monitor_tx, monitor_rx) = bridge(240);

        if let Some(output) = wiring.output.clone() {
            let (game_tx, game_rx) = bridge(96);
            let (chat_tx, chat_rx) = bridge(240);
            let sources = [(wiring.game, game_tx, false), (wiring.chat, chat_tx, true)];
            for (device, tx, chat) in sources {
                let Some(device) = device else { continue };
                let mix = self.mix.clone();
                let mut source = ChannelSource::new(tx);
                self.spawn(Report::Channels, move |stop, alive| {
                    source.run(&device, &mix, chat, stop, alive)
                });
            }
            let (levels, headphones) = (self.direct.clone(), output.clone());
            let (report, gauges) = (self.report.clone(), self.gauges.clone());
            if self.sessions.is_none() {
                self.spawn(Report::Channels, move |stop, alive| {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        sessions::run(&headphones, &levels, &gauges, &*report, stop, alive)
                    }));
                    result.unwrap_or_else(|_| {
                        sessions::recover();
                        Err(anyhow::anyhow!("AudioNGine session worker panicked"))
                    })
                });
                self.sessions = self.workers.pop();
            }
            let mut mixer = Mixer::new(
                [game_rx, chat_rx, monitor_rx],
                self.mix.clone(),
                self.gauges.clone(),
                self.samples.clone(),
            );
            self.spawn(Report::Channels, move |stop, alive| {
                mixer.run(&output, stop, alive)
            });
        } else {
            (self.report)(Report::Channels(Health::Unset));
        }

        if let Some(input) = wiring.mic_input {
            // Czyszczenie głosu trwa różnie długo, stąd większy zapas.
            let (voice_tx, mut voice_rx) = bridge(360);
            let mut voice = VoiceSource::new(
                self.mic.clone(),
                wiring.nvidia,
                [voice_tx, monitor_tx],
                self.gauges.clone(),
                self.samples.clone(),
                self.report.clone(),
            );
            let used = self.mic_used.clone();
            self.spawn(Report::Mic, move |stop, alive| {
                voice.run(&input, &used, stop, alive)
            });
            if let Some(output) = wiring.mic_output {
                let gauges = self.gauges.clone();
                self.spawn(Report::Mic, move |stop, alive| {
                    play_voice(&output, &mut voice_rx, &gauges, stop, alive)
                });
            }
        } else {
            (self.report)(Report::Mic(Health::Unset));
            (self.report)(Report::Voice(EffectState::Absent));
        }
    }

    /// Wątek, który po błędzie próbuje od nowa, na przykład po wyjęciu USB.
    fn spawn(
        &mut self,
        kind: fn(Health) -> Report,
        mut body: impl FnMut(&AtomicBool, &dyn Fn()) -> Result<()> + Send + 'static,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let report = self.report.clone();
        let thread = thread::spawn(move || {
            wasapi::init_thread();
            wasapi::boost_thread();
            while !stopping.load(Relaxed) {
                let alive = || report(kind(Health::Running));
                if let Err(error) = body(&stopping, &alive) {
                    report(kind(Health::Failed(format!("{error:#}"))));
                    let until = Instant::now() + RETRY;
                    while Instant::now() < until && !stopping.load(Relaxed) {
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        });
        self.workers.push(Worker { stop, thread });
    }

    pub fn stop(&mut self) {
        self.workers.extend(self.sessions.take());
        for worker in &self.workers {
            worker.stop.store(true, Relaxed);
        }
        for worker in self.workers.drain(..) {
            let _ = worker.thread.join();
        }
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        self.samples.cancelled.store(true, Relaxed);
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::config::ChatMixSource;

    #[test]
    fn slider_applies_the_same_balance_to_windows_sessions_and_cables() {
        let mut config = Config::default();
        config.channels.mix_source = ChatMixSource::Slider;
        config.channels.balance = 100;
        let dial = config.chatmix((100, 0));
        let sessions = direct(&config, dial);
        let cables = MixParams::new(&config, dial);
        assert_eq!(sessions.game.unwrap().gain, 0.0);
        assert_eq!(sessions.chat.unwrap().gain, 1.0);
        assert_eq!(cables.game.gain, 0.0);
        assert_eq!(cables.chat.gain, 1.0);
        config.channels.dial_floor = 0.5;
        assert_eq!(
            direct(&config, dial).game.unwrap().gain,
            MixParams::new(&config, dial).game.gain,
        );
        for (balance, expected) in [(-100, (1., 0.)), (0, (1., 1.)), (100, (0., 1.))] {
            config.channels.balance = balance;
            let position = config.chatmix((0, 100));
            let cables = MixParams::new(&config, position);
            let direct = direct(&config, position);
            assert_eq!((cables.game.gain, cables.chat.gain), expected);
            assert_eq!(
                (direct.game.unwrap().gain, direct.chat.unwrap().gain),
                expected
            );
        }
    }

    #[test]
    fn dropping_the_audio_graph_cancels_pending_samples() {
        // Brak urządzeń w konfiguracji, więc test nie otwiera WASAPI.
        let config = Config::default();
        let graph = Graph::new(&config, (100, 100), Arc::new(|_| {}));
        assert!(graph.workers.is_empty());
        let samples = graph.samples.clone();
        drop(graph);
        assert!(samples.cancelled.load(Relaxed));
    }
}
