//! Wspólny profil, zegar i próbkowanie kolorów dla integracji.
use super::{Point, RIPPLE_LIFETIME, wave_on};
use crate::config::{Axis, Effect, Lighting, Palette, Rgb};
use crate::game;
use crate::keys::KEYS;
use crate::layout::{Element, Layout, LayoutCache};
use crate::moment::Spark;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Profil jest nakładką na czas synchronizacji. Ustawienia poszczególnych
/// urządzeń zostają w ich własnych profilach, także po restarcie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    #[default]
    Desk,
    Wave,
    Breathe,
    Solid,
    Audio,
    Rainbow,
    Sweep,
    Game,
    /// Wzór współdzielony z edytorem klawiatury.
    Effect(Effect),
}

impl SyncMode {
    pub fn animated(self) -> bool {
        !matches!(self, Self::Solid | Self::Effect(Effect::Gradient))
    }

    pub fn audio(self) -> bool {
        matches!(
            self,
            Self::Audio | Self::Effect(Effect::Volume | Effect::Sparks)
        )
    }

    pub fn reactive(self) -> bool {
        matches!(
            self,
            Self::Desk | Self::Effect(Effect::Cross | Effect::Reactive)
        )
    }

    /// Jeden katalog dla galerii i walidacji. Widmo i bas wymagają pasm,
    /// których miernik głośności Windows nie dostarcza.
    pub fn from_effect(effect: Effect) -> Option<Self> {
        Some(match effect {
            Effect::Solid => Self::Solid,
            Effect::Breathe => Self::Breathe,
            Effect::Rainbow => Self::Rainbow,
            Effect::Scanner => Self::Sweep,
            Effect::Desk => Self::Desk,
            Effect::Device
            | Effect::Off
            | Effect::Typing
            | Effect::Ripple
            | Effect::Usage
            | Effect::Spectrum
            | Effect::Bands
            | Effect::Pulse
            | Effect::Beats => return None,
            _ => Self::Effect(effect),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncProfile {
    pub enabled: bool,
    /// Niezależna zgoda na przekazywanie kolorów do OpenRGB.
    pub pc: bool,
    pub mode: SyncMode,
    pub color: Rgb,
    pub accent: Rgb,
    pub background: Rgb,
    pub palette: Palette,
    pub axis: Axis,
    pub reverse: bool,
    pub size: f32,
    pub brightness: f32,
    pub speed: f32,
}

impl Default for SyncProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            pc: false,
            mode: SyncMode::Desk,
            color: Rgb(255, 80, 40),
            accent: Rgb(60, 135, 255),
            background: Rgb::default(),
            palette: Palette::Own,
            axis: Axis::Across,
            reverse: false,
            size: 0.5,
            brightness: 0.7,
            speed: 0.4,
        }
    }
}

fn path(name: &str) -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|root| root.is_absolute())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(local.join("NGineHub").join(name))
}

fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    temp.write_all(bytes)?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

impl SyncProfile {
    pub fn load() -> io::Result<Self> {
        Self::read(&path("desk.json")?)
    }

    fn read(path: &Path) -> io::Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        if bytes.len() > 4096 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let profile: Self = serde_json::from_slice(&bytes)?;
        profile.validate()?;
        Ok(profile)
    }

    fn validate(&self) -> io::Result<()> {
        if let SyncMode::Effect(effect) = self.mode
            && SyncMode::from_effect(effect) != Some(self.mode)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if [self.brightness, self.speed, self.size]
            .iter()
            .any(|v| !(0.0..=1.0).contains(v))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    pub fn save(&self) -> io::Result<()> {
        self.validate()?;
        replace(&path("desk.json")?, &serde_json::to_vec_pretty(self)?)
    }
}

/// 40% odpowiada zwykłemu tempu. Skrajne pozycje suwaka dają 0,4× i 1,75×.
pub fn speed_factor(speed: f32) -> f32 {
    let speed = speed.clamp(0.0, 1.0);
    if speed <= 0.4 {
        0.4 + 1.5 * speed
    } else {
        1.0 + 1.25 * (speed - 0.4)
    }
}

/// Wspólny znacznik czasu dla oddzielnych procesów. Przez plik przechodzi
/// tylko polecenie testu W, nigdy informacje o naciskanych klawiszach.
pub fn test_wave() -> io::Result<()> {
    // Dajemy uruchomionym silnikom czas na odebranie testu przed startem.
    let start = unix_millis() + 300;
    replace(&path("desk-preview")?, &start.to_le_bytes())
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn uptime() -> u64 {
    #[cfg(windows)]
    unsafe {
        windows::Win32::System::SystemInformation::GetTickCount64()
    }
    #[cfg(not(windows))]
    unix_millis()
}

/// Sprawdzenie profilu odbywa się poza pętlą liczącą kolory diod.
#[derive(Default)]
pub struct ProfileCache {
    profile: SyncProfile,
    last: Option<Instant>,
    stamp: Option<(SystemTime, u64)>,
}

impl ProfileCache {
    pub fn current(&mut self) -> SyncProfile {
        if self
            .last
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
        {
            self.last = Some(Instant::now());
            if path("desk.json")
                .and_then(|path| self.refresh(&path))
                .is_err()
            {
                // Po usunięciu lub uszkodzeniu profilu wraca sterowanie lokalne.
                self.profile = SyncProfile::default();
                self.stamp = None;
            }
        }
        self.profile
    }

    fn refresh(&mut self, path: &Path) -> io::Result<()> {
        let metadata = std::fs::metadata(path)?;
        let stamp = (metadata.modified()?, metadata.len());
        if self.stamp != Some(stamp) {
            self.profile = SyncProfile::read(path)?;
            self.stamp = Some(stamp);
        }
        Ok(())
    }
}

/// Ta sama próbka koloru w Steel, Hyper i OpenRGB bez zależności od
/// częstotliwości raportów ani kolejności uruchamiania integracji.
#[derive(Debug)]
pub struct SyncFrame {
    pub profile: SyncProfile,
    pub layout: Layout,
    pub events: Vec<Spark>,
    phase: f32,
    audio: f32,
    game: Option<f32>,
    pattern: Option<Lighting>,
    seconds: f32,
}

impl SyncFrame {
    pub fn new(profile: SyncProfile, layout: Layout, mut events: Vec<Spark>, millis: u64) -> Self {
        let factor = speed_factor(profile.speed);
        for event in &mut events {
            event.age *= factor;
        }
        events.retain(|event| (0.0..RIPPLE_LIFETIME).contains(&event.age));
        // Najpierw redukujemy czas do okresu na f64. Faza pozostaje płynna
        // także wtedy, gdy komputer działa od wielu dni.
        let phase = (millis as f64 * factor as f64 / 6000.0).fract() as f32;
        // Podgląd nie otwiera urządzenia audio. Zegar podstawia pomiar
        // w miejsce tej przykładowej obwiedni podczas rzeczywistej pracy.
        let audio = if profile.mode.audio() {
            0.9 * (1.0 - (phase * 8.0).fract()).powi(2)
        } else {
            0.0
        };
        let pattern = match profile.mode {
            SyncMode::Effect(effect) if !profile.mode.reactive() => {
                let light = Lighting {
                    effect,
                    color: profile.color,
                    accent: profile.accent,
                    background: profile.background,
                    brightness: profile.brightness,
                    speed: profile.speed,
                    palette: profile.palette,
                    axis: profile.axis,
                    reverse: profile.reverse,
                    size: profile.size,
                };
                Some(light)
            }
            _ => None,
        };
        let seconds = (millis % 3_600_000) as f32 * 0.001;
        Self {
            profile,
            layout,
            events,
            phase,
            seconds,
            audio,
            game: None,
            pattern,
        }
    }

    pub fn with_game_level(mut self, level: Option<f32>) -> Self {
        self.game = level.map(|v| v.clamp(0., 1.));
        self
    }

    pub fn color(&self, element: Element, position: f32) -> Rgb {
        self.at(self.layout.strip(element, position))
    }

    pub fn instance_color(&self, element: Element, id: Option<&str>, position: f32) -> Rgb {
        self.at(self.layout.instance_strip(element, id, position))
    }

    pub fn instance_point(&self, element: Element, id: Option<&str>, u: f32, v: f32) -> Rgb {
        self.at(self.layout.instance_point(element, id, u, v))
    }

    pub fn at(&self, at: Point) -> Rgb {
        if let Some(light) = &self.pattern {
            return crate::effects::desktop(light, at, self.seconds, self.audio);
        }
        let profile = self.profile;
        let color = profile.color;
        let background = profile.background;
        let fade = |level: f32| {
            if background == Rgb::default() {
                color.scale(0.04 + level * 0.96)
            } else {
                background.mix(color, level)
            }
        };
        let phase = if profile.reverse {
            -self.phase
        } else {
            self.phase
        };
        let pulse = |offset: f32| {
            let angle = std::f32::consts::TAU * (phase - offset);
            fade(0.5 - 0.5 * angle.cos())
        };
        let along = || crate::effects::desktop_axis(at, profile.axis);
        match profile.mode {
            SyncMode::Solid => color,
            SyncMode::Breathe => pulse(0.0),
            SyncMode::Wave => pulse(along()),
            SyncMode::Desk => wave_on(&self.layout, at, &self.events, color, background),
            SyncMode::Audio => fade(self.audio),
            SyncMode::Rainbow => Rgb::hue(phase - along()).over(background),
            SyncMode::Sweep => {
                let center = 1.0 - (self.phase * 2.0 - 1.0).abs();
                let distance = (along() - center).abs();
                fade((1.0 - distance / (0.18 * (0.5 + profile.size))).max(0.0))
            }
            SyncMode::Game => self.game.map_or(background, |level| {
                let fill = ((level - along()) * 40. + 0.5).clamp(0., 1.);
                background.mix(color.mix(profile.accent, level), fill)
            }),
            SyncMode::Effect(Effect::Reactive) => {
                let strength = self
                    .events
                    .iter()
                    .map(|e| 1. - e.age * 1.4)
                    .fold(0., f32::max);
                fade(strength)
            }
            SyncMode::Effect(Effect::Cross) => {
                let strength = self
                    .events
                    .iter()
                    .map(|event| {
                        let origin = self.layout.keyboard(event.x, event.y);
                        let dx = (origin.x - at.x).abs();
                        let dy = (origin.y - at.y).abs();
                        let front = (dx.max(dy) - event.age * super::WAVE_SPEED).abs();
                        (1. - dx.min(dy) / 3.).max(0.) * (1. - front / 4.).max(0.)
                    })
                    .fold(0., f32::max);
                fade(strength)
            }
            SyncMode::Effect(_) => unreachable!("sampled by the desktop renderer"),
        }
        .scale(profile.brightness)
    }
}

#[derive(Default)]
pub struct SyncClock {
    profile: ProfileCache,
    layout: LayoutCache,
    input: Option<Arc<Mutex<Presses>>>,
    audio: AudioEnvelope,
}

#[derive(Default)]
struct AudioEnvelope {
    last: u64,
    level: f32,
}

impl AudioEnvelope {
    fn update(&mut self, now: u64, peak: f32, speed: f32) -> f32 {
        let dt = now.saturating_sub(self.last) as f32 * 0.001;
        self.last = now;
        // Natychmiastowy atak. Zanik liczymy z czasu, niezależnie od FPS.
        let tail = self.level * (-dt * 4.0 * speed_factor(speed)).exp();
        self.level = peak.clamp(0.0, 1.0).sqrt().max(tail);
        self.level
    }
}

impl SyncClock {
    pub fn frame(&mut self) -> Option<SyncFrame> {
        self.frame_if(|_| true)
    }

    pub fn frame_if(&mut self, accepts: impl FnOnce(&Layout) -> bool) -> Option<SyncFrame> {
        let profile = self.profile.current();
        if !profile.enabled || !accepts(self.layout.current()) {
            self.input = None;
            self.audio = AudioEnvelope::default();
            return None;
        }
        Some(self.frame_for(profile))
    }

    /// Dla integracji, która już zna profil i steruje kilkoma urządzeniami.
    pub fn frame_for(&mut self, profile: SyncProfile) -> SyncFrame {
        let now = uptime();
        let events = if profile.mode.reactive()
            && profile.brightness > 0.0
            && self.layout.current().includes(Element::Keyboard, None)
        {
            let input = self.input.get_or_insert_with(Presses::shared);
            input.lock().unwrap().events(now)
        } else {
            self.input = None;
            Vec::new()
        };
        let mut frame = SyncFrame::new(profile, self.layout.current().clone(), events, now);
        if profile.mode.audio() && profile.brightness > 0.0 {
            let peak = crate::audio::peak().unwrap_or_default();
            frame.audio = self.audio.update(now, peak, profile.speed);
        } else {
            self.audio = AudioEnvelope::default();
        }
        if profile.mode == SyncMode::Game {
            frame.game = game::current().level();
        }
        frame
    }
}

struct Press {
    millis: u64,
    x: f32,
    y: f32,
}

/// Jeden skan w procesie. Silniki w osobnych procesach odnoszą wiek
/// impulsu do znacznika ostatniego wejścia z Windows.
struct Presses {
    down: [bool; KEYS.len()],
    recent: Vec<Press>,
    last_scan: Option<u64>,
    activity: Option<u32>,
    preview_check: Option<u64>,
    preview_at: Option<u64>,
}

impl Presses {
    fn shared() -> Arc<Mutex<Self>> {
        static INPUT: Mutex<Weak<Mutex<Presses>>> = Mutex::new(Weak::new());
        let mut current = INPUT.lock().unwrap();
        if let Some(input) = current.upgrade() {
            return input;
        }
        let input = Arc::new(Mutex::new(Self {
            down: [false; KEYS.len()],
            recent: Vec::new(),
            last_scan: None,
            activity: None,
            preview_check: None,
            preview_at: None,
        }));
        *current = Arc::downgrade(&input);
        input
    }

    fn events(&mut self, now: u64) -> Vec<Spark> {
        if self
            .last_scan
            .is_none_or(|last| now.saturating_sub(last) >= 12)
        {
            self.last_scan = Some(now);
            self.scan(now);
        }
        if self
            .preview_check
            .is_none_or(|last| now.saturating_sub(last) >= 150)
        {
            self.preview_check = Some(now);
            self.preview_at = Self::preview(now);
        }
        let mut events = Vec::new();
        let lifetime = (RIPPLE_LIFETIME / speed_factor(0.0) * 1000.0) as u64;
        self.recent
            .retain(|p| now.saturating_sub(p.millis) < lifetime);
        for press in &self.recent {
            events.push(Spark {
                x: press.x,
                y: press.y,
                age: now.saturating_sub(press.millis) as f32 * 0.001,
                seed: 0,
            });
        }
        if let Some(start) = self.preview_at
            && let Some(age) = now.checked_sub(start).filter(|age| *age < lifetime)
        {
            events.push(Spark {
                x: 3.0,
                y: 2.0,
                age: age as f32 * 0.001,
                seed: 0,
            });
        }
        events
    }

    fn preview(now: u64) -> Option<u64> {
        let mut bytes = [0; 8];
        File::open(path("desk-preview").ok()?)
            .ok()?
            .read_exact(&mut bytes)
            .ok()?;
        let delta = u64::from_le_bytes(bytes) as i128 - unix_millis() as i128;
        (-7000..=500)
            .contains(&delta)
            .then(|| now.saturating_add_signed(delta as i64))
    }

    #[cfg(windows)]
    fn scan(&mut self, now: u64) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO,
        };
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let tick = unsafe { GetLastInputInfo(&mut info) }
            .as_bool()
            .then_some(info.dwTime);
        if tick.is_some() && self.activity == tick {
            return;
        }
        self.activity = tick;
        // dwTime jest 32-bitowe. Krótki, ograniczony odstęp działa też po przepełnieniu.
        let delay = tick
            .map(|at| (now as u32).wrapping_sub(at))
            .filter(|n| *n <= 100)
            .unwrap_or(0);
        let millis = now.saturating_sub(delay as u64);
        for (key, held) in KEYS.iter().zip(&mut self.down) {
            let down = key.vk != 0 && unsafe { GetAsyncKeyState(key.vk as i32) } < 0;
            if down && !*held {
                self.recent.push(Press {
                    millis,
                    x: key.x,
                    y: key.row as f32,
                });
            }
            *held = down;
        }
        self.recent.drain(..self.recent.len().saturating_sub(48));
    }

    #[cfg(not(windows))]
    fn scan(&mut self, _now: u64) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::WIDTH;

    fn profile(mode: SyncMode) -> SyncProfile {
        SyncProfile {
            enabled: true,
            mode,
            color: Rgb(255, 0, 0),
            brightness: 1.0,
            ..Default::default()
        }
    }

    #[test]
    fn profile_is_opt_in_atomic_and_validated() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("desk.json");
        let disabled = SyncProfile::read(&file).unwrap();
        assert!(!disabled.enabled && !disabled.pc);
        for mode in [SyncMode::Desk, SyncMode::Audio, SyncMode::Sweep] {
            let source = profile(mode);
            replace(&file, &serde_json::to_vec(&source).unwrap()).unwrap();
            assert_eq!(SyncProfile::read(&file).unwrap(), source);
        }
        replace(&file, br#"{"enabled":true,"brightness":1.1}"#).unwrap();
        assert!(SyncProfile::read(&file).is_err());
        replace(&file, &[b' '; 4097]).unwrap();
        assert!(SyncProfile::read(&file).is_err());
    }

    #[test]
    fn desk_applies_speed_to_the_front_and_its_lifetime() {
        let at = Point { x: 0.0, y: 0.0 };
        let mut layout = Layout::default();
        layout.move_to(Element::Keyboard, 0.0, 0.0);
        let sample = |speed, age| {
            let mut profile = profile(SyncMode::Desk);
            profile.speed = speed;
            let press = Spark {
                x: 0.0,
                y: 0.0,
                age,
                seed: 1,
            };
            SyncFrame::new(profile, layout.clone(), vec![press], 0)
        };
        let first = sample(0.4, 0.0);
        assert_eq!(
            first.at(first.layout.keyboard(at.x, at.y)),
            first.profile.color
        );
        assert_eq!(sample(0.4, 1.0).events[0].age, 1.0);
        assert_eq!(sample(1.0, 1.0).events[0].age, 1.75);
        assert!(sample(1.0, 2.0).events.is_empty());
        assert_eq!(sample(0.0, 5.0).events[0].age, 2.0);
    }

    #[test]
    fn sweep_turns_at_the_edge_and_long_uptime_preserves_the_phase() {
        let sample = |millis, x| {
            SyncFrame::new(profile(SyncMode::Sweep), Layout::default(), vec![], millis)
                .at(Point { x, y: 0.0 })
                .0
        };
        let start = 6_000_000_000;
        assert_eq!(sample(start, 0.0), 255);
        assert_eq!(sample(start + 3000, WIDTH), 255);
        assert_eq!(sample(start + 4500, WIDTH / 2.0), 255);
        assert_eq!(sample(start + 6000, 0.0), 255);
        assert!(sample(start + 6000, WIDTH) < 20);
    }

    #[test]
    fn background_game_meter_and_silence_use_the_same_brightness() {
        let low = Point { x: 1., y: 1. };
        let high = Point {
            x: WIDTH - 1.,
            y: 1.,
        };
        for mode in [
            SyncMode::Audio,
            SyncMode::Desk,
            SyncMode::Game,
            SyncMode::Breathe,
            SyncMode::Effect(Effect::Volume),
            SyncMode::Effect(Effect::Reactive),
        ] {
            let profile = SyncProfile {
                background: Rgb(0, 0, 100),
                brightness: 0.5,
                ..profile(mode)
            };
            let mut frame = SyncFrame::new(profile, Layout::default(), vec![], 0);
            frame.audio = 0.;
            assert_eq!(frame.at(low), Rgb(0, 0, 50), "{mode:?}");
            if mode == SyncMode::Game {
                let game = frame.with_game_level(Some(0.5));
                assert_ne!(game.at(low), Rgb(0, 0, 50));
                assert_eq!(game.at(high), Rgb(0, 0, 50));
            }
        }
    }

    #[test]
    fn old_profiles_load_and_unsupported_patterns_are_rejected() {
        let old: SyncProfile =
            serde_json::from_str(r#"{"enabled":true,"mode":"wave","brightness":0.85}"#).unwrap();
        assert_eq!(old.background, Rgb::default());
        assert_eq!(old.mode, SyncMode::Wave);
        assert!(
            profile(SyncMode::Effect(Effect::Device))
                .validate()
                .is_err()
        );
        assert!(SyncProfile { size: 2., ..old }.validate().is_err());
    }

    #[test]
    fn shared_patterns_round_trip_and_sample_stable_map_coordinates() {
        for effect in Effect::GROUPS
            .iter()
            .flat_map(|(_, group)| group.iter().map(|(e, _)| *e))
        {
            let Some(mode) = SyncMode::from_effect(effect) else {
                continue;
            };
            let profile = profile(mode);
            profile.validate().unwrap();
            let saved = serde_json::to_string(&profile).unwrap();
            assert_eq!(
                serde_json::from_str::<SyncProfile>(&saved).unwrap(),
                profile
            );
            let mut layout = Layout::default();
            layout.move_to(Element::Keyboard, 28., 24.);
            layout.move_to(Element::Mouse, 28., 24.);
            let frame = SyncFrame::new(profile, layout, vec![], 2_500_000_123);
            assert_eq!(
                frame.instance_point(Element::Keyboard, None, 0.5, 0.5),
                frame.instance_point(Element::Mouse, None, 0.5, 0.5),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn audio_attack_is_immediate_and_decay_is_independent_of_fps() {
        let mut fast = AudioEnvelope::default();
        let mut slow = AudioEnvelope::default();
        assert_eq!(fast.update(10, 1.0, 0.4), 1.0);
        slow.update(10, 1.0, 0.4);
        fast.update(60, 0.0, 0.4);
        let faded = fast.update(110, 0.0, 0.4);
        assert!((0.6..0.7).contains(&faded));
        assert!((faded - slow.update(110, 0.0, 0.4)).abs() < 0.0001);
        assert_eq!(fast.update(111, 1.0, 0.4), 1.0);
    }
}
