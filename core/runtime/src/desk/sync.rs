//! Wspólny profil, zegar i próbkowanie kolorów dla integracji.
use super::{
    Ambient, Backdrop, DeskInput, Impact, Impulse, Point, RIPPLE_LIFETIME, Route, ripple,
    route::Lane,
    script::{self, MAX_KNOBS, Script},
};
use crate::config::{Axis, Effect, Lighting, Palette, Rgb, Tint};
use crate::effects::{Brush, desktop_axis};
use crate::game;
use crate::layout::{Element, Layout, LayoutCache, Placement, WIDTH};
use crate::moment::Spark;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Profil jest nakładką na czas synchronizacji. Ustawienia poszczególnych
/// urządzeń zostają w ich własnych profilach, także po restarcie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    Desk,
    Wave,
    Breathe,
    Solid,
    Audio,
    Rainbow,
    Sweep,
    Game,
    Image,
    Ambient(Ambient),
    Impact(Impact),
    /// Własny skrypt użytkownika, wskazany skrótem treści.
    Script(Script),
    /// Wzór współdzielony z edytorem klawiatury.
    Effect(Effect),
}

impl Default for SyncMode {
    fn default() -> Self {
        if ngine_platform::CAPABILITIES.key_events {
            Self::Desk
        } else {
            Self::Rainbow
        }
    }
}

impl SyncMode {
    pub fn animated(self) -> bool {
        match self {
            Self::Script(script) => script.animated(),
            _ => !matches!(self, Self::Solid | Self::Effect(Effect::Gradient)),
        }
    }

    pub fn audio(self) -> bool {
        match self {
            Self::Ambient(pattern) => pattern.audio(),
            Self::Script(script) => script.audio,
            _ => matches!(
                self,
                Self::Audio | Self::Effect(Effect::Volume | Effect::Sparks)
            ),
        }
    }

    pub fn reactive(self) -> bool {
        match self {
            Self::Script(script) => script.presses,
            _ => matches!(
                self,
                Self::Desk | Self::Impact(_) | Self::Effect(Effect::Cross | Effect::Reactive)
            ),
        }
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
    /// Mały plik klatek wybrany w edytorze. Oryginalna ścieżka pozostaje prywatna.
    pub image_id: u64,
    pub screen: bool,
    /// Suwaki i przełączniki zadeklarowane przez skrypt, każdy od 0 do 1.
    pub knobs: [f32; MAX_KNOBS],
    pub color: Rgb,
    pub accent: Rgb,
    pub background: Rgb,
    pub backdrop: Backdrop,
    pub background_accent: Rgb,
    pub background_brightness: f32,
    pub background_speed: f32,
    pub palette: Palette,
    pub tint: Tint,
    pub axis: Axis,
    pub reverse: bool,
    pub size: f32,
    pub route: Route,
    /// Udział efektu na tle. Jasność pozostaje wspólna dla obu warstw.
    pub intensity: f32,
    pub brightness: f32,
    pub speed: f32,
}

impl Default for SyncProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            pc: false,
            mode: SyncMode::default(),
            image_id: 0,
            screen: false,
            knobs: [0.; MAX_KNOBS],
            color: Rgb(255, 80, 40),
            accent: Rgb(60, 135, 255),
            background: Rgb::default(),
            backdrop: Backdrop::Still,
            background_accent: Rgb(40, 100, 240),
            background_brightness: 1.0,
            background_speed: 0.3,
            palette: Palette::Own,
            tint: Tint::Original,
            axis: Axis::Across,
            reverse: false,
            size: 0.5,
            route: Route::default(),
            intensity: 1.0,
            brightness: 0.7,
            speed: 0.4,
        }
    }
}

pub(super) fn path(name: &str) -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join(name))
}

pub(super) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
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

    pub(crate) fn read(path: &Path) -> io::Result<Self> {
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

    pub fn animated(&self) -> bool {
        self.mode.animated()
            || (self.mode != SyncMode::Solid
                && self.backdrop.animated()
                && self.background_brightness > 0.)
    }

    pub(crate) fn valid_group_effect(&self) -> bool {
        !matches!(self.mode, SyncMode::Image | SyncMode::Script(_)) && self.validate().is_ok()
    }

    pub(super) fn validate(&self) -> io::Result<()> {
        if let SyncMode::Effect(effect) = self.mode
            && SyncMode::from_effect(effect) != Some(self.mode)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !self.route.valid()
            || matches!(self.mode, SyncMode::Script(script) if script.id == 0)
            || [
                self.intensity,
                self.brightness,
                self.speed,
                self.size,
                self.background_speed,
                self.background_brightness,
            ]
            .iter()
            .chain(&self.knobs)
            .any(|v| !(0.0..=1.0).contains(v))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    /// Zapis bez edytora, na przykład zapamiętanego wyglądu.
    pub fn save(&self) -> io::Result<()> {
        let dir = path("")?;
        let _lock = super::media::desk_lock(&dir)?;
        self.save_in(&dir)
    }

    pub(crate) fn save_in(&self, dir: &Path) -> io::Result<()> {
        if let SyncMode::Script(script) = self.mode {
            script.restore(dir);
        }
        self.save_to(&dir.join("desk.json"))
    }

    pub(super) fn save_to(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        replace(path, &serde_json::to_vec_pretty(self)?)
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
    super::input::test("desk-preview")
}

pub(super) fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(super) use ngine_platform::uptime;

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
    pub events: Vec<Impulse>,
    phase: f32,
    audio: f32,
    game: Option<f32>,
    image: Option<super::media::ImageFrame>,
    pattern: Option<Brush<'static>>,
    tone: Tone,
    lane: Option<Lane>,
    paths: Vec<Lane>,
    seconds: f32,
    layers: Vec<SyncFrame>,
}

impl SyncFrame {
    pub fn new(profile: SyncProfile, layout: Layout, events: Vec<Spark>, millis: u64) -> Self {
        let events = events.iter().map(|e| Impulse::key(&layout, e)).collect();
        Self::from_impulses(profile, layout, events, millis)
    }

    pub fn from_impulses(
        profile: SyncProfile,
        layout: Layout,
        events: Vec<Impulse>,
        millis: u64,
    ) -> Self {
        let mut frame = Self::empty(profile, layout.clone());
        frame.events = events;
        frame.fill(profile, layout, millis);
        frame
    }

    /// Następna klatka w buforach tej.
    pub fn renew(
        &mut self,
        profile: SyncProfile,
        layout: Layout,
        events: impl IntoIterator<Item = Impulse>,
        millis: u64,
    ) {
        self.events.clear();
        self.events.extend(events);
        self.fill(profile, layout, millis);
    }

    fn empty(profile: SyncProfile, layout: Layout) -> Self {
        Self {
            profile,
            layout,
            events: Vec::new(),
            phase: 0.,
            audio: 0.,
            game: None,
            image: None,
            pattern: None,
            tone: Tone::new(profile, 0., 0.),
            lane: None,
            paths: Vec::new(),
            seconds: 0.,
            layers: Vec::new(),
        }
    }

    /// Liczy klatkę od nowa w tych samych buforach. Impulsy z nieprzeliczonym
    /// wiekiem czekają już w `events`.
    fn fill(&mut self, profile: SyncProfile, layout: Layout, millis: u64) {
        // Każda grupa ma własną fazę i tempo starzenia impulsów. Wspólne
        // są pomiar czasu, pozycje i zgody na sterowanie urządzeniami.
        self.layers.truncate(layout.effects().count());
        for (i, effect) in layout.effects().enumerate() {
            let group = SyncProfile {
                enabled: profile.enabled,
                pc: profile.pc,
                ..*effect
            };
            if i == self.layers.len() {
                self.layers.push(Self::empty(group, layout.clone()));
            }
            let layer = &mut self.layers[i];
            layer.events.clear();
            if group.mode.reactive() {
                layer.events.extend_from_slice(&self.events);
            }
            layer.prepare(group, layout.clone(), millis);
        }
        self.prepare(profile, layout, millis);
    }

    fn prepare(&mut self, profile: SyncProfile, layout: Layout, millis: u64) {
        let factor = speed_factor(profile.speed);
        self.events.retain_mut(|event| {
            event.age *= factor;
            (0.0..RIPPLE_LIFETIME).contains(&event.age)
        });
        // Najpierw redukujemy czas do okresu na f64. Faza pozostaje płynna
        // także wtedy, gdy komputer działa od wielu dni.
        self.phase = (millis as f64 * factor as f64 / 6000.0).fract() as f32;
        // Podgląd nie otwiera urządzenia audio. Zegar podstawia pomiar
        // w miejsce tej przykładowej obwiedni podczas rzeczywistej pracy.
        self.audio = if profile.mode.audio() {
            0.9 * (1.0 - (self.phase * 8.0).fract()).powi(2)
        } else {
            0.0
        };
        self.seconds = (millis % 3_600_000) as f32 * 0.001;
        self.tone = Tone::new(profile, self.phase, self.seconds);
        self.pattern = match profile.mode {
            SyncMode::Effect(effect) if !profile.mode.reactive() => {
                let light = Lighting {
                    effect,
                    color: profile.color,
                    accent: profile.accent,
                    background: profile.background,
                    brightness: profile.brightness,
                    speed: profile.speed,
                    palette: profile.palette,
                    tint: profile.tint,
                    axis: self.tone.profile.axis,
                    reverse: profile.reverse,
                    size: profile.size,
                };
                Some(Brush::desktop(light, self.seconds))
            }
            _ => None,
        };
        let route = profile.route;
        let reactive = profile.mode.reactive();
        self.lane = (route.enabled && !reactive).then(|| route.lane(route.start));
        self.paths.clear();
        if route.enabled && reactive {
            let lanes = self.events.iter().map(|event| route.lane(event.origin));
            self.paths.extend(lanes);
        }
        self.game = None;
        self.image = None;
        self.profile = profile;
        self.layout = layout;
    }

    pub fn for_device(&self, element: Element, id: Option<&str>) -> &Self {
        if self.layers.is_empty() {
            return self;
        }
        self.layout
            .effect_index(element, id)
            .and_then(|i| self.layers.get(i))
            .unwrap_or(self)
    }

    pub fn for_group(&self, id: u32) -> Option<&Self> {
        self.layers.get(self.layout.group_index(id)?)
    }

    fn uses(&self, supported: impl Fn(&SyncProfile) -> bool) -> bool {
        std::iter::once(self)
            .chain(&self.layers)
            .any(|frame| frame.profile.brightness > 0. && supported(&frame.profile))
    }

    pub fn animated(&self) -> bool {
        self.uses(SyncProfile::animated)
    }

    pub fn reactive(&self) -> bool {
        self.uses(|profile| profile.mode.reactive())
    }

    pub fn audio(&self) -> bool {
        self.uses(|profile| profile.mode.audio())
    }

    pub fn game(&self) -> bool {
        self.uses(|profile| profile.mode == SyncMode::Game)
    }

    pub fn with_image(mut self, image: Option<super::media::ImageFrame>) -> Self {
        self.image = image;
        self
    }

    pub(super) fn image(&self) -> Option<super::media::ImageFrame> {
        self.image.clone()
    }

    /// Czas skryptu biegnie we wspólnym tempie, tak jak wiek naciśnięć.
    pub(super) fn scaled_seconds(&self) -> f32 {
        self.seconds * speed_factor(self.profile.speed)
    }

    pub(super) fn audio_level(&self) -> f32 {
        self.audio
    }

    pub fn with_game_level(mut self, level: Option<f32>) -> Self {
        self.game = level.map(|v| v.clamp(0., 1.));
        for layer in &mut self.layers {
            layer.game = self.game;
        }
        self
    }

    pub fn color(&self, element: Element, position: f32) -> Rgb {
        self.sampler(element, None).strip(position)
    }

    pub fn instance_color(&self, element: Element, id: Option<&str>, position: f32) -> Rgb {
        self.sampler(element, id).strip(position)
    }

    pub fn instance_point(&self, element: Element, id: Option<&str>, u: f32, v: f32) -> Rgb {
        self.sampler(element, id).point(u, v)
    }

    /// Jedno urządzenie w tej klatce. Przy wielu diodach weź próbnik raz
    /// i pytaj go o każdą z nich.
    pub fn sampler(&self, element: Element, id: Option<&str>) -> Sampler<'_> {
        Sampler {
            frame: self.for_device(element, id),
            slot: self.layout.instance_placement(element, id),
        }
    }

    pub fn at(&self, at: Point) -> Rgb {
        let p = &self.profile;
        let events = &self.events;
        let background = self
            .tone
            .background
            .unwrap_or_else(|| p.backdrop.sample(p, at, self.seconds));
        if !p.route.enabled && p.intensity == 1. {
            return self.sample(at, background, events, None);
        }
        let base = background.scale(p.brightness);
        if p.intensity == 0. {
            return base;
        }
        let mix = |color, level| base.mix(color, p.intensity * level);
        if let Some(lane) = &self.lane {
            let (local, level) = lane.project(at);
            return if level > 0. {
                mix(self.sample(local, background, &[], None), level)
            } else {
                base
            };
        }
        if !p.route.enabled {
            return mix(self.sample(at, background, events, None), 1.);
        }
        // Każdy impuls biegnie od swojego przycisku do celu. W miejscu
        // przecięcia zachowujemy silniejszy z nich, bez dodawania jasności.
        let mut winner = base;
        let mut best = 0;
        for (lane, event) in self.paths.iter().zip(events) {
            let (local, level) = lane.project(at);
            if level == 0. {
                continue;
            }
            let event = std::slice::from_ref(event);
            let along = Some(local.x / WIDTH);
            let color = mix(self.sample(at, background, event, along), level);
            let contrast = u16::from(color.0.abs_diff(base.0))
                + u16::from(color.1.abs_diff(base.1))
                + u16::from(color.2.abs_diff(base.2));
            if contrast > best {
                best = contrast;
                winner = color;
            }
        }
        winner
    }

    /// `along`: miejsce na trasie impulsu, jeśli to ona wyznacza barwę.
    fn sample(&self, at: Point, background: Rgb, events: &[Impulse], along: Option<f32>) -> Rgb {
        let tone = &self.tone;
        if let Some(image) = &self.image {
            // Obraz sam nakłada barwy, więc dostaje je nieprzeliczone.
            let profile = &SyncProfile {
                axis: tone.profile.axis,
                ..self.profile
            };
            let color = match profile.mode {
                SyncMode::Image => Some(image.sample(profile, at, background)),
                SyncMode::Script(_) => Some(image.blend(profile, at, background)),
                _ => None,
            };
            if let Some(color) = color {
                return color.scale(profile.brightness);
            }
        }
        if let Some(brush) = &self.pattern {
            return brush.at(at, background, self.audio);
        }
        let changed;
        let profile = if tone.is_tinted || tone.background.is_none() {
            changed = self.place(at, background, along);
            &changed
        } else {
            &tone.profile
        };
        let color = profile.color;
        let fade = |level: f32| {
            if background == Rgb::default() {
                color.scale(0.04 + level * 0.96)
            } else {
                background.mix(color, level)
            }
        };
        let phase = tone.phase;
        let along = || desktop_axis(at, profile.axis);
        match profile.mode {
            // Skrypt bez obrazu nie dał się wczytać.
            SyncMode::Solid | SyncMode::Script(_) => color,
            SyncMode::Image => background,
            SyncMode::Breathe => fade(tone.breath),
            SyncMode::Wave => fade(pulse(phase - along())),
            SyncMode::Desk => ripple(at, events, color, background),
            SyncMode::Ambient(effect) => {
                return effect.sample(profile, at, self.seconds, self.audio);
            }
            SyncMode::Impact(effect) => effect.sample(profile, at, events),
            SyncMode::Audio => fade(self.audio),
            SyncMode::Rainbow if profile.tint != Tint::Original => {
                let t = pulse(phase - along());
                color.mix(profile.accent, t).over(background)
            }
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
                let strength = events.iter().map(|e| 1. - e.age * 1.4).fold(0., f32::max);
                fade(strength)
            }
            SyncMode::Effect(Effect::Cross) => {
                let strength = events
                    .iter()
                    .map(|event| {
                        let origin = event.origin;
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

    /// Profil z tłem i barwą jednej diody.
    fn place(&self, at: Point, background: Rgb, along: Option<f32>) -> SyncProfile {
        let mut profile = SyncProfile {
            background,
            ..self.tone.profile
        };
        if self.tone.is_tinted {
            let position = along.unwrap_or_else(|| desktop_axis(at, profile.axis));
            let phase = if profile.mode == SyncMode::Solid {
                Tint::fixed_phase(position)
            } else {
                self.phase
            };
            (profile.color, profile.accent) =
                profile
                    .tint
                    .colors(profile.color, profile.accent, position, phase);
            profile.palette = Palette::Own;
        }
        profile
    }
}

/// Wszystko, co w klatce nie zależy od miejsca diody. Liczymy to raz, razem
/// z klatką, a nie dla każdej diody.
#[derive(Debug)]
struct Tone {
    /// Kolory i tło już przeliczone, jeśli są wszędzie takie same.
    profile: SyncProfile,
    background: Option<Rgb>,
    /// Barwa zależy jeszcze od miejsca, a nie tylko od chwili.
    is_tinted: bool,
    phase: f32,
    breath: f32,
}

impl Tone {
    fn new(mut profile: SyncProfile, phase: f32, seconds: f32) -> Self {
        let background = if profile.mode == SyncMode::Solid {
            Some(Rgb::default())
        } else {
            profile.backdrop.flat(&profile, seconds)
        };
        profile.background = background.unwrap_or_default();
        if profile.route.enabled {
            profile.axis = Axis::Across;
        }
        let is_tinted = profile.tint == Tint::Gradient
            || (profile.tint == Tint::Dual && profile.mode == SyncMode::Solid);
        if profile.tint == Tint::Dual && !is_tinted {
            (profile.color, profile.accent) =
                Tint::Dual.colors(profile.color, profile.accent, 0., phase);
            profile.palette = Palette::Own;
        }
        let phase = if profile.reverse { -phase } else { phase };
        Self {
            background,
            is_tinted,
            phase,
            breath: pulse(phase),
            profile,
        }
    }
}

/// Jedno urządzenie w klatce. Miejsce na mapie i grupa są już znalezione.
#[derive(Clone, Copy)]
pub struct Sampler<'a> {
    frame: &'a SyncFrame,
    slot: Placement,
}

impl Sampler<'_> {
    /// Miejsce na urządzeniu, obie osie od 0 do 1.
    pub fn point(&self, u: f32, v: f32) -> Rgb {
        self.frame.at(self.slot.point(u, v))
    }

    /// Miejsce wzdłuż dłuższej osi urządzenia.
    pub fn strip(&self, position: f32) -> Rgb {
        self.frame.at(self.slot.strip(position))
    }

    /// Klawisz w siatce z `KEYS`.
    pub fn key(&self, x: f32, row: f32) -> Rgb {
        self.frame.at(self.frame.layout.keyboard(x, row))
    }
}

/// Jasność oddechu, od ciemności na początku obrotu do pełni w połowie.
fn pulse(turn: f32) -> f32 {
    0.5 - 0.5 * (std::f32::consts::TAU * turn).cos()
}

#[derive(Default)]
pub struct SyncClock {
    profile: ProfileCache,
    layout: LayoutCache,
    input: Option<DeskInput>,
    audio: AudioEnvelope,
    layer_audio: Vec<AudioEnvelope>,
    media: super::media::Input,
    script: script::Input,
    spare: Option<SyncFrame>,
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
        self.frame_when(|layout, _| accepts(layout).then(|| layout.global_visible()))
    }

    /// Bez urządzeń zwróć None. Gdy wszystkie wyjścia korzystają z efektów
    /// grup, Some(false) pomija pobieranie obrazu z profilu globalnego.
    pub fn frame_when(
        &mut self,
        consumers: impl FnOnce(&Layout, &SyncProfile) -> Option<bool>,
    ) -> Option<SyncFrame> {
        let profile = self.profile.current();
        let global = profile
            .enabled
            .then(|| consumers(self.layout.current(), &profile))
            .flatten();
        let Some(global) = global else {
            self.stop();
            return None;
        };
        let layout = self.layout.current().clone();
        Some(self.render(profile, layout, global))
    }

    /// Dla integracji, która już zna profil i steruje kilkoma urządzeniami.
    pub fn frame_for(&mut self, profile: SyncProfile) -> SyncFrame {
        let layout = self.layout.current().clone();
        let global = profile.mode != SyncMode::Image || layout.global_visible();
        self.render(profile, layout, global)
    }

    pub fn frame_for_device(
        &mut self,
        profile: SyncProfile,
        element: Element,
        id: Option<&str>,
    ) -> Option<SyncFrame> {
        let layout = self.layout.current().clone();
        if !layout.includes(element, id) {
            self.stop();
            return None;
        }
        let global = layout.uses_global(element, id);
        Some(self.render(profile, layout, global))
    }

    /// Ostatni klient odchodzi również wtedy, gdy kolejna klatka nie powstanie.
    pub fn stop(&mut self) {
        self.input = None;
        self.media = Default::default();
        self.script = Default::default();
        self.audio = AudioEnvelope::default();
        self.layer_audio.clear();
        self.spare = None;
    }

    fn render(&mut self, profile: SyncProfile, layout: Layout, global: bool) -> SyncFrame {
        let now = script::Input::moment(&profile, uptime());
        let reactive = global
            .then_some(&profile)
            .into_iter()
            .chain(layout.effects())
            .any(|p| p.mode.reactive() && p.brightness > 0.);
        let mut frame = self
            .spare
            .take()
            .unwrap_or_else(|| SyncFrame::empty(profile, layout.clone()));
        frame.events.clear();
        if reactive && DeskInput::available(&layout) {
            let input = self.input.get_or_insert_default();
            input.collect(&layout, now, &mut frame.events);
        } else {
            self.input = None;
        }
        frame.fill(profile, layout, now);
        let peak = frame
            .audio()
            .then(|| crate::audio::peak().unwrap_or_default());
        self.apply_audio(&mut frame, now, peak);
        if global {
            frame.image = self.media.frame(&profile, now);
        } else {
            self.media = Default::default();
            self.script = Default::default();
        }
        if frame.game() {
            frame = frame.with_game_level(game::current().level());
        }
        if global {
            self.script.frame(frame, now)
        } else {
            frame
        }
    }

    /// Oddana klatka udostępnia swoje bufory następnej. Bez tego zegar działa
    /// tak samo, tylko za każdym razem przydziela pamięć.
    pub fn recycle(&mut self, frame: SyncFrame) {
        // Obraz może być buforem skryptu, więc nie trzymamy go bez potrzeby.
        self.spare = Some(frame.with_image(None));
    }

    fn apply_audio(&mut self, frame: &mut SyncFrame, now: u64, peak: Option<f32>) {
        self.layer_audio
            .resize_with(frame.layers.len(), AudioEnvelope::default);
        let apply = |target: &mut SyncFrame, envelope: &mut AudioEnvelope| {
            if let Some(peak) = peak
                && target.profile.mode.audio()
                && target.profile.brightness > 0.
            {
                target.audio = envelope.update(now, peak, target.profile.speed);
            } else {
                target.audio = 0.;
                *envelope = AudioEnvelope::default();
            }
        };
        apply(frame, &mut self.audio);
        for (layer, envelope) in frame.layers.iter_mut().zip(&mut self.layer_audio) {
            apply(layer, envelope);
        }
    }
}

#[cfg(test)]
mod golden;

#[cfg(test)]
mod tests {
    use super::*;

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
    fn groups_share_one_input_sample_but_keep_their_own_speed_audio_decay_and_game_level() {
        let mut layout = Layout::default();
        let base = SyncProfile {
            brightness: 0.,
            ..profile(SyncMode::Solid)
        };
        for (id, part, mode, speed) in [
            (1, Element::Keyboard, SyncMode::Audio, 1.),
            (2, Element::Mouse, SyncMode::Audio, 0.),
            (3, Element::Gpu, SyncMode::Game, 0.4),
            (4, Element::Headset, SyncMode::Desk, 0.1),
        ] {
            layout.assign_effect(
                part.into(),
                id,
                SyncProfile {
                    speed,
                    brightness: 1.,
                    ..profile(mode)
                },
            );
        }
        let impulse = Impulse {
            origin: layout.keyboard(4., 1.),
            age: 0.5,
        };
        let mut frame = SyncFrame::from_impulses(base, layout, vec![impulse], 100);
        assert!(frame.audio() && frame.game() && frame.reactive() && frame.animated());
        assert_eq!(
            frame.for_group(4).unwrap().events[0].age,
            0.5 * speed_factor(0.1)
        );
        frame = frame.with_game_level(Some(0.7));
        assert_eq!(frame.for_device(Element::Gpu, None).game, Some(0.7));
        let mut clock = SyncClock::default();
        clock.apply_audio(&mut frame, 100, Some(1.));
        assert_eq!(frame.for_group(1).unwrap().audio, 1.);
        assert_eq!(frame.for_group(2).unwrap().audio, 1.);
        assert_eq!(frame.audio, 0.);
        clock.apply_audio(&mut frame, 300, Some(0.));
        assert!(frame.for_group(1).unwrap().audio < frame.for_group(2).unwrap().audio);
    }

    #[test]
    fn group_overrides_release_the_global_image_feed() {
        let mut layout = Layout::default();
        let mut clock = SyncClock::default();
        let mut master = profile(SyncMode::Image);
        master.screen = true;
        layout.assign_effect(Element::Mouse.into(), 4, profile(SyncMode::Rainbow));
        let grouped = layout.uses_global(Element::Mouse, None);
        assert!(!grouped);
        clock.media.queries = Some(0);
        let frame = clock.render(master, layout.clone(), grouped);
        assert_ne!(
            frame.for_device(Element::Mouse, None).profile.mode,
            master.mode
        );
        assert_eq!(clock.media.queries, None);
        clock.recycle(frame);
        let visible = layout.uses_global(Element::Keyboard, None);
        assert!(visible);
        clock.media.queries = Some(0);
        let frame = clock.render(master, layout.clone(), visible);
        assert_eq!(clock.media.queries, Some(1));
        clock.recycle(frame);
        clock.render(master, layout, grouped);
        assert_eq!(clock.media.queries, None);
        clock.stop();
        assert!(clock.spare.is_none() && clock.input.is_none());
    }

    #[test]
    fn a_renewed_frame_forgets_everything_about_the_previous_one() {
        let effect = |mode| SyncProfile {
            background: Rgb(0, 30, 60),
            backdrop: Backdrop::Tide,
            ..profile(mode)
        };
        let mut grouped = Layout::default();
        for (id, part, mode) in [
            (1, Element::Mouse, SyncMode::Desk),
            (2, Element::Gpu, SyncMode::Effect(Effect::Plasma)),
        ] {
            grouped.assign_effect(part.into(), id, effect(mode));
        }
        let mut routed = effect(SyncMode::Desk);
        routed.route.enabled = true;
        let events = |count: usize| {
            (0..count).map(|n| Impulse {
                origin: Point {
                    x: n as f32 * 9.,
                    y: 20.,
                },
                age: n as f32 * 0.2,
            })
        };
        let picture = super::super::media::ImageFrame::black();
        let mut used = SyncFrame::new(routed, grouped.clone(), vec![], 0);
        for (turn, (profile, layout, count)) in [
            (routed, grouped.clone(), 6),
            (effect(SyncMode::Image), Layout::default(), 0),
            (effect(SyncMode::Audio), grouped, 9),
            (effect(SyncMode::Effect(Effect::Fire)), Layout::default(), 2),
        ]
        .into_iter()
        .enumerate()
        {
            let time = 1234 * turn as u64;
            used.renew(profile, layout.clone(), events(count), time);
            let fresh = SyncFrame::from_impulses(profile, layout, events(count).collect(), time);
            for part in [Element::Keyboard, Element::Mouse, Element::Gpu] {
                let (used, fresh) = (used.sampler(part, None), fresh.sampler(part, None));
                for n in 0..20 {
                    let at = n as f32 / 19.;
                    assert_eq!(used.strip(at), fresh.strip(at), "{turn} {part:?} {at}");
                }
            }
            // Obraz i poziom gry też nie mogą przejść do następnej klatki.
            used = used
                .with_image(Some(picture.clone()))
                .with_game_level(Some(1.));
        }
    }

    #[test]
    fn a_sampler_agrees_with_single_questions() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "A");
        layout.assign(Element::Mouse, "b", "B");
        let frame = SyncFrame::new(profile(SyncMode::Wave), layout, vec![], 700);
        for id in [None, Some("a"), Some("b"), Some("missing")] {
            let mouse = frame.sampler(Element::Mouse, id);
            assert_eq!(
                mouse.point(0.2, 0.9),
                frame.instance_point(Element::Mouse, id, 0.2, 0.9)
            );
            assert_eq!(
                mouse.strip(0.3),
                frame.instance_color(Element::Mouse, id, 0.3)
            );
            assert_eq!(mouse.key(3., 2.), frame.at(frame.layout.keyboard(3., 2.)));
        }
    }

    #[test]
    fn custom_colors_apply_to_clicks_rainbow_and_static_routes() {
        let mut p = profile(SyncMode::Solid);
        p.tint = Tint::Gradient;
        p.route.enabled = true;
        let frame = SyncFrame::new(p, Layout::default(), vec![], 0);
        assert_eq!(frame.at(p.route.start), p.color);
        assert_eq!(frame.at(p.route.end), p.accent);
        p.mode = SyncMode::Desk;
        let origin = Point {
            x: p.route.end.x - 14.,
            y: p.route.end.y,
        };
        let frame =
            SyncFrame::from_impulses(p, Layout::default(), vec![Impulse { origin, age: 0.5 }], 0);
        assert_eq!(frame.at(p.route.end), p.accent);
        p.mode = SyncMode::Rainbow;
        p.color = Rgb(255, 0, 0);
        p.accent = Rgb(0, 0, 255);
        let frame = SyncFrame::new(p, Layout::default(), Vec::new(), 1000);
        assert_eq!(frame.at(p.route.start).1, 0);
        assert!(frame.at(p.route.end).2 > 0);
    }

    #[test]
    fn route_directs_non_reactive_patterns_and_preserves_background() {
        let start = Point { x: 11., y: 7. };
        let end = Point { x: 11., y: 25. };
        let mut p = profile(SyncMode::Wave);
        p.route = Route {
            enabled: true,
            start,
            end,
            width: 0.1,
        };
        p.background = Rgb(0, 0, 80);
        p.intensity = 0.5;
        let frame = SyncFrame::new(p, Layout::default(), vec![], 0);
        let middle = frame.at(Point { x: 11., y: 16. });
        assert!((127..=128).contains(&middle.0));
        assert_eq!(middle.2, 40);
        assert_eq!(frame.at(Point { x: 21., y: 16. }), p.background);
        assert_eq!(frame.at(Point { x: 11., y: 32. }), p.background);
        assert_eq!(frame.at(start), p.background);
        p.route.end = start;
        p.intensity = 0.;
        let spot = SyncFrame::new(p, Layout::default(), vec![], 2000);
        assert_eq!(spot.at(start), p.background);
        p.route.start.x = -1.;
        assert!(p.validate().is_err());
    }

    #[test]
    fn clicks_keep_their_own_origins_and_only_light_the_way_to_the_target() {
        let mut p = profile(SyncMode::Desk);
        p.route.enabled = true;
        p.route.width = 0.08;
        p.route.end = Point { x: 32., y: 16. };
        let events = vec![
            Impulse {
                origin: Point { x: 4., y: 16. },
                age: 0.5,
            },
            Impulse {
                origin: Point { x: 32., y: 32. },
                age: 0.5,
            },
        ];
        let frame = SyncFrame::from_impulses(p, Layout::default(), events, 0);
        assert_eq!(frame.at(Point { x: 18., y: 16. }), p.color);
        assert_eq!(frame.at(Point { x: 32., y: 18. }), p.color);
        assert_eq!(frame.at(Point { x: 4., y: 30. }), p.background);
        assert_eq!(frame.at(Point { x: 46., y: 32. }), p.background);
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
