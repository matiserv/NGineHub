//! ChatMix bez opóźnienia: programy grają prosto w słuchawki, a silnik zmienia
//! tylko ich głośność w mikserze Windows. Dźwięk przez nas nie przechodzi.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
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
    pub chat_apps: Vec<String>,
    /// Własna głośność programów, według nazwy bez rozszerzenia.
    pub volumes: BTreeMap<String, f32>,
    /// Głośność Gry, gdy ktoś mówi. `None`: nie ściszaj.
    pub duck: Option<f32>,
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

fn is_chat(exe: &str, chat_apps: &[String]) -> bool {
    let key = program_key(exe);
    chat_apps.iter().any(|app| program_key(app) == key)
}

/// Głośności sprzed naszych zmian. Leżą też na dysku, żeby po awarii żaden
/// program nie został ściszony na stałe.
struct Ledger {
    path: PathBuf,
    original: BTreeMap<String, f32>,
}

impl Ledger {
    fn open(path: PathBuf) -> Self {
        let original = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { path, original }
    }

    fn base(&mut self, exe: &str, current: f32) -> f32 {
        if let Some(base) = self.original.get(exe) {
            return *base;
        }
        self.original.insert(exe.into(), current);
        self.save();
        current
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.original) {
            let _ = fs::write(&self.path, text);
        }
    }

    /// Program odzyskał głośność, więc nie trzeba jej już pamiętać.
    fn forget(&mut self, exe: &str) {
        if self.original.remove(exe).is_some() {
            self.save();
        }
    }

    fn close(&mut self) {
        // Reszta to programy, którym nie udało się oddać głośności. Windows
        // pamięta je przyciszone, więc następnym razem trzeba znać prawdę.
        if self.original.is_empty() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct Session {
    volume: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
    peak: f32,
    echo: Echo,
    /// Głośność w mikserze Windows. Miernik programu pokazuje poziom sprzed niej.
    volume_now: f32,
    exe: String,
    /// Dźwięk samego silnika: nie ruszamy go, tylko rozpoznajemy.
    own: bool,
    /// Ostatnia wartość, którą sami ustawiliśmy.
    applied: Option<f32>,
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
    let mut ledger = Ledger::open(std::env::current_exe()?.with_file_name("glosnosci.json"));
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut names = HashMap::new();
    let mut seen = 0;
    let mut current = Direct::default();
    let mut ticks = 0u32;
    let mut known = Vec::new();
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
        let turned = changed.is_some();
        if let Some(new) = changed {
            current = new;
        }
        // Nowych programów szukamy co 100 ms, pokrętło czytamy co 10 ms.
        let scan = ticks.is_multiple_of(10);
        if scan {
            match refresh(&manager, &mut sessions, &mut names) {
                Ok(ended) => give_back(ended, &sessions, &mut ledger),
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
        if scan || turned || duck != before || link.works() != effect_before {
            for session in sessions.values_mut() {
                session.apply(&current, duck, link.works(), &mut ledger);
                if let Ok(volume) = unsafe { session.volume.GetMasterVolume() } {
                    session.volume_now = volume;
                }
            }
        }
        ticks = ticks.wrapping_add(1);
        nap.rest(Duration::from_millis(10));
    };
    gauges.duck.store(1f32.to_bits(), Relaxed);
    gauges.programs.lock().unwrap().clear();
    let ended = sessions.drain().map(|(_, session)| session).collect();
    give_back(ended, &sessions, &mut ledger);
    ledger.close();
    result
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
        let chat = is_chat(&session.exe, &levels.chat_apps);
        let others = (sum - session.honest()).max(0.0);
        let peak = match link.heard(id) {
            Some(peak) => peak,
            None if chat => session.echo.own(peak, mix, others),
            None => peak,
        };
        let slot = programs.entry(session.exe.clone()).or_default();
        *slot = slot.max(peak);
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

/// Przywraca głośność. Windows zapamiętuje ją dla każdego programu, dlatego
/// robimy to także wtedy, gdy program właśnie się zamknął.
fn give_back(ended: Vec<Session>, live: &HashMap<String, Session>, ledger: &mut Ledger) {
    let mut returned = BTreeMap::new();
    for mut session in ended {
        let done = session.apply(&Direct::default(), 1.0, false, ledger);
        *returned.entry(session.exe).or_insert(true) &= done;
    }
    for (exe, done) in returned {
        // Program może mieć kilka strumieni i dalej grać innym.
        if done && !live.values().any(|session| session.exe == exe) {
            ledger.forget(&exe);
        }
    }
}

/// Mierniki programów, do diagnostyki.
pub fn meters(device: &str) -> Result<Vec<(String, impl Fn() -> f32)>> {
    let (mut sessions, mut names) = Default::default();
    refresh(&manager(device)?, &mut sessions, &mut names)?;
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
    let (mut sessions, mut names) = Default::default();
    refresh(&manager, &mut sessions, &mut names)?;
    sessions
        .into_values()
        .filter(|s| !s.own)
        .map(|s| {
            let volume = unsafe { s.volume.GetMasterVolume()? };
            Ok((s.exe, volume))
        })
        .collect()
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
        match is_chat(&self.exe, &levels.chat_apps) {
            _ if self.own => Route::Bypass,
            true => Route::Chat,
            false => Route::Game,
        }
    }

    /// `false`, gdy Windows nie przyjął zmiany.
    fn apply(&mut self, levels: &Direct, duck: f32, effect: bool, ledger: &mut Ledger) -> bool {
        if self.own {
            return true;
        }
        let chat = is_chat(&self.exe, &levels.chat_apps);
        let duck = if chat { 1.0 } else { duck };
        let gain = levels.gain(chat, effect).map(|gain| gain * duck);
        let own = levels.volumes.get(&program_key(&self.exe));
        let gain = gain.map(|gain| gain * own.map_or(1.0, |volume| taper(*volume)));
        unsafe {
            let Ok(now) = self.volume.GetMasterVolume() else {
                return false;
            };
            // Ktoś przesunął suwak w mikserze Windows, więc to jest nowy punkt
            // odniesienia.
            if let Some(applied) = self.applied
                && (now - applied).abs() > 0.01
                && let Some(gain) = gain
                && gain > 0.05
            {
                ledger
                    .original
                    .insert(self.exe.clone(), (now / gain).min(1.0));
                ledger.save();
            }
            let target = match gain {
                Some(gain) => ledger.base(&self.exe, now) * gain.clamp(0.0, 1.0),
                None => match ledger.original.get(&self.exe) {
                    Some(base) => *base,
                    None => return true,
                },
            };
            if (now - target).abs() > 0.001
                && self
                    .volume
                    .SetMasterVolume(target, std::ptr::null())
                    .is_err()
            {
                return false;
            }
            self.applied = gain.map(|_| target);
            true
        }
    }
}

/// Uzupełnia listę i zwraca strumienie, które właśnie się skończyły.
fn refresh(
    manager: &IAudioSessionManager2,
    sessions: &mut HashMap<String, Session>,
    names: &mut HashMap<u32, String>,
) -> Result<Vec<Session>> {
    let own = std::process::id();
    let mut present = Vec::new();
    unsafe {
        let list = manager.GetSessionEnumerator()?;
        for index in 0..list.GetCount()? {
            let control: IAudioSessionControl2 = list.GetSession(index)?.cast()?;
            let process = control.GetProcessId().unwrap_or(0);
            if control.GetState()? == AudioSessionStateExpired {
                continue;
            }
            // Dźwięki systemowe należą do Gry, ale nie mają programu.
            let exe = if control.IsSystemSoundsSession().0 == 0 {
                "system".to_string()
            } else {
                match names.get(&process) {
                    Some(name) => name.clone(),
                    None => {
                        let Some(name) = process_name(process) else {
                            continue;
                        };
                        names.insert(process, name.clone());
                        name
                    }
                }
            };
            let raw = control.GetSessionInstanceIdentifier()?;
            let id = raw.to_string()?;
            windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast()));
            present.push(id.clone());
            if let std::collections::hash_map::Entry::Vacant(slot) = sessions.entry(id) {
                slot.insert(Session {
                    volume: control.cast()?,
                    meter: control.cast().ok(),
                    peak: 0.0,
                    echo: Echo::default(),
                    volume_now: 1.0,
                    exe,
                    own: process == own,
                    applied: None,
                });
            }
        }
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
        let chat = |exe| is_chat(exe, &apps);
        assert!(chat("Discord.exe") && chat("ts3client_win64.exe"));
        assert!(!chat("cs2.exe") && !chat("system"));
    }

    #[test]
    fn game_heard_through_discord_is_not_a_conversation() {
        // Szczyty gry w kolejnych porcjach. Discord widzi czasem inną porcję.
        let game = |n: usize| 0.3 + (n * 37 % 100) as f32 / 400.0;
        let mut echo = Echo::default();
        let shown = |echo: &mut Echo, n: usize, voice: f32| {
            let late = usize::from(n % 7 == 0);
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

    #[test]
    fn volumes_survive_a_crash() {
        let path =
            std::env::temp_dir().join(format!("steelngine-test-{}.json", std::process::id()));
        let mut ledger = Ledger::open(path.clone());
        assert_eq!(ledger.base("gra.exe", 0.8), 0.8);
        // Awaria: księga nie została zamknięta, a gra jest już ściszona.
        drop(ledger);
        let mut ledger = Ledger::open(path.clone());
        assert_eq!(ledger.base("gra.exe", 0.1), 0.8);
        // Nieoddana głośność przeżywa zamknięcie, a oddana znika.
        ledger.close();
        assert!(path.exists());
        ledger.forget("gra.exe");
        ledger.close();
        assert!(!path.exists());
    }
}
