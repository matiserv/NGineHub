//! ChatMix bez opóźnienia: programy grają prosto w słuchawki, a silnik zmienia
//! tylko ich głośność w mikserze Windows. Dźwięk przez nas nie przechodzi.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use anyhow::{Context, Result};
use steelngine_core::config::{program_key, taper};
use steelngine_effect::{Route, Shape};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, Interface, PWSTR};

use crate::effect::{self, Link};
use crate::graph::{Gauges, Report, Shared};
use crate::nap::Nap;

mod events;
mod ledger;
use events::{CONTEXT, Watch};
use ledger::{Key, Ledger};

/// The mixing worker owns the session journal. Let that same worker revisit
/// other outputs when Windows reports a change, without opening a second mixer.
static OUTPUTS_CHANGED: AtomicBool = AtomicBool::new(false);

pub(crate) fn outputs_changed() {
    OUTPUTS_CHANGED.store(true, Relaxed);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub gain: f32,
    /// Korektor dla efektu w Windows.
    pub shape: Shape,
}

/// Wzmocnienia dla kanałów, które grają bezpośrednio. `None`: kanał idzie
/// kablem i jego głośność ustawia już mikser.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Direct {
    pub game: Option<Level>,
    pub chat: Option<Level>,
    pub game_apps: Vec<String>,
    pub chat_apps: Vec<String>,
    /// Własna głośność programów, według nazwy bez rozszerzenia.
    pub volumes: BTreeMap<String, f32>,
    /// Głośność Gry, gdy ktoś mówi. `None`: nie ściszaj.
    pub duck: Option<f32>,
}

/// Bound the audible change even for coarse dials which jump by 20%.
/// Only gain is interpolated. Assignment and bypass always change immediately.
#[derive(Default)]
struct Fade([Option<f32>; 2]);
impl Fade {
    fn retarget(&mut self, current: &mut Direct, mut next: Direct) {
        for (i, (old, to)) in [
            (current.game, &mut next.game),
            (current.chat, &mut next.chat),
        ]
        .into_iter()
        .enumerate()
        {
            self.0[i] = to.map(|level| level.gain);
            if let (Some(old), Some(to)) = (old, to) {
                to.gain = old.gain;
            }
        }
        *current = next;
    }
    fn advance(&self, current: &mut Direct) -> bool {
        let mut moved = false;
        for (goal, level) in self
            .0
            .into_iter()
            .zip([&mut current.game, &mut current.chat])
        {
            if let (Some(goal), Some(level)) = (goal, level)
                && goal != level.gain
            {
                level.gain = goal.clamp(level.gain - 0.065, level.gain + 0.065);
                moved = true;
            }
        }
        moved
    }
}

#[test]
fn coarse_knob_fades_into_and_out_of_silence_without_changing_assignments() {
    let mix = |gain| Direct {
        game: Some(Level {
            gain,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut current = mix(0.9);
    let mut fade = Fade::default();
    for goal in [0., 0.9, 0.] {
        fade.retarget(&mut current, mix(goal));
        for _ in 0..16 {
            let old = current.game.unwrap().gain;
            fade.advance(&mut current);
            assert!((old - current.game.unwrap().gain).abs() < 0.066);
        }
        assert_eq!(current.game.unwrap().gain, goal);
    }
    fade.retarget(&mut current, Direct::default());
    assert!(current.game.is_none());
}

/// Miernik wszystkiego, co gra na urządzeniu.
pub fn whole_meter(device: &str) -> Result<IAudioMeterInformation> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDevice(&HSTRING::from(device));
        Ok(device
            .context("słuchawki są odłączone")?
            .Activate(CLSCTX_ALL, None)?)
    }
}

impl Direct {
    fn route(&self, exe: &str, own: bool) -> Route {
        if own {
            Route::Bypass
        } else if assigned(exe, &self.chat_apps) {
            Route::Chat
        } else if assigned(exe, &self.game_apps) {
            Route::Game
        } else {
            Route::Bypass
        }
    }

    fn program_gain(&self, exe: &str, route: Route, duck: f32, effect: bool) -> Option<f32> {
        let gain = match route {
            Route::Game => self.gain(false, effect)? * duck,
            Route::Chat => self.gain(true, effect)?,
            Route::Bypass | Route::Unknown => return None,
        };
        let own = self.volumes.get(&program_key(exe));
        Some(gain * own.map_or(1.0, |volume| taper(*volume)))
    }

    /// Głośność całości z korektora dolicza efekt. Gdy go nie ma, robimy to
    /// suwakiem Windows, który umie tylko ściszać.
    fn gain(&self, chat: bool, effect: bool) -> Option<f32> {
        let level = if chat { self.chat } else { self.game }?;
        let boost = if effect { 1.0 } else { level.shape.gain };
        Some((level.gain * boost).min(1.0))
    }

    fn shapes(&self) -> [Shape; 2] {
        [self.game, self.chat].map(|level| level.unwrap_or_default().shape)
    }
}

fn assigned(exe: &str, apps: &[String]) -> bool {
    let key = program_key(exe);
    apps.iter().any(|app| program_key(app) == key)
}

struct Session {
    key: Key,
    watch: Option<Watch>,
    volume: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
    peak: f32,
    echo: Echo,
    /// Głośność w mikserze Windows. Miernik programu pokazuje poziom sprzed niej.
    volume_now: f32,
    exe: String,
    /// Dźwięk samego silnika: nie ruszamy go, tylko rozpoznajemy.
    own: bool,
}

/// Discord nasłuchuje tego, co gra w słuchawkach, żeby usuwać echo. Windows
/// pokazuje wtedy na jego mierniku cały miks, choć Discord milczy.
#[derive(Default)]
struct Echo {
    /// Jak często miernik pokazywał zwykły miks, 0.0–1.0.
    same: f32,
    /// Jak często miks był głośniejszy, niż tłumaczą to inne programy.
    extra: f32,
    /// Poziom innych programów z ostatnich odczytów.
    others: [f32; 4],
}

impl Echo {
    fn listens(&self) -> bool {
        self.same > 0.5
    }

    /// Własny poziom programu. Miks i mierniki czytamy po kolei, więc mogą
    /// pochodzić z różnych porcji dźwięku. Pojedyncza różnica nic nie znaczy.
    fn own(&mut self, peak: f32, mix: f32, others: f32) -> f32 {
        self.others.rotate_left(1);
        self.others[3] = others;
        let known = self.others.iter().copied().fold(0.0, f32::max);
        let same = (peak - mix).abs() <= mix * 0.001;
        // Gdy nikt inny nie gra, miks to właśnie on.
        if mix > 1e-4 && known >= mix * 0.98 {
            self.same += (f32::from(same) - self.same) * 0.05;
        }
        let extra = mix > known * 1.03 + 1e-4;
        self.extra += (f32::from(extra) - self.extra) * 0.25;
        if known > 1e-4 && (same || self.listens()) && self.extra < 0.6 {
            0.0
        } else {
            peak
        }
    }
}

pub fn run(
    device: &str,
    levels: &Arc<Shared<Direct>>,
    gauges: &Gauges,
    report: &dyn Fn(Report),
    stop: &AtomicBool,
    alive: &dyn Fn(),
) -> Result<()> {
    let manager = manager(device)?;
    let whole = whole_meter(device)?;
    let mut ledger = Ledger::open(Ledger::path()?)?;
    restore(&mut ledger, Some(device));
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut seen = 0;
    let mut current = Direct::default();
    let mut fade = Fade::default();
    let mut ticks = 0u32;
    let mut known = Vec::new();
    let mut pending = None;
    let mut ducker = Ducker::default();
    let mut link = Link::new(device);
    let mut metered = false;
    let mut shown = None;
    let nap = Nap::new();
    alive();

    let result = loop {
        if stop.load(Relaxed) {
            break Ok(());
        }
        let changed = levels.changed(&mut seen);
        let edited = changed.is_some();
        if let Some(new) = changed {
            fade.retarget(&mut current, new);
        }
        let turned = fade.advance(&mut current) || edited;
        // Nowych programów szukamy co 100 ms, pokrętło czytamy co 10 ms.
        let scan = ticks.is_multiple_of(10);
        if scan
            && (OUTPUTS_CHANGED.swap(false, Relaxed) || (ticks != 0 && ticks.is_multiple_of(500)))
        {
            // A reconnected endpoint may appear before its applications.
            restore(&mut ledger, Some(device));
        }
        if scan {
            match refresh(&manager, device, &mut sessions, Mode::Mix) {
                Ok(mut ended) => {
                    if !ended.is_empty()
                        && let Err(error) = apply(ended.iter_mut(), None, &mut ledger)
                    {
                        ngine_core::trace::error("audio recovery", format_args!("{error:#}"));
                    }
                }
                Err(error) => break Err(error),
            }
        }
        if scan {
            let others = sessions.values().filter(|s| !s.own);
            let mut list: Vec<String> = others.map(|s| s.exe.clone()).collect();
            list.sort_by_key(|exe| exe.to_lowercase());
            list.dedup();
            if list != known {
                report(Report::Programs(list.clone()));
                known = list;
            }
        }
        // Mierniki Windows odświeża co okres urządzenia, czyli co 10 ms.
        let mix = match unsafe { whole.GetPeakValue() } {
            Ok(mix) => {
                metered = true;
                mix
            }
            // Lista programów odłączonego wyjścia wygląda jak zwykła cisza.
            // Miernik mówi prawdę, więc po nim poznajemy, że trzeba je otworzyć
            // od nowa.
            Err(error) if metered => break Err(error).context("słuchawki są odłączone"),
            Err(_) => 0.0,
        };
        measure(&mut sessions, &current, mix, &link, gauges);
        let effect_before = link.works();
        let playing = sessions.iter().map(|(id, session)| effect::Level {
            session: id,
            route: session.route(&current),
            peak: session.peak,
        });
        link.tick(playing, current.shapes());
        if shown != Some(link.state()) {
            shown = Some(link.state());
            report(Report::Effect(link.state()));
        }
        let before = ducker.gain;
        let voice = gauges.voice.take();
        let duck = ducker.run(voice, current.duck);
        gauges.duck.store(duck.to_bits(), Relaxed);
        if (scan
            || turned
            || duck != before
            || link.works() != effect_before
            || sessions
                .values()
                .any(|s| s.watch.as_ref().is_some_and(Watch::changed)))
            && let Err(error) = apply(
                sessions.values_mut(),
                Some((&current, duck, link.works())),
                &mut ledger,
            )
        {
            // Leave all current levels intact while the journal is busy.
            // A later scan retries the durable checkpoint before any change.
            ngine_core::trace::error("audio journal", format_args!("{error:#}"));
        }
        if ticks.is_multiple_of(500) {
            let keys = sessions
                .values()
                .map(|session| &session.key)
                .collect::<Vec<_>>();
            let rows = ledger.disconnected(&keys);
            if pending.as_ref() != Some(&rows) {
                report(Report::Pending(rows.clone()));
                pending = Some(rows);
            }
        }
        ticks = ticks.wrapping_add(1);
        nap.rest(Duration::from_millis(10));
    };
    gauges.duck.store(1f32.to_bits(), Relaxed);
    gauges.programs.lock().unwrap().clear();
    let returned = apply(sessions.values_mut(), None, &mut ledger);
    result.and(returned)
}

/// Zbiera szczyty programów: do okna i do rozpoznania, że ktoś mówi.
fn measure(
    sessions: &mut HashMap<String, Session>,
    levels: &Direct,
    mix: f32,
    link: &Link,
    gauges: &Gauges,
) {
    let mut programs = gauges.programs.lock().unwrap();
    // Tyle najwyżej dają razem programy, których mierniki mówią prawdę.
    let mut sum = 0.0;
    for session in sessions.values_mut() {
        let peak = session.meter.as_ref();
        session.peak = peak
            .and_then(|m| unsafe { m.GetPeakValue() }.ok())
            .unwrap_or(0.0);
        sum += session.honest();
    }
    for (id, session) in sessions.iter_mut() {
        let peak = session.peak;
        if session.own {
            continue;
        }
        // To poziom sprzed głośności programu.
        let route = session.route(levels);
        let chat = route == Route::Chat;
        let others = (sum - session.honest()).max(0.0);
        let peak = match link.heard(id) {
            Some(peak) => peak,
            None if chat => session.echo.own(peak, mix, others),
            None => peak,
        };
        let slot = programs.entry(session.exe.clone()).or_default();
        *slot = slot.max(peak);
        if !matches!(route, Route::Game | Route::Chat) {
            continue;
        }
        let gain = levels.gain(chat, link.works()).unwrap_or(0.0);
        let shown = [[peak * gain; 2]];
        if chat {
            gauges.chat.note(&shown);
            gauges.voice.note(&shown);
        } else {
            gauges.game.note(&shown);
        }
    }
}

/// Ścisza Grę na czas rozmowy.
struct Ducker {
    gain: f32,
    /// Ile jeszcze kroków po 10 ms trzymać po ostatnim słowie.
    hold: u32,
}

impl Default for Ducker {
    fn default() -> Self {
        Self { gain: 1.0, hold: 0 }
    }
}

impl Ducker {
    /// Szczyt Czatu z ostatnich 10 ms na wzmocnienie Gry.
    fn run(&mut self, voice: f32, level: Option<f32>) -> f32 {
        const LOUD: f32 = 0.006;
        const HOLD: u32 = 60;
        if voice > LOUD {
            self.hold = HOLD;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        let target = level.filter(|_| self.hold > 0).unwrap_or(1.0);
        // W dół w około 0,1 s, z powrotem w około 0,6 s.
        let step = if target < self.gain { 0.1 } else { 0.017 };
        self.gain += (target - self.gain).clamp(-step, step);
        self.gain
    }
}

/// Wywoływane przy starcie, po podłączeniu urządzenia i przez ścieżkę odzyskiwania.
/// Wymaga zainicjalizowanego COM. Blokada uniemożliwia przejęcie działającego miksu.
pub fn review() -> ngine_core::audio_tools::VolumeReview {
    let mut state = Ledger::path()
        .and_then(|path| Ledger::review(&path))
        .unwrap_or_else(|_| ngine_core::audio_tools::VolumeReview {
            failed: true,
            ..Default::default()
        });
    state.check_mic = crate::recovery::pending("mic-review");
    state
}

pub fn resolve(
    choice: ngine_core::audio_tools::VolumeChoice,
    selected: Option<&str>,
) -> Result<()> {
    use ngine_core::audio_tools::VolumeChoice;
    let path = Ledger::path()?;
    match choice {
        VolumeChoice::AcknowledgeMic => Ok(()),
        VolumeChoice::ArchiveBroken => Ledger::archive(&path),
        VolumeChoice::Skip { name, base } => Ledger::open(path)?.resolve(&name, base, |_| Ok(())),
        VolumeChoice::Restore { name, base, output } => {
            anyhow::ensure!(
                Some(output.as_str()) == selected && !name.is_empty(),
                "output changed"
            );
            let mut ledger = Ledger::open(path)?;
            let mut sessions = HashMap::new();
            refresh(&manager(&output)?, &output, &mut sessions, Mode::Identify)?;
            let mut matches = sessions
                .values()
                .filter(|s| !s.own && program_key(&s.exe) == program_key(&name));
            let session = matches.next().context("session unavailable")?;
            anyhow::ensure!(matches.next().is_none(), "ambiguous session");
            anyhow::ensure!(
                !ledger.tracks(&session.key),
                "pending changes for this session"
            );
            ledger.resolve(&name, base, |requested| unsafe {
                session.volume.SetMasterVolume(requested, &CONTEXT)?;
                anyhow::ensure!(
                    ledger::close(session.volume.GetMasterVolume()?, requested),
                    "volume not confirmed"
                );
                Ok(())
            })
        }
    }
}

pub fn recover() -> bool {
    fn attempt() -> Result<bool> {
        let path = Ledger::path()?;
        if path.try_exists()? {
            let mut ledger = Ledger::open(path)?;
            restore(&mut ledger, None);
            ledger.retire_missing(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
            );
            ledger.save()?;
            // Old name-only records can only be used for manual recovery.
            return Ok(!ledger.pending());
        }
        Ok(true)
    }
    match attempt() {
        Ok(settled) => settled,
        Err(error) => {
            ngine_core::trace::error("audio recovery", format_args!("{error:#}"));
            false
        }
    }
}

fn restore(ledger: &mut Ledger, except: Option<&str>) {
    for device in ledger.endpoints() {
        if except == Some(device.as_str()) {
            continue;
        }
        let Ok(manager) = manager(&device) else {
            continue;
        };
        let mut sessions = HashMap::new();
        if refresh(&manager, &device, &mut sessions, Mode::Restore).is_ok()
            && let Err(error) = apply(sessions.values_mut(), None, ledger)
        {
            ngine_core::trace::error("audio recovery", format_args!("{error:#}"));
        }
    }
}

/// Wszystkie zmiany jednego kroku mają wspólny zapis na dysku.
fn apply<'a>(
    sessions: impl Iterator<Item = &'a mut Session>,
    mix: Option<(&Direct, f32, bool)>,
    ledger: &mut Ledger,
) -> Result<()> {
    let mut sessions: Vec<_> = sessions.filter(|s| !s.own).collect();
    let mut updates = Vec::new();
    let unique: Vec<_> = sessions
        .iter()
        .map(|s| {
            sessions
                .iter()
                .filter(|other| other.key.same_session(&s.key))
                .count()
                == 1
        })
        .collect();
    for (session, unique) in sessions.drain(..).zip(unique) {
        let Ok(now) = (unsafe { session.volume.GetMasterVolume() }) else {
            continue;
        };
        session.volume_now = now;
        let manual = session.watch.as_ref().is_some_and(|watch| watch.take(now));
        let gain = mix.and_then(|(levels, duck, effect)| session.gain(levels, duck, effect));
        if let Some(change) = ledger.plan(
            &session.key,
            unique && (mix.is_some() || session.watch.is_none()),
            now,
            manual,
            gain,
        ) {
            updates.push((session, change));
        }
    }
    // Bez poprzedzającego zapisu nie ściszamy nawet jednego programu.
    // Samo oddanie poziomów jest możliwe również po błędzie zapisu.
    let moving = mix.is_some() && !updates.is_empty();
    if moving {
        ledger.step()?;
    }
    for (session, change) in updates {
        unsafe {
            // Operacja dyskowa mogła potrwać. Decyzja użytkownika ma pierwszeństwo.
            let Ok(now) = session.volume.GetMasterVolume() else {
                ledger.cancel_write(&session.key, change);
                continue;
            };
            let manual = session.watch.as_ref().is_some_and(|watch| watch.take(now));
            if now != change.observed || manual {
                ledger.cancel_write(&session.key, change);
                if mix
                    .and_then(|(levels, duck, effect)| session.gain(levels, duck, effect))
                    .is_none()
                {
                    let _ = ledger.plan(&session.key, false, now, true, None);
                }
                session.volume_now = now;
                continue;
            }
            if session
                .volume
                .SetMasterVolume(change.target, &CONTEXT)
                .is_err()
            {
                ledger.cancel_write(&session.key, change);
                continue;
            }
            if let Ok(actual) = session.volume.GetMasterVolume() {
                session.volume_now = actual;
                ledger.confirm(&session.key, actual);
            }
        }
    }
    if moving { ledger.step() } else { ledger.save() }
}

/// Mierniki programów, do diagnostyki.
pub fn meters(device: &str) -> Result<Vec<(String, impl Fn() -> f32)>> {
    let mut sessions = HashMap::new();
    refresh(&manager(device)?, device, &mut sessions, Mode::Read)?;
    let list = sessions
        .into_values()
        .filter_map(|s| Some((s.exe, s.meter?)));
    Ok(list
        .map(|(exe, meter)| (exe, move || unsafe { meter.GetPeakValue() }.unwrap_or(0.0)))
        .collect())
}

/// Programy grające na urządzeniu i ich głośność. Tylko odczyt.
pub fn list(device: &str) -> Result<Vec<(String, f32)>> {
    let manager = manager(device)?;
    let mut sessions = HashMap::new();
    refresh(&manager, device, &mut sessions, Mode::Read)?;
    Ok(sessions
        .into_values()
        .filter(|s| !s.own)
        .filter_map(|s| {
            let volume = unsafe { s.volume.GetMasterVolume() }.ok()?;
            Some((s.exe, volume))
        })
        .collect())
}

fn manager(device: &str) -> Result<IAudioSessionManager2> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        Ok(devices
            .GetDevice(&HSTRING::from(device))
            .context("słuchawki są odłączone")?
            .Activate(CLSCTX_ALL, None)?)
    }
}

impl Session {
    /// Ile program dokłada do miksu. Podsłuch niczego nie dokłada.
    fn honest(&self) -> f32 {
        if self.echo.listens() {
            0.0
        } else {
            self.peak * self.volume_now
        }
    }

    fn route(&self, levels: &Direct) -> Route {
        levels.route(&self.exe, self.own)
    }

    fn gain(&self, levels: &Direct, duck: f32, effect: bool) -> Option<f32> {
        levels.program_gain(&self.exe, self.route(levels), duck, effect)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Read,
    Identify,
    Mix,
    Restore,
}

fn session_id(raw: PWSTR) -> Result<String> {
    let id = unsafe { raw.to_string() };
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast())) };
    let id = id?;
    anyhow::ensure!(!id.is_empty(), "brak identyfikatora sesji audio");
    Ok(id)
}

/// Uzupełnia listę i zwraca strumienie, które właśnie się skończyły.
fn refresh(
    manager: &IAudioSessionManager2,
    device: &str,
    sessions: &mut HashMap<String, Session>,
    mode: Mode,
) -> Result<Vec<Session>> {
    let own = std::process::id();
    let mut present = Vec::new();
    let mut incomplete = false;
    unsafe {
        let list = manager.GetSessionEnumerator()?;
        for index in 0..list.GetCount()? {
            let inspect = (|| -> Result<()> {
                let control: IAudioSessionControl2 = list.GetSession(index)?.cast()?;
                if control.GetState()? == AudioSessionStateExpired {
                    return Ok(());
                }
                let id = session_id(control.GetSessionInstanceIdentifier()?)?;
                present.push(id.clone());
                // Cache kluczowany instancją sesji. PID może zostać ponownie użyty.
                if let std::collections::hash_map::Entry::Vacant(slot) = sessions.entry(id.clone())
                {
                    let process = control.GetProcessId().unwrap_or(0);
                    let exe = if control.IsSystemSoundsSession().0 == 0 {
                        "system".to_string()
                    } else if mode == Mode::Restore {
                        String::new()
                    } else if let Some(name) = process_name(process) {
                        name
                    } else if mode == Mode::Identify {
                        anyhow::bail!("session identity unavailable");
                    } else {
                        return Ok(());
                    };
                    let stable = session_id(control.GetSessionIdentifier()?)?;
                    let key = Key::new(device, &stable, &id);
                    let volume: ISimpleAudioVolume = control.cast()?;
                    let meter = control.cast().ok();
                    let watch = if mode == Mode::Mix && process != own {
                        Some(Watch::new(control, volume.GetMasterVolume()?)?)
                    } else {
                        None
                    };
                    slot.insert(Session {
                        key,
                        watch,
                        volume,
                        meter,
                        peak: 0.0,
                        echo: Echo::default(),
                        volume_now: 1.0,
                        exe,
                        own: process == own,
                    });
                }
                Ok(())
            })();
            if inspect.is_err() {
                // Retain already tracked instances through transient COM failures.
                // They will be rechecked at the next enumeration.
                incomplete = true;
            }
        }
    }
    if incomplete {
        anyhow::ensure!(mode != Mode::Identify, "incomplete session enumeration");
        return Ok(Vec::new());
    }
    let ended = sessions.extract_if(|id, _| !present.contains(id));
    Ok(ended.map(|(_, session)| session).collect())
}

/// Nazwa pliku programu, na przykład `Discord.exe`.
pub fn process_name(process: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..len as usize]);
        Some(path.rsplit('\\').next()?.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_programs_are_recognised() {
        let apps = steelngine_core::config::Channels::default().chat_apps;
        let chat = |exe| assigned(exe, &apps);
        assert!(chat("Discord.exe") && chat("ts3client_win64.exe"));
        assert!(!chat("cs2.exe") && !chat("system"));
    }

    #[test]
    fn unassigned_programs_bypass_both_volume_and_effect() {
        let level = Some(Level {
            gain: 0.5,
            ..Level::default()
        });
        let direct = Direct {
            game: level,
            chat: level,
            chat_apps: vec!["discord.exe".into()],
            game_apps: vec!["cs2".into()],
            volumes: BTreeMap::from([("music".into(), 0.05)]),
            ..Direct::default()
        };
        let gain = |exe| direct.program_gain(exe, direct.route(exe, false), 0.25, true);
        assert_eq!(direct.route("Music.exe", false), Route::Bypass);
        assert_eq!(direct.route("cs2.exe", true), Route::Bypass);
        assert_eq!(gain("Discord.exe"), Some(0.5));
        assert_eq!(gain("cs2.exe"), Some(0.125));
        assert_eq!(gain("Music.exe"), None);
        assert_eq!(gain("system"), None);
        assert_eq!(Direct::default().route("cs2.exe", false), Route::Bypass);
    }

    #[test]
    fn clearing_an_assignment_in_flight_gives_back_the_latest_manual_base() {
        let level = Some(Level {
            gain: 0.5,
            ..Level::default()
        });
        for chat in [false, true] {
            let mut direct = Direct {
                game: level,
                chat: level,
                volumes: BTreeMap::from([("music".into(), 1.0)]),
                ..Direct::default()
            };
            if chat {
                direct.chat_apps.push("music".into());
            } else {
                direct.game_apps.push("music".into());
            }
            let gain =
                |d: &Direct| d.program_gain("music.exe", d.route("music.exe", false), 1.0, true);
            let path = std::env::temp_dir().join(format!(
                "mix-unassign-test-{}-{chat}.json",
                std::process::id()
            ));
            let mut ledger = Ledger::open(path).unwrap();
            let key = Key::new("headphones", "music.exe", "id");
            let commit = |l: &mut Ledger, now, manual, d: &Direct| {
                let change = l.plan(&key, true, now, manual, gain(d));
                let result = change.map_or(now, |c| c.target);
                l.confirm(&key, result);
                result
            };
            assert_eq!(commit(&mut ledger, 1.0, false, &direct), 0.5);
            assert_eq!(commit(&mut ledger, 0.4, true, &direct), 0.4);
            let previous = direct.clone();
            direct.chat_apps.clear();
            direct.game_apps.clear();
            assert_ne!(direct, previous);
            assert_eq!(commit(&mut ledger, 0.4, false, &direct), 0.8);
            assert!(ledger.endpoints().is_empty());
            assert_eq!(commit(&mut ledger, 0.7, true, &direct), 0.7);
            assert_eq!(commit(&mut ledger, 0.7, false, &previous), 0.35);
            assert_eq!(commit(&mut ledger, 0.6, true, &direct), 0.6);
            assert!(ledger.endpoints().is_empty());
        }
    }

    #[test]
    fn game_heard_through_discord_is_not_a_conversation() {
        // Szczyty gry w kolejnych porcjach. Discord widzi czasem inną porcję.
        let game = |n: usize| 0.3 + (n * 37 % 100) as f32 / 400.0;
        let mut echo = Echo::default();
        let shown = |echo: &mut Echo, n: usize, voice: f32| {
            let late = usize::from(n.is_multiple_of(7));
            let mix = game(n) + voice;
            echo.own(game(n - late) + voice, mix, game(n))
        };
        let quiet: Vec<f32> = (1..400).map(|n| shown(&mut echo, n, 0.0)).collect();
        assert!(quiet.iter().skip(20).all(|level| *level == 0.0));
        let heard = (400..450).filter(|n| shown(&mut echo, *n, 0.2) > 0.0);
        assert!(heard.count() > 40);
        // Po rozmowie miernik wraca do zera.
        let after: Vec<f32> = (450..500).map(|n| shown(&mut echo, n, 0.0)).collect();
        assert!(after.iter().skip(10).all(|level| *level == 0.0));
        // Bez gry w tle Discord jest słyszany od razu.
        let mut alone = Echo::default();
        assert_eq!(alone.own(0.4, 0.4, 0.0), 0.4);
    }

    #[test]
    fn game_steps_back_only_while_someone_talks() {
        let mut ducker = Ducker::default();
        let mut run =
            |voice, level, steps| (0..steps).map(|_| ducker.run(voice, level)).last().unwrap();
        assert_eq!(run(0.0, Some(0.3), 50), 1.0);
        assert!((run(0.1, Some(0.3), 10) - 0.3).abs() < 1e-6);
        // Przerwa między słowami jeszcze nie podnosi gry.
        assert!((run(0.0, Some(0.3), 50) - 0.3).abs() < 1e-6);
        assert_eq!(run(0.0, Some(0.3), 80), 1.0);
        assert_eq!(run(0.5, None, 30), 1.0);
    }
}
