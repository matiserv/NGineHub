//! Adapter zapisu i geometrii pojedynczego urządzenia. Kolory, tempo,
//! warstwy tła i parametry liczy ten sam SyncFrame co na mapie biurka.
use super::{
    Backdrop, DeskInput, Impulse, Point, Route, SyncFrame, SyncMode, SyncProfile, catalogue,
    script::{self, MAX_KNOBS, Program},
    sync::AudioEnvelope,
};
use crate::{
    config::{Effect, Lighting, Rgb},
    keys::KEYS,
    layout::{Element, HEIGHT, Layout, WIDTH},
    lights::{Look, Shape, Spot},
    live::Frame,
    moment::Moment,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{
    fmt, io,
    sync::{Arc, LazyLock},
};

#[cfg(test)]
mod tests;

/// Własna kopia źródła należy do profilu lampy. Zastąpienie lub usunięcie
/// pliku w Studio nie zmienia działania wcześniej zapisanego urządzenia.
#[derive(Clone)]
struct Source(Arc<(String, Program)>);

impl Source {
    fn parse(source: String) -> io::Result<Self> {
        let program = Program::parse(&source).map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(Self(Arc::new((source, program))))
    }
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.1.script().fmt(f)
    }
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.0 == other.0.0
    }
}

impl Serialize for Source {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.0)
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::parse(String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// Tu są tylko pola, których nie było w Lighting. Uprawnienia i wybór
/// źródła obrazu należą do profilu biurka, więc nie da się ich tu zapisać.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Extra {
    mode: SyncMode,
    backdrop: Backdrop,
    background_accent: Rgb,
    background_brightness: f32,
    background_speed: f32,
    intensity: f32,
    route: Route,
    knobs: [f32; MAX_KNOBS],
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Source>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalEffect(Arc<Extra>);

impl Serialize for LocalEffect {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for LocalEffect {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let extra = Extra::deserialize(deserializer)?;
        let local = Self(Arc::new(extra));
        local.check().map_err(D::Error::custom)?;
        Ok(local)
    }
}

impl LocalEffect {
    fn check(&self) -> io::Result<()> {
        let profile = self.extend(SyncProfile::default());
        profile.validate()?;
        let valid = match profile.mode {
            SyncMode::Script(wanted) => self.program().is_some_and(|p| p.script() == wanted),
            SyncMode::Image | SyncMode::Game => false,
            _ => self.0.source.is_none(),
        };
        valid.then_some(()).ok_or(io::ErrorKind::InvalidData.into())
    }

    fn extend(&self, mut profile: SyncProfile) -> SyncProfile {
        let extra = &self.0;
        profile.mode = extra.mode;
        profile.backdrop = extra.backdrop;
        profile.background_accent = extra.background_accent;
        profile.background_brightness = extra.background_brightness;
        profile.background_speed = extra.background_speed;
        profile.intensity = extra.intensity;
        profile.route = extra.route;
        profile.knobs = extra.knobs;
        profile
    }

    fn program(&self) -> Option<&Program> {
        self.0.source.as_ref().map(|s| &s.0.1)
    }
}

/// Zrozumiały przez starsze wersje efekt zastępczy. Identyfikatorem nowego
/// efektu pozostaje pełne SyncMode, nigdy nazwa ani ten wariant zastępczy.
fn legacy(mode: SyncMode) -> Effect {
    match mode {
        SyncMode::Effect(e) => e,
        SyncMode::Solid => Effect::Solid,
        SyncMode::Desk => Effect::Desk,
        SyncMode::Wave => Effect::Wave,
        SyncMode::Breathe => Effect::Breathe,
        SyncMode::Rainbow => Effect::Rainbow,
        SyncMode::Sweep => Effect::Scanner,
        SyncMode::Audio => Effect::Volume,
        _ => Effect::Solid,
    }
}

impl SyncProfile {
    pub(super) fn lighting(&self, effect: Effect) -> Lighting {
        Lighting {
            effect,
            studio: None,
            color: self.color,
            accent: self.accent,
            background: self.background,
            brightness: self.brightness,
            speed: self.speed,
            palette: self.palette,
            tint: self.tint,
            axis: self.axis,
            reverse: self.reverse,
            size: self.size,
        }
    }
}

impl Lighting {
    /// Starszy kod może wprost wybrać np. Off, bez wywołania edytora.
    fn extension(&self) -> Option<&LocalEffect> {
        self.studio
            .as_ref()
            .filter(|s| legacy(s.0.mode) == self.effect)
    }

    pub fn profile(&self) -> SyncProfile {
        if self.effect == Effect::Device && self == &Self::default() {
            return SyncProfile {
                mode: SyncMode::Effect(Effect::Device),
                ..Default::default()
            };
        }
        let profile = SyncProfile {
            mode: SyncMode::from_effect(self.effect).unwrap_or(SyncMode::Effect(self.effect)),
            color: self.color,
            accent: self.accent,
            background: self.background,
            brightness: self.brightness,
            speed: self.speed,
            palette: self.palette,
            tint: self.tint,
            axis: self.axis,
            reverse: self.reverse,
            size: self.size,
            ..Default::default()
        };
        self.extension().map_or(profile, |ext| ext.extend(profile))
    }

    /// Zmiana np. jasności w istniejącym pliku zachowuje dotychczasową
    /// geometrię i fazę. Na renderer Studio przełączamy przy wyborze efektu
    /// lub pierwszym użyciu parametru niedostępnego w starym formacie.
    pub fn update_profile(&mut self, profile: SyncProfile) {
        if self.studio.is_none() && self.effect != Effect::Device {
            let old = profile.lighting(self.effect);
            if old.profile() == profile {
                *self = old;
                return;
            }
        }
        self.set_profile(profile);
    }

    pub fn set_profile(&mut self, profile: SyncProfile) {
        let source = if matches!(profile.mode, SyncMode::Script(_)) {
            self.extension().and_then(|s| s.0.source.clone())
        } else {
            None
        };
        // Niepełny szkic lub nowy skrypt bez dopasowanego źródła nigdy
        // nie zastępuje poprawnego wyglądu.
        let _ = self.install(profile, source);
    }

    pub fn set_script(&mut self, profile: SyncProfile, source: &str) -> io::Result<()> {
        if !matches!(profile.mode, SyncMode::Script(_)) || source.len() > script::MAX_SOURCE {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let script = Source::parse(source.to_owned())?;
        self.install(profile, Some(script))
    }

    pub fn script_source(&self) -> Option<&str> {
        self.extension()?.0.source.as_ref().map(|s| s.0.0.as_str())
    }

    pub fn script_program(&self) -> Option<&Program> {
        self.extension()?.program()
    }

    fn install(&mut self, profile: SyncProfile, source: Option<Source>) -> io::Result<()> {
        let mut next = profile.lighting(legacy(profile.mode));
        if !catalogue::local_only(profile.mode) {
            profile.validate()?;
            let extension = LocalEffect(Arc::new(Extra {
                mode: profile.mode,
                backdrop: profile.backdrop,
                background_accent: profile.background_accent,
                background_brightness: profile.background_brightness,
                background_speed: profile.background_speed,
                intensity: profile.intensity,
                route: profile.route,
                knobs: profile.knobs,
                source,
            }));
            extension.check()?;
            next.studio = Some(extension);
        }
        *self = next;
        Ok(())
    }

    pub(crate) fn studio_profile(&self) -> Option<SyncProfile> {
        self.extension().map(|_| self.profile())
    }
}

/// Dla efektu lokalnego cała scena mieści się na jednym urządzeniu.
/// Biurko jest wyjątkiem – odpowiada fizycznemu położeniu egzemplarza.
static SURFACE: LazyLock<Layout> = LazyLock::new(|| {
    let mut surface = Layout::default();
    for element in Element::ALL {
        surface.set_size(element, WIDTH, HEIGHT);
        surface.set_visible(element, true);
    }
    surface
});

struct Track {
    frame: SyncFrame,
    envelope: AudioEnvelope,
    last_script: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Clock {
    tracks: Vec<Track>,
    input: Option<DeskInput>,
}

impl fmt::Debug for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Clock")
            .field("tracks", &self.tracks.len())
            .finish()
    }
}

impl Moment {
    /// Jedno pobranie dźwięku i jedna klatka na aktywny profil w wątku.
    /// Po odejściu ostatniego klienta zwalniamy też nasłuch klawiszy.
    pub fn step_studio<'a>(&mut self, looks: impl Iterator<Item = &'a Lighting>) {
        let clock = &mut self.studio;
        let mut count = 0;
        let mut reactive = false;
        let mut peak = None;
        let mut time = None;
        for light in looks {
            let Some(extra) = light.extension() else {
                continue;
            };
            let p = light.profile();
            if clock.tracks[..count].iter().any(|t| t.frame.profile == p) {
                continue;
            }
            let now = script::Input::moment(&p, *time.get_or_insert_with(ngine_platform::uptime));
            let surface = if p.mode == SyncMode::Desk {
                &self.layout
            } else {
                &SURFACE
            };
            if let Some(i) = clock.tracks[count..]
                .iter()
                .position(|t| t.frame.profile == p)
            {
                clock.tracks.swap(count, count + i);
            } else {
                clock.tracks.push(Track {
                    frame: SyncFrame::empty(p, surface.clone()),
                    envelope: Default::default(),
                    last_script: None,
                });
                let last = clock.tracks.len() - 1;
                clock.tracks.swap(count, last);
            }
            let track = &mut clock.tracks[count];
            count += 1;
            if track.last_script == Some(now) {
                reactive |= p.mode.reactive() && p.brightness > 0.;
                continue;
            }
            let frame = &mut track.frame;
            frame.events.clear();
            if p.mode.reactive() && p.brightness > 0. {
                if p.mode == SyncMode::Desk {
                    frame.events.extend(self.desk.iter().flatten().copied());
                } else {
                    reactive = true;
                    clock
                        .input
                        .get_or_insert_default()
                        .collect(surface, now, &mut frame.events);
                }
            }
            frame.prepare(p, surface.clone(), now);
            if p.mode.audio() && p.brightness > 0. {
                peak.get_or_insert_with(|| crate::audio::peak().unwrap_or_default());
            }
            track.envelope.apply(frame, now, peak);
            if let Some(program) = extra.program()
                && p.brightness > 0.
                && p.intensity > 0.
            {
                frame.draw_script(Some(program), Point { x: 0.5, y: 0.5 });
                track.last_script = Some(now);
            }
        }
        clock.tracks.truncate(count);
        if !reactive {
            clock.input = None;
        }
        // Studio skaluje wiek impulsu przed odcięciem, więc np. przy 0,2×
        // używa dłuższej historii. Dopiero teraz ogranicz próbkę dla 0.4.6.
        if let Some(pulses) = &mut self.desk {
            pulses.retain(|event| event.age < super::RIPPLE_LIFETIME);
        }
    }
}

impl SyncFrame {
    /// Źródło lokalne i wspólne korzystają z identycznego odwzorowania
    /// punktów 2D i taśm niezależnie od kierunku ułożenia urządzenia.
    pub fn sample_spots_into(
        &self,
        part: Element,
        instance: Option<&str>,
        spots: &[Spot],
        colors: &mut Vec<Rgb>,
    ) {
        let same = |axis: fn(&Spot) -> f32| spots.iter().all(|s| axis(s) == axis(&spots[0]));
        let (upright, level) = (same(|s| s.x), same(|s| s.y));
        let light = self.sampler(part, instance);
        colors.extend(spots.iter().map(|spot| {
            if part == Element::Keyboard
                && let Some(hid) = spot.key
                && let Some(color) = light.mapped_key(hid, spot.x, spot.y)
            {
                return color;
            }
            match (upright, level) {
                (_, true) => light.strip(spot.x),
                (true, false) => light.strip(spot.y),
                (false, false) => light.point(spot.x, spot.y),
            }
        }));
    }
}

/// Zwraca false dla zapisu 0.4.6 oraz wzorów wymagających historii
/// klawiszy lub widma. One nadal korzystają z próbek Moment.
pub(crate) fn paint_into(
    moment: &Moment,
    element: Element,
    instance: Option<&str>,
    shape: &Shape,
    look: &Look,
    out: &mut Frame,
) -> bool {
    let Some(extra) = look.lighting.extension() else {
        return false;
    };
    let p = look.lighting.profile();
    let cached = moment.studio.tracks.iter().find(|t| t.frame.profile == p);
    let sample;
    let frame = if let Some(track) = cached {
        &track.frame
    } else {
        // Podgląd bez zegara sprzętu, np. test ze stałą próbką. Nie otwiera
        // nasłuchu ani plików. Nie wolno odziedziczyć warstw grup z mapy.
        let surface = if p.mode == SyncMode::Desk {
            &moment.layout
        } else {
            &SURFACE
        };
        let mut f = SyncFrame::empty(p, surface.clone());
        if p.mode.reactive() {
            if let Some(events) = &moment.desk {
                f.events.extend(events);
            } else {
                f.events
                    .extend(moment.presses.iter().map(|s| Impulse::key(surface, s)));
            }
        }
        f.prepare(p, surface.clone(), (moment.time * 1000.) as u64);
        sample = if let Some(program) = extra.program() {
            f.with_script(Some(program))
        } else {
            f
        };
        &sample
    };
    let light = frame.sampler(element, instance);
    match shape {
        Shape::Keys { full } => {
            out.keys.extend(
                KEYS.iter()
                    .zip(&moment.heat)
                    .filter(|(key, _)| *full || !key.is_numpad())
                    .map(|(key, heat)| {
                        let painted = look.keys.get(&key.hid).filter(|_| {
                            p.mode != SyncMode::Desk
                                && (p.mode != SyncMode::Effect(Effect::Reactive) || *heat <= 0.)
                        });
                        let color = painted.map_or_else(
                            || light.key(key.x, key.row.into()),
                            |rgb| rgb.scale(p.brightness),
                        );
                        (key.hid, color)
                    }),
            );
        }
        Shape::Board { spots, .. } | Shape::Zones(spots) => {
            frame.sample_spots_into(element, instance, spots, &mut out.zones);
        }
    }
    true
}
