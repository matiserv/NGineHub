//! Wątki dźwięku: zbieranie kanałów, miks do słuchawek i tor mikrofonu.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver as Inbox, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use steelngine_core::config::{Band, BandKind, Denoiser};
use steelngine_core::{EffectState, Sample};
use steelngine_effect::Role;
use steelngine_effect::voice::{self, Line};

use crate::bridge::{Receiver, Sender};
use crate::denoise::{self, Engine, HOP};
use crate::dsp::{Biquad, Eq, Frame, Gate, Limiter, RATE, Smooth, Stabilizer};
use crate::graph::{
    ChannelParams, Gauges, MicParams, MixParams, Report, Reporter, SampleBank, Shared,
};
use crate::install;
use crate::nap::{Nap, Pace};
use crate::wasapi::{Mode, Stream};

const TICK: Duration = Duration::from_millis(200);
/// Jak często patrzymy, czy efekt w mikrofonie został wpięty albo wypięty.
const CHECK: Duration = Duration::from_secs(1);
const SAMPLE_LEN: usize = 8 * RATE as usize;
/// Mikrofon wyciszony przyciskiem oddaje same zera. Prawdziwa cisza szumi.
const SILENT: f32 = 1e-6;
/// Po tylu porcjach zer w modelu i filtrach nie ma już resztek głosu.
const DRAINED: u32 = 100;

/// Zbiera to, co programy odtwarzają na wirtualnym wyjściu.
pub struct ChannelSource {
    tx: Sender,
    cleaner: Cleaner,
    pending: Vec<Frame>,
}

impl ChannelSource {
    pub fn new(tx: Sender) -> Self {
        Self {
            tx,
            cleaner: Cleaner::new(2, None),
            pending: Vec::with_capacity(8192),
        }
    }

    pub fn run(
        &mut self,
        device: &str,
        mix: &Shared<MixParams>,
        chat: bool,
        stop: &AtomicBool,
        alive: &dyn Fn(),
    ) -> Result<()> {
        let stream = Stream::open(device, Mode::Loopback)?;
        // Cisza podtrzymuje strumień. Bez niej Windows milczy w przerwach
        // i początek każdego dźwięku czekałby na napełnienie bufora.
        let silence = Stream::open(device, Mode::Render)?;
        alive();
        let mut seen = 0;
        while !stop.load(Relaxed) {
            // Gdy nikt nic nie odtwarza, Windows po prostu się nie odzywa.
            stream.wait(TICK);
            silence.write(|_| {})?;
            if let Some(params) = mix.changed(&mut seen) {
                let clean = chat && params.chat.clean;
                self.cleaner.want(if clean {
                    Denoiser::DeepFilter
                } else {
                    Denoiser::Off
                });
            }
            self.cleaner.poll();
            if !self.cleaner.is_active() {
                let tx = &mut self.tx;
                stream.read(|frames| tx.push(frames.iter().copied()))?;
                continue;
            }
            stream.read(|frames| self.pending.extend_from_slice(frames))?;
            while self.pending.len() >= HOP {
                let mut planes = [[0.0; HOP]; 2];
                for (n, frame) in self.pending.drain(..HOP).enumerate() {
                    planes[0][n] = frame[0];
                    planes[1][n] = frame[1];
                }
                self.cleaner.process(&mut planes);
                self.tx.push((0..HOP).map(|n| [planes[0][n], planes[1][n]]));
            }
        }
        Ok(())
    }
}

/// Miesza kanały i gra je w słuchawkach.
pub struct Mixer {
    game: Strip,
    chat: Strip,
    monitor: Receiver,
    monitor_gain: Smooth,
    limiter: Limiter,
    params: Arc<Shared<MixParams>>,
    seen: u32,
    game_gain: f32,
    gauges: Arc<Gauges>,
    samples: Arc<SampleBank>,
}

struct Strip {
    rx: Receiver,
    eq: Eq,
    gain: Smooth,
}

impl Strip {
    fn new(rx: Receiver, params: ChannelParams) -> Self {
        Self {
            rx,
            eq: Eq::new(params.eq),
            gain: Smooth::new(params.gain),
        }
    }

    fn set(&mut self, params: ChannelParams) {
        self.eq.set(params.eq);
        self.gain.target = params.gain;
    }

    fn run(&mut self, out: &mut [Frame]) {
        self.rx.fill(out);
        for frame in out {
            let gain = self.gain.next();
            *frame = self.eq.run(*frame).map(|x| x * gain);
        }
    }
}

impl Mixer {
    pub fn new(
        [game, chat, monitor]: [Receiver; 3],
        params: Arc<Shared<MixParams>>,
        gauges: Arc<Gauges>,
        samples: Arc<SampleBank>,
    ) -> Self {
        let now = params.get();
        Self {
            game: Strip::new(game, now.game),
            chat: Strip::new(chat, now.chat),
            monitor,
            monitor_gain: Smooth::new(now.monitor),
            limiter: Limiter::default(),
            params,
            seen: 0,
            game_gain: now.game.gain,
            gauges,
            samples,
        }
    }

    pub fn run(&mut self, device: &str, stop: &AtomicBool, alive: &dyn Fn()) -> Result<()> {
        let stream = Stream::open(device, Mode::Render)?;
        let mut scratch = [(); 3].map(|_| vec![[0.0; 2]; stream.buffer_len()]);
        alive();
        while !stop.load(Relaxed) {
            stream.wait(TICK);
            stream.write(|out| self.render(out, &mut scratch))?;
        }
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame], scratch: &mut [Vec<Frame>; 3]) {
        if let Some(params) = self.params.changed(&mut self.seen) {
            self.game.set(params.game);
            self.game_gain = params.game.gain;
            self.chat.set(params.chat);
            self.monitor_gain.target = params.monitor;
        }
        let duck = f32::from_bits(self.gauges.duck.load(Relaxed));
        self.game.gain.target = self.game_gain * duck;
        let [game, chat, monitor] = scratch.each_mut().map(|b| &mut b[..out.len()]);
        self.game.run(game);
        self.chat.run(chat);
        self.monitor.fill(monitor);
        self.gauges.game.note(game);
        self.gauges.chat.note(chat);
        self.gauges.voice.note(chat);

        for (n, slot) in out.iter_mut().enumerate() {
            let own = self.monitor_gain.next();
            *slot = std::array::from_fn(|c| game[n][c] + chat[n][c] + monitor[n][c] * own);
        }
        if let Ok(mut playing) = self.samples.playing.try_lock()
            && let Some(clip) = playing.as_mut()
        {
            for slot in out.iter_mut() {
                let x = clip.frames.get(clip.at).copied().unwrap_or(0.0);
                clip.at += 1;
                *slot = slot.map(|y| y + x);
            }
            if clip.at >= clip.frames.len() {
                // Pamięć zwalnia wątek, który wgra następną próbkę.
                clip.at = clip.frames.len();
            }
        }
        for slot in out.iter_mut() {
            *slot = self.limiter.run(*slot);
        }

        let g = &self.gauges;
        let buffered = self.game.rx.buffered().max(self.chat.rx.buffered());
        g.buffered.store(buffered as u32, Relaxed);
        g.dropouts[0].store(self.game.rx.dropouts, Relaxed);
        g.dropouts[1].store(self.chat.rx.dropouts, Relaxed);
    }
}

/// Obróbka głosu bez samego odszumiania.
pub struct Chain {
    high_pass: [Biquad; 2],
    gate: Gate,
    stabilizer: Stabilizer,
    stabilizer_gain: Smooth,
    eq: Eq,
    limiter: Limiter,
    params: MicParams,
}

impl Chain {
    pub fn new(params: MicParams) -> Self {
        let band = Band {
            on: true,
            kind: BandKind::HighPass,
            freq: 80.0,
            gain: 0.0,
            q: std::f32::consts::FRAC_1_SQRT_2,
        };
        Self {
            high_pass: [Biquad::new(&band); 2],
            gate: Gate::default(),
            stabilizer: Stabilizer::default(),
            stabilizer_gain: Smooth::new(1.0),
            eq: Eq::new(params.eq),
            limiter: Limiter::default(),
            params,
        }
    }

    pub fn set(&mut self, params: MicParams) {
        self.eq.set(params.eq);
        self.params = params;
    }

    /// Dudnienie wycinamy przed modelem, bo tylko mu przeszkadza.
    pub fn before(&mut self, voice: &mut [f32; HOP]) {
        if self.params.high_pass {
            for x in voice {
                let [a, b] = &mut self.high_pass;
                *x = b.run(0, a.run(0, *x));
            }
        }
    }

    pub fn after(&mut self, voice: &mut [f32; HOP]) {
        if let Some(threshold) = self.params.gate {
            for x in voice.iter_mut() {
                *x = self.gate.run(*x, threshold);
            }
        }
        self.stabilizer_gain.target = match self.params.stabilizer {
            Some(amount) => self.stabilizer.block(voice, amount),
            None => 1.0,
        };
        for x in voice {
            let gained = *x * self.stabilizer_gain.next();
            let shaped = self.eq.run([gained; 2]);
            *x = self.limiter.run(shaped)[0];
        }
    }
}

/// Trzyma silnik głosu i podmienia go bez przerwy w dźwięku.
struct Cleaner {
    channels: usize,
    nvidia: Option<PathBuf>,
    wanted: Denoiser,
    active: Denoiser,
    engine: Option<Box<dyn Engine>>,
    loading: Option<(Denoiser, Loading)>,
    strength: f32,
}

type Loading = Inbox<Result<Option<Box<dyn Engine>>>>;

impl Cleaner {
    fn new(channels: usize, nvidia: Option<PathBuf>) -> Self {
        Self {
            channels,
            nvidia,
            wanted: Denoiser::Off,
            active: Denoiser::Off,
            engine: None,
            loading: None,
            strength: 1.0,
        }
    }

    fn is_active(&self) -> bool {
        self.engine.is_some()
    }

    fn want(&mut self, kind: Denoiser) {
        if kind != self.wanted {
            self.wanted = kind;
            self.start(kind);
        }
    }

    fn start(&mut self, kind: Denoiser) {
        let inbox = denoise::load_in_background(kind, self.channels, self.nvidia.clone());
        self.loading = Some((kind, inbox));
    }

    /// Zwraca nowy silnik i ewentualny błąd, z powodu którego nie jest tym
    /// wybranym.
    fn poll(&mut self) -> Option<(Denoiser, Option<String>)> {
        let (kind, inbox) = self.loading.as_ref()?;
        let kind = *kind;
        let loaded = match inbox.try_recv() {
            Ok(loaded) => loaded,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("model nie wczytał się")),
        };
        self.loading = None;
        match loaded {
            Ok(engine) => {
                let old = std::mem::replace(&mut self.engine, engine);
                // Zwalnianie modelu trwa, więc nie w wątku dźwięku.
                thread::spawn(move || drop(old));
                if let Some(engine) = &mut self.engine {
                    engine.set_strength(self.strength);
                }
                self.active = kind;
                Some((kind, None))
            }
            Err(error) => Some((self.active, Some(self.fall_back(kind, error)))),
        }
    }

    fn fall_back(&mut self, failed: Denoiser, error: anyhow::Error) -> String {
        if failed == Denoiser::Nvidia && self.active != Denoiser::DeepFilter {
            self.start(Denoiser::DeepFilter);
        }
        format!("{error:#}")
    }

    fn set_strength(&mut self, strength: f32) {
        self.strength = strength;
        if let Some(engine) = &mut self.engine {
            engine.set_strength(strength);
        }
    }

    fn process(&mut self, planes: &mut [[f32; HOP]]) -> Option<String> {
        let error = self.engine.as_mut()?.process(planes).err()?;
        let failed = self.active;
        self.engine = None;
        self.active = Denoiser::Off;
        Some(self.fall_back(failed, error))
    }
}

/// Mikrofon: od surowego dźwięku do gotowego głosu.
pub struct VoiceSource {
    params: Arc<Shared<MicParams>>,
    seen: u32,
    current: MicParams,
    chain: Chain,
    cleaner: Cleaner,
    error: Option<String>,
    nvidia: Option<PathBuf>,
    outputs: [Sender; 2],
    pending: Vec<f32>,
    average_us: f32,
    gauges: Arc<Gauges>,
    samples: Arc<SampleBank>,
    report: Reporter,
    /// Windows nie wczytał efektu w mikrofonie, choć jest wpięty.
    refused: bool,
    /// Ile porcji samych zer przyszło pod rząd.
    empty: u32,
}

impl VoiceSource {
    pub fn new(
        params: Arc<Shared<MicParams>>,
        nvidia: Option<String>,
        outputs: [Sender; 2],
        gauges: Arc<Gauges>,
        samples: Arc<SampleBank>,
        report: Reporter,
    ) -> Self {
        let current = params.get();
        let nvidia = nvidia.map(PathBuf::from);
        Self {
            params,
            seen: 0,
            current,
            chain: Chain::new(current),
            cleaner: Cleaner::new(1, nvidia.clone()),
            error: None,
            nvidia,
            outputs,
            pending: Vec::with_capacity(16_384),
            average_us: 0.0,
            gauges,
            samples,
            report,
            refused: false,
            empty: 0,
        }
    }

    pub fn run(
        &mut self,
        device: &str,
        used: &AtomicBool,
        stop: &AtomicBool,
        alive: &dyn Fn(),
    ) -> Result<()> {
        let plugged = install::is_on(Role::Voice, device);
        if plugged && !self.refused {
            return self.run_effect(device, used, stop, alive);
        }
        let state = if plugged {
            EffectState::Refused
        } else {
            EffectState::Absent
        };
        (self.report)(Report::Voice(state));
        let result = self.run_capture(device, plugged, used, stop, alive);
        // Zmiana w ustawieniach dźwięku to nowa szansa dla efektu.
        self.refused = false;
        result
    }

    /// Nagrywa mikrofon jak każdy program.
    fn run_capture(
        &mut self,
        device: &str,
        plugged: bool,
        used: &AtomicBool,
        stop: &AtomicBool,
        alive: &dyn Fn(),
    ) -> Result<()> {
        let mut checked = Instant::now();
        let mut stream = None;
        while !stop.load(Relaxed) {
            if checked.elapsed() > CHECK {
                checked = Instant::now();
                // Jeśli Windows przywrócił efekt w trakcie zwykłego
                // przechwytywania, wróć do niego bez restartu silnika.
                if install::is_on(Role::Voice, device) != plugged
                    || (plugged && Line::available(voice::NAME))
                {
                    self.pending.clear();
                    break;
                }
            }
            if !used.load(Relaxed) {
                stream = None;
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            if stream.is_none() {
                stream = Some(Stream::open(device, Mode::Capture)?);
                alive();
            }
            let Some(stream) = &stream else { continue };
            stream.wait(TICK);
            self.refresh();
            stream.read(|frames| {
                self.gauges.mic_in.note(frames);
                self.pending
                    .extend(frames.iter().map(|f| (f[0] + f[1]) * 0.5));
            })?;
            while self.pending.len() >= HOP {
                let mut voice = [0.0; HOP];
                voice.copy_from_slice(&self.pending[..HOP]);
                self.pending.drain(..HOP);
                self.finish(&mut voice);
            }
        }
        Ok(())
    }

    /// Bierze głos od efektu w mikrofonie i oddaje mu gotowy, więc każdy
    /// program słyszy czysty głos.
    fn run_effect(
        &mut self,
        device: &str,
        used: &AtomicBool,
        stop: &AtomicBool,
        alive: &dyn Fn(),
    ) -> Result<()> {
        let mut checked = Instant::now();
        let mut line: Option<Line> = None;
        let mut stream = None;
        let mut state = EffectState::Waiting;
        // Tyle ramek nagraliśmy, a efekt niczego nie oddał.
        let mut deaf = 0;
        let nap = Nap::new();
        let mut pace = Pace::new(Duration::from_millis(10));
        (self.report)(Report::Voice(state));
        alive();
        while !stop.load(Relaxed) {
            if checked.elapsed() > CHECK {
                checked = Instant::now();
                if !install::is_on(Role::Voice, device) {
                    break;
                }
            }
            // Model wczytuje się z góry, żeby pierwsze słowo było już czyste.
            self.refresh();
            Line::refresh(&mut line, voice::NAME);
            let looked = Instant::now();
            let (mut live, mut got) = (false, false);
            if let Some(line) = &mut line {
                let mut voice = [0.0; HOP];
                while line.take(&mut voice) {
                    got = true;
                    let peak = voice.iter().fold(0f32, |m, x| m.max(x.abs()));
                    self.gauges.mic_in.note(&[[peak; 2]]);
                    self.finish(&mut voice);
                    line.give(&voice);
                }
                live = line.is_live();
            }
            // Odsłuch, kabel i podgląd w oknie potrzebują włączonego mikrofonu.
            // Wystarczy go otworzyć, bo sam głos przychodzi od efektu.
            if !used.load(Relaxed) {
                stream = None;
                deaf = 0;
            } else if stream.is_none() {
                stream = Some(Stream::open(device, Mode::Capture)?);
            }
            if let Some(stream) = &stream {
                stream.read(|frames| deaf += frames.len())?;
            }
            if live {
                deaf = 0;
                if state != EffectState::Working {
                    state = EffectState::Working;
                    (self.report)(Report::Voice(state));
                }
            } else {
                if state == EffectState::Working {
                    state = EffectState::Waiting;
                    (self.report)(Report::Voice(state));
                }
                if deaf > 2 * RATE as usize {
                    self.refused = true;
                    break;
                }
            }
            // Porcja przychodzi co 10 ms i ma wrócić przed następną. Czekamy
            // na nią od chwili, w której przyszła, a nie policzyliśmy jej.
            let rest = pace.next(got, looked);
            nap.rest(if live {
                rest.saturating_sub(looked.elapsed())
            } else {
                Duration::from_millis(15)
            });
        }
        Ok(())
    }

    /// Nowe ustawienia i nowo wczytany model.
    fn refresh(&mut self) {
        if let Some(params) = self.params.changed(&mut self.seen) {
            self.current = params;
            self.chain.set(params);
            self.cleaner.want(params.denoiser);
            self.cleaner.set_strength(params.strength);
        }
        if let Some((active, error)) = self.cleaner.poll() {
            if error.is_some() || active == self.current.denoiser {
                self.error = error;
            }
            (self.report)(Report::Denoiser(denoise::name(active), self.error.clone()));
        }
    }

    /// Czyści kawałek głosu i wysyła go na odsłuch i do kabla.
    fn finish(&mut self, voice: &mut [f32; HOP]) {
        self.record(voice);
        self.process(voice);
        for output in &mut self.outputs {
            output.push(voice.iter().map(|x| [*x; 2]));
        }
    }

    fn process(&mut self, voice: &mut [f32; HOP]) {
        let silent = voice.iter().all(|x| x.abs() < SILENT);
        self.empty = if silent {
            self.empty.saturating_add(1)
        } else {
            0
        };
        if self.empty > DRAINED {
            voice.fill(0.0);
            self.average_us *= 0.95;
            self.gauges
                .denoise_us
                .store(self.average_us as u32, Relaxed);
            return;
        }
        self.chain.before(voice);
        let started = Instant::now();
        if let Some(error) = self.cleaner.process(std::slice::from_mut(voice)) {
            self.error = Some(error);
            let name = denoise::name(Denoiser::Off);
            (self.report)(Report::Denoiser(name, self.error.clone()));
        }
        let spent = started.elapsed().as_micros() as f32;
        self.average_us += (spent - self.average_us) * 0.05;
        self.gauges
            .denoise_us
            .store(self.average_us as u32, Relaxed);
        self.chain.after(voice);
        if self.current.muted {
            voice.fill(0.0);
        }
        let peak = voice.iter().fold(0f32, |m, x| m.max(x.abs()));
        self.gauges.mic_out.note(&[[peak; 2]]);
    }

    fn record(&mut self, voice: &[f32; HOP]) {
        if !self.samples.recording.load(Relaxed) {
            return;
        }
        let mut raw = self.samples.raw.lock().unwrap();
        raw.extend_from_slice(voice);
        if raw.len() < SAMPLE_LEN {
            return;
        }
        self.samples.recording.store(false, Relaxed);
        let (raw, params) = (raw.clone(), self.current);
        let (samples, report, nvidia) = (
            self.samples.clone(),
            self.report.clone(),
            self.nvidia.clone(),
        );
        thread::spawn(move || {
            report(Report::Sample(Sample::Processing));
            let clean = |kind| {
                render_until_cancelled(&raw, params, kind, nvidia.clone(), &samples.cancelled).ok()
            };
            let results = [clean(Denoiser::DeepFilter), clean(Denoiser::Nvidia)];
            if samples.cancelled.load(Relaxed) {
                return;
            }
            let nvidia = results[1].is_some();
            *samples.clean.lock().unwrap() = results;
            report(Report::Sample(Sample::Ready { nvidia }));
        });
    }
}

/// Przepuszcza całe nagranie przez wybrany silnik i resztę toru.
pub fn render_sample(
    raw: &[f32],
    params: MicParams,
    kind: Denoiser,
    nvidia: Option<PathBuf>,
) -> Result<Vec<f32>> {
    render_until_cancelled(raw, params, kind, nvidia, &AtomicBool::new(false))
}

fn render_until_cancelled(
    raw: &[f32],
    params: MicParams,
    kind: Denoiser,
    nvidia: Option<PathBuf>,
    cancelled: &AtomicBool,
) -> Result<Vec<f32>> {
    anyhow::ensure!(!cancelled.load(Relaxed), "Anulowano próbkę");
    let mut engine = denoise::load(kind, 1, nvidia)?;
    if let Some(engine) = &mut engine {
        engine.set_strength(params.strength);
    }
    let mut chain = Chain::new(params);
    let mut out = Vec::with_capacity(raw.len());
    for block in raw.chunks_exact(HOP) {
        anyhow::ensure!(!cancelled.load(Relaxed), "Anulowano próbkę");
        let mut voice: [f32; HOP] = block.try_into()?;
        chain.before(&mut voice);
        if let Some(engine) = &mut engine {
            engine.process(std::slice::from_mut(&mut voice))?;
        }
        chain.after(&mut voice);
        out.extend_from_slice(&voice);
    }
    Ok(out)
}

/// Gra gotowy głos na kablu, z którego czyta Discord.
pub fn play_voice(
    device: &str,
    rx: &mut Receiver,
    gauges: &Gauges,
    stop: &AtomicBool,
    alive: &dyn Fn(),
) -> Result<()> {
    let stream = Stream::open(device, Mode::Render)?;
    alive();
    while !stop.load(Relaxed) {
        stream.wait(TICK);
        stream.write(|out| rx.fill(out))?;
        gauges.dropouts[2].store(rx.dropouts, Relaxed);
    }
    Ok(())
}
