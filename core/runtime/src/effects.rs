//! Efekty świetlne. Liczy je silnik dla urządzeń i panel dla podglądu.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::config::{Axis, Effect, Lighting, Palette, Rgb, Tint};
use crate::desk;
use crate::keys::{KEYS, Key, width};
use crate::layout::{Element, HEIGHT, WIDTH};
use crate::lights::{Board, Spot};
use crate::moment::{Moment, Spark};
use crate::noise::rnd;
use crate::tempo::{self, span};

/// Strefy Rival 5, do których odwołują się gry: kółko, cztery pary punktów
/// na paskach i logo, od przodu myszy do tyłu.
pub const ZONES: usize = 10;
pub const SPOTS: [f32; ZONES] = [0.05, 0.2, 0.2, 0.4, 0.4, 0.6, 0.6, 0.8, 0.8, 1.0];
/// Długość myszy w szerokościach klawisza: tak daleko biegną po niej kręgi.
const FLAT: f32 = 6.0;

/// Odległość bez zabezpieczeń `hypot` przed przepełnieniem, których mapa
/// nie potrzebuje. Pierwiastek jest jedną instrukcją, a nie wywołaniem.
pub(crate) fn far(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

pub fn animated(lighting: &Lighting) -> bool {
    !matches!(
        lighting.effect,
        Effect::Device | Effect::Off | Effect::Solid | Effect::Gradient
    )
}

/// Powierzchnia, na której układa się wzór: klawiatura, linia stref albo mapa.
#[derive(Debug)]
struct Field {
    middle: (f32, f32),
    /// Od środka do rogu.
    reach: f32,
    /// Strefy leżą w jednej linii, więc „w górę” to dla nich „wzdłuż”.
    flat: bool,
}

impl Field {
    fn new(middle: (f32, f32), flat: bool) -> Self {
        Self {
            middle,
            reach: middle.0.hypot(middle.1).max(0.1),
            flat,
        }
    }
}

/// Świecące miejsce: klawisz albo strefa myszy lub podkładki.
struct Place {
    /// Od 0.0 do 1.0, `y` rośnie w górę.
    x: f32,
    y: f32,
    /// To samo w szerokościach klawisza i rzędach od góry.
    u: f32,
    v: f32,
    seed: u32,
}

impl Place {
    fn distance(&self, field: &Field) -> f32 {
        far(self.u - field.middle.0, self.v - field.middle.1)
    }

    fn along(&self, axis: Axis, field: &Field) -> f32 {
        match axis {
            Axis::Across => self.x,
            Axis::Center => self.distance(field) / field.reach,
            _ if field.flat => self.x,
            Axis::Up => self.y,
            Axis::Diagonal => (self.x + self.y * 0.4) / 1.4,
        }
    }

    fn turn(&self, field: &Field) -> f32 {
        let (dx, dy) = (self.u - field.middle.0, (self.v - field.middle.1) * 1.6);
        dy.atan2(dx) / TAU
    }
}

/// Z czego maluje efekt: dwa własne kolory albo gotowy zestaw.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inks {
    pub color: Rgb,
    pub accent: Rgb,
    pub palette: Palette,
}

impl From<&Lighting> for Inks {
    fn from(light: &Lighting) -> Self {
        Self {
            color: light.color,
            accent: light.accent,
            palette: light.palette,
        }
    }
}

impl From<&desk::SyncProfile> for Inks {
    fn from(profile: &desk::SyncProfile) -> Self {
        Self {
            color: profile.color,
            accent: profile.accent,
            palette: profile.palette,
        }
    }
}

fn stops(palette: Palette) -> &'static [Rgb] {
    match palette {
        Palette::Own | Palette::Rainbow => &[],
        Palette::Neon => &[Rgb(255, 0, 140), Rgb(120, 0, 255), Rgb(0, 220, 255)],
        Palette::Sunset => &[
            Rgb(90, 0, 160),
            Rgb(255, 0, 70),
            Rgb(255, 90, 0),
            Rgb(255, 190, 0),
        ],
        Palette::Ocean => &[Rgb(0, 20, 160), Rgb(0, 110, 255), Rgb(0, 230, 190)],
        Palette::Forest => &[Rgb(0, 70, 10), Rgb(20, 200, 20), Rgb(170, 230, 0)],
        Palette::Ice => &[Rgb(0, 60, 255), Rgb(60, 190, 255), Rgb(220, 245, 255)],
        Palette::Candy => &[Rgb(255, 40, 130), Rgb(255, 130, 200), Rgb(110, 190, 255)],
        Palette::Lava => &[Rgb(110, 0, 0), Rgb(255, 40, 0), Rgb(255, 170, 0)],
        Palette::Toxic => &[Rgb(70, 0, 140), Rgb(0, 160, 40), Rgb(140, 255, 0)],
    }
}

fn between(stops: &[Rgb], at: f32) -> Rgb {
    let n = at.floor() as usize;
    stops[n % stops.len()].mix(stops[(n + 1) % stops.len()], at.fract())
}

/// Kolor zestawu w kółko: 1.0 to znowu początek.
pub(crate) fn paint(light: Inks, t: f32) -> Rgb {
    let t = t - t.floor();
    match light.palette {
        Palette::Own => light.color.mix(light.accent, 0.5 - 0.5 * (t * TAU).cos()),
        Palette::Rainbow => Rgb::hue(t),
        palette => {
            let stops = stops(palette);
            between(stops, t * stops.len() as f32)
        }
    }
}

/// Kolor zestawu od początku do końca, bez powrotu.
fn shade(light: Inks, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    match light.palette {
        Palette::Own => light.color.mix(light.accent, t),
        Palette::Rainbow => Rgb::hue(t * 0.8),
        palette => {
            let stops = stops(palette);
            between(stops, t * (stops.len() - 1) as f32 * 0.9999)
        }
    }
}

/// Jeden własny kolor albo miejsce w zestawie.
fn single(light: Inks, t: f32) -> Rgb {
    match light.palette {
        Palette::Own => light.color,
        _ => paint(light, t),
    }
}

/// Błysk na tle: własny drugi kolor albo przypadkowy z zestawu.
fn flash(light: Inks, background: Rgb, amount: f32, seed: u32, back: f32) -> Rgb {
    if background != Rgb::default() {
        let front = if light.palette == Palette::Own {
            light.accent
        } else {
            paint(light, rnd(seed, 5))
        };
        return background.mix(front, amount);
    }
    match light.palette {
        Palette::Own => light.color.scale(back).mix(light.accent, amount),
        _ => paint(light, rnd(seed, 5)).scale(amount),
    }
}

/// Najjaśniejszy z błysków i jego numer.
fn brightest(sparks: impl Iterator<Item = Spark>, glow: impl Fn(&Spark) -> f32) -> (f32, u32) {
    sparks.fold((0.0, 0), |best, spark| {
        let glow = glow(&spark);
        if glow > best.0 {
            (glow, spark.seed)
        } else {
            best
        }
    })
}

fn band(spectrum: &[u8], at: f32) -> f32 {
    let last = spectrum.len().saturating_sub(1);
    let n = (at.clamp(0.0, 1.0) * last as f32).round() as usize;
    spectrum.get(n).map_or(0.0, |v| *v as f32 / 255.0)
}

/// Wzory biurkowe korzystają z zegara i miernika. Nie alokują historii
/// klawiszy, widma ani dodatkowego układu dla każdej klatki.
#[derive(Clone, Copy, Debug)]
struct Sample<'a> {
    time: f32,
    local: Option<&'a Moment>,
}

impl<'a> Sample<'a> {
    /// Po strefach w jednej linii każdy krąg biegnie od przodu, również
    /// po kliknięciu.
    fn sparks(self, flat: bool) -> impl Iterator<Item = Spark> {
        let (presses, clicks): (&[Spark], &[Spark]) = match self.local {
            Some(now) if flat => (&now.presses, &now.clicks),
            Some(now) => (&now.presses, &[]),
            None => (&[], &[]),
        };
        presses.iter().chain(clicks).map(move |spark| {
            let (x, y) = if flat { (0., 0.) } else { (spark.x, spark.y) };
            Spark { x, y, ..*spark }
        })
    }
}

/// Średnia głośność widma dla efektów, które z niej korzystają.
fn volume(now: &Moment, effect: Effect) -> f32 {
    match effect {
        Effect::Volume | Effect::Sparks => now.loudness(),
        _ => 0.,
    }
}

/// Wszystko, co wynika z ustawień i chwili, a nie z miejsca diody. Liczymy
/// to raz na klatkę i urządzenie.
#[derive(Debug)]
pub(crate) struct Brush<'a> {
    light: Lighting,
    now: Sample<'a>,
    field: Field,
    speed: f32,
    phase: f32,
    flow: f32,
    dense: f32,
    inks: Inks,
    /// Barwa zależy jeszcze od miejsca, a nie tylko od chwili.
    is_tinted: bool,
    /// Wspólny ruch całego wzoru: oddech, uderzenie serca albo dryf zorzy.
    beat: f32,
    /// Środki czterech kul lawy.
    blobs: [(f32, f32); 4],
}

impl<'a> Brush<'a> {
    fn new(light: Lighting, now: Sample<'a>, field: Field) -> Self {
        let speed = light.speed;
        let turns = tempo::turns(speed);
        let phase = now.time * if light.reverse { -turns } else { turns };
        // Upływ czasu w efektach bez kierunku.
        let flow = now.time * 1.3 * tempo::factor(speed);
        let beat = match light.effect {
            Effect::Breathe => 0.5 - 0.5 * (phase * TAU).cos(),
            Effect::Heartbeat => {
                // Dwa błyski na uderzenie, więc szybciej byłoby groźnie dla
                // osób z padaczką.
                let turn = (now.time * span(speed, 0.25, 0.92, 1.4)).fract();
                let bump = |at: f32, wide: f32| (-((turn - at) / wide).powi(2)).exp();
                bump(0.12, 0.05) + 0.7 * bump(0.34, 0.07)
            }
            Effect::Aurora => (flow * 0.4 * 0.5).sin() * 2.0,
            _ => 0.0,
        };
        let blobs = if light.effect == Effect::Lava {
            [0, 1, 2, 3].map(|n| {
                let own = |k: u32| rnd(n, k);
                let cx = 0.5 + 0.5 * (flow * (0.25 + own(1) * 0.3) + own(2) * TAU).sin();
                let cy = 0.5 + 0.6 * (flow * (0.3 + own(3) * 0.3) + own(4) * TAU).sin();
                (cx, cy)
            })
        } else {
            Default::default()
        };
        let by_place = matches!(light.effect, Effect::Solid | Effect::Gradient);
        Self {
            now,
            field,
            speed,
            phase,
            flow,
            // Większy wzór to mniej powtórzeń.
            dense: 2f32.powf((0.5 - light.size.clamp(0.0, 1.0)) * 4.0),
            is_tinted: light.tint == Tint::Gradient || (light.tint == Tint::Dual && by_place),
            inks: Inks::from(&light.tinted(0.0, phase)),
            beat,
            blobs,
            light,
        }
    }

    /// Wzór na całej mapie, bez klawiszy i widma.
    pub fn desktop(light: Lighting, time: f32) -> Self {
        Self::new(light, Sample { time, local: None }, DESK)
    }

    fn local(light: &Lighting, now: &'a Moment, field: Field) -> Self {
        let time = now.time;
        let local = Some(now);
        Self::new(light.clone(), Sample { time, local }, field)
    }

    /// Ziarno zależy od miejsca, więc nie zmienia się przy ponownym
    /// podłączeniu kontrolera.
    pub fn at(&self, point: desk::Point, background: Rgb, volume: f32) -> Rgb {
        color(self, &desktop_place(point), background, 0., volume).unwrap_or_default()
    }
}

fn color(brush: &Brush, at: &Place, background: Rgb, heat: f32, volume: f32) -> Option<Rgb> {
    let Brush {
        ref light,
        now,
        ref field,
        speed,
        phase,
        flow,
        dense,
        beat,
        ..
    } = *brush;
    let (x, y) = (at.x, at.y);
    let along = at.along(light.axis, field);
    let inks = if brush.is_tinted {
        Inks::from(&light.tinted(along, phase))
    } else {
        brush.inks
    };
    // Mieszamy przed regulacją jasności. Czerń zachowuje poziomy spoczynkowe
    // starych profili, również w efektach z delikatną poświatą.
    let fade = |front: Rgb, amount: f32| background.mix(front, amount);
    let glow = |front: Rgb, level: f32, idle: f32| {
        if background == Rgb::default() {
            front.scale(idle + (1. - idle) * level)
        } else {
            fade(front, level)
        }
    };
    let color = match light.effect {
        Effect::Device => return None,
        Effect::Off => Rgb::default(),
        Effect::Solid => inks.color,
        Effect::Desk => {
            let now = now.local?;
            let point = now.layout.keyboard(at.u, at.v);
            now.ripple(point, inks.color, background)
        }
        Effect::Gradient if light.tint != Tint::Original => inks.color,
        Effect::Gradient => shade(inks, if light.reverse { 1.0 - along } else { along }),

        Effect::Breathe => fade(single(inks, phase.floor() * 0.23), beat),
        Effect::Cycle => paint(inks, phase * 0.5),
        Effect::Heartbeat => {
            let far = if inks.palette == Palette::Own {
                beat
            } else {
                along
            };
            glow(shade(inks, far), beat, 0.12)
        }
        Effect::Aurora => {
            let drift = flow * 0.4;
            let veil = 0.5 + 0.5 * (x * 7.0 * dense - drift * 0.9 + beat).sin();
            let hue = 0.5 + 0.5 * (x * 3.0 * dense + drift * 0.6 + (y * 2.0 + drift).sin()).sin();
            glow(shade(inks, hue), veil * (0.55 + 0.45 * y), 0.15)
        }
        Effect::Lava => {
            let heat = brush.blobs.map(|(cx, cy)| {
                let (dx, dy) = ((x - cx) * 3.0 * dense, (y - cy) * dense);
                0.1 / (dx * dx + dy * dy + 0.05)
            });
            shade(inks, (heat.iter().sum::<f32>() - 0.35) * 1.1)
        }
        Effect::Ocean => {
            let swell = (x * 7.0 * dense + flow * 1.1).sin() * 0.18
                + (x * 13.0 * dense - flow * 1.7).sin() * 0.09;
            if field.flat {
                shade(inks, 0.4 + swell * 2.2)
            } else {
                let depth = 0.6 + swell - y;
                let foam = 1.0 - depth * 4.0;
                let water = shade(inks, foam).scale(0.35 + 0.65 * foam.clamp(0.0, 1.0));
                fade(water, 1.0 + depth.min(0.0) * 9.0)
            }
        }
        Effect::Plasma => {
            let far = at.distance(field) * 0.35 * dense;
            let sum = (x * 6.0 * dense + flow).sin()
                + (y * 4.0 * dense - flow * 0.7).sin()
                + ((x + y) * 5.0 * dense + flow * 1.3).sin()
                + (far - flow * 0.9).sin();
            paint(inks, sum / 8.0 + flow * 0.05)
        }

        Effect::Rainbow => {
            let slant = if light.axis == Axis::Across && !field.flat {
                y * 0.15
            } else {
                0.0
            };
            let hue = along * dense + slant - phase;
            if light.tint == Tint::Original {
                Rgb::hue(hue)
            } else {
                paint(inks, hue)
            }
        }
        Effect::Wave => paint(inks, along * dense - phase + 0.25),
        Effect::Stripes => {
            let turn = (along * 3.0 * dense - phase * 1.5).rem_euclid(1.0);
            // Brzeg pasa jest lekko rozmyty, żeby nie przeskakiwał po klawiszach.
            let edge = ((0.25 - (turn - 0.5).abs()) * 14.0 + 0.5).clamp(0.0, 1.0);
            shade(inks, edge)
        }
        Effect::Comet => {
            let way = if light.reverse { -1.0 } else { 1.0 };
            let behind = (phase * 1.4 - along * way).rem_euclid(1.4);
            fade(
                single(inks, phase.floor() * 0.23 + behind * 0.3),
                1.0 - behind * 2.2 * dense,
            )
        }
        Effect::Scanner => {
            let eye = 1.0 - (2.0 * (phase * 0.6).rem_euclid(1.0) - 1.0).abs();
            fade(single(inks, along), 1.0 - (along - eye).abs() * 5.0 * dense)
        }
        Effect::Swirl => paint(
            inks,
            at.turn(field) - phase + at.distance(field) * 0.06 * dense,
        ),
        Effect::Radar => {
            let way = if light.reverse { -1.0 } else { 1.0 };
            let behind = (phase * way - at.turn(field) * way).rem_euclid(1.0);
            fade(
                single(inks, at.distance(field) * 0.08),
                1.0 - behind * 1.6 * dense.min(3.0),
            )
        }
        Effect::Fire => {
            // Trzy fale o niewspółmiernych okresach wyglądają jak przypadek.
            let t = now.time * span(speed, 0.6, 3.0, 9.0);
            let flicker = (x * 23.0 + t * 1.7).sin()
                + (x * 11.0 - t * 2.3).sin()
                + (x * 41.0 + t * 3.1).sin();
            let warmth = (1.15 - y + flicker * 0.14).clamp(0.0, 1.0);
            fade(shade(inks, (warmth - 0.55) * 1.6), warmth)
        }
        Effect::Stars => {
            let run = now.time * span(speed, 0.1, 0.65, 3.0) + rnd(at.seed, 1) * 9.0;
            let (turn, part) = (run.floor() as u32, run.fract());
            let lit = rnd(at.seed, turn.wrapping_add(11)) < 0.35;
            let glow = if lit { (part * PI).sin().powi(2) } else { 0.0 };
            fade(shade(inks, rnd(at.seed, turn.wrapping_add(99))), glow)
        }
        Effect::Rain => {
            let column = if field.flat { 0 } else { at.u.floor() as u32 };
            let down = if field.flat { x } else { 1.0 - y };
            let fall = if light.reverse { 1.0 - down } else { down };
            let fast = span(speed, 0.2, 0.86, 2.6) * (0.7 + 0.6 * rnd(column, 1));
            let run = now.time * fast + rnd(column, 2) * 9.0;
            let behind = run.fract() * 2.0 - fall;
            let falls = rnd(column, (run.floor() as u32).wrapping_add(40)) > 0.2;
            match behind {
                b if !falls || b < 0.0 => background,
                b if b < 0.18 => shade(inks, 1.0),
                b => fade(shade(inks, 0.0), 1.0 - (b - 0.18) * 1.5),
            }
        }
        Effect::Storm => {
            // Najwyżej jeden piorun na sekundę: szybsze błyski bywają groźne
            // dla osób z padaczką.
            let run = now.time * span(speed, 0.1, 0.54, 0.9);
            let (turn, part) = (run.floor() as u32, run.fract());
            let strikes = rnd(turn, 3) < 0.6;
            let glow = (-part * 11.0).exp();
            let near = (1.0 - (x - rnd(turn, 4)).abs() * 1.4).max(0.12);
            let glow = if strikes { glow * near } else { 0.0 };
            if background == Rgb::default() {
                shade(inks, 0.0).scale(0.14).mix(shade(inks, 1.0), glow)
            } else {
                fade(shade(inks, 1.0), glow)
            }
        }

        Effect::Reactive if background != Rgb::default() => {
            flash(inks, background, heat, at.seed, 1.0)
        }
        Effect::Reactive => match inks.palette {
            Palette::Own => inks.color.mix(inks.accent, heat),
            _ => paint(inks, along).scale(0.08 + 0.92 * heat),
        },
        Effect::Ripple => {
            let front = span(speed, 2.5, 9.6, 30.0);
            let (glow, seed) = brightest(now.sparks(field.flat), |spark| {
                let far = far(at.u - spark.x, at.v - spark.y);
                let ring = 1.0 - (far - spark.age * front).abs() * 0.75 * dense;
                ring.max(0.0) * (1.0 - spark.age / 1.6)
            });
            flash(inks, background, glow, seed, 1.0)
        }
        Effect::Cross => {
            let front = span(speed, 5.0, 20.0, 70.0);
            let (glow, seed) = brightest(now.sparks(field.flat), |spark| {
                let (dx, dy) = ((at.u - spark.x).abs(), (at.v - spark.y).abs());
                let far = if dy < 0.5 {
                    dx
                } else if dx < 0.6 {
                    dy
                } else {
                    return 0.0;
                };
                let reached = far <= spark.age * front;
                if reached {
                    1.0 - spark.age * 1.3 - far * 0.04
                } else {
                    0.0
                }
            });
            flash(inks, background, glow, seed, 1.0)
        }
        Effect::Typing => {
            // 420 uderzeń na minutę to już bardzo szybko.
            let level = now.local?.pace() / 420.0;
            fade(shade(inks, along), (level - along) * 8.0 + 0.2)
        }
        Effect::Usage => {
            let now = now.local?;
            let used = if field.flat {
                now.usage.iter().fold(0f32, |most, usage| most.max(*usage))
            } else {
                KEYS.iter()
                    .position(|k| k.hid as u32 == at.seed)
                    .map_or(0.0, |n| now.usage[n])
            };
            glow(shade(inks, used * 1.3), (used * 2.0).min(1.0), 0.2)
        }

        Effect::Spectrum => {
            let level = band(&now.local?.spectrum, x);
            if field.flat {
                fade(shade(inks, level), level)
            } else {
                fade(shade(inks, y), (level - y) * 6.0 + 0.6)
            }
        }
        Effect::Bands => fade(paint(inks, x * 0.5), band(&now.local?.spectrum, x)),
        Effect::Volume => {
            let far = (x - 0.5).abs() * 2.0;
            fade(
                shade(inks, far),
                (volume - far) * 6.0 + 0.3 * (volume * 10.).min(1.),
            )
        }
        Effect::Pulse => {
            let drift = now.time * 0.05 * tempo::factor(speed);
            glow(single(inks, drift), now.local?.bass(), 0.12)
        }
        Effect::Beats => {
            let front = span(speed, 2.5, 10.6, 34.0);
            let (glow, seed) = brightest(now.local?.beats.iter().copied(), |beat| {
                let ring = 1.0 - (at.distance(field) - beat.age * front).abs() * 0.5 * dense;
                ring.max(0.0) * (1.0 - beat.age / 1.5)
            });
            flash(inks, background, glow, seed, 0.12)
        }
        Effect::Sparks => {
            let run = now.time * span(speed, 0.8, 2.2, 4.0) + rnd(at.seed, 1) * 9.0;
            let (turn, part) = (run.floor() as u32, run.fract());
            let lit = rnd(at.seed, turn.wrapping_add(11)) < volume * 0.9;
            let glow = if lit { 1.0 - part } else { 0.0 };
            fade(shade(inks, rnd(at.seed, turn.wrapping_add(99))), glow)
        }
    };
    let color = match light.effect {
        Effect::Cycle
        | Effect::Rainbow
        | Effect::Gradient
        | Effect::Lava
        | Effect::Plasma
        | Effect::Wave
        | Effect::Stripes
        | Effect::Swirl => color.over(background),
        Effect::Ocean if field.flat => color.over(background),
        _ => color,
    };
    Some(color.scale(light.brightness))
}

const DESK: Field = Field {
    middle: (WIDTH / 2., HEIGHT / 2.),
    reach: 36.715_12,
    flat: false,
};

pub(crate) fn desktop_axis(point: desk::Point, axis: Axis) -> f32 {
    desktop_place(point).along(axis, &DESK)
}

fn desktop_place(point: desk::Point) -> Place {
    Place {
        x: point.x / WIDTH,
        y: 1.0 - point.y / HEIGHT,
        u: point.x,
        v: point.y,
        seed: (point.y as u32) * 128 + point.x as u32,
    }
}

/// Zbiera kolory w używanym już buforze. `false`: urządzenie świeci samo.
fn fill<T>(out: &mut Vec<T>, colors: impl Iterator<Item = Option<T>>) -> bool {
    out.clear();
    out.reserve(colors.size_hint().0);
    for color in colors {
        let Some(color) = color else {
            out.clear();
            return false;
        };
        out.push(color);
    }
    true
}

/// `None`: klawiatura świeci sama. `full`: ma blok numeryczny.
pub fn keys(
    lighting: &Lighting,
    own: &BTreeMap<u8, Rgb>,
    now: &Moment,
    full: bool,
) -> Option<Vec<(u8, Rgb)>> {
    let mut out = Vec::with_capacity(KEYS.len());
    keys_into(lighting, own, now, full, &mut out).then_some(out)
}

pub(crate) fn keys_into(
    lighting: &Lighting,
    own: &BTreeMap<u8, Rgb>,
    now: &Moment,
    full: bool,
    out: &mut Vec<(u8, Rgb)>,
) -> bool {
    let wide = width(full);
    let field = Field::new((wide / 2.0, 2.5), false);
    let brush = Brush::local(lighting, now, field);
    let volume = volume(now, lighting.effect);
    let keys = KEYS.iter().zip(&now.heat);
    let lit = keys
        .filter(|(key, _)| full || !key.is_numpad())
        .map(|(key, heat)| {
            let at = Place {
                x: key.x / wide,
                y: 1.0 - key.row as f32 / 5.0,
                u: key.x,
                v: key.row as f32,
                seed: key.hid as u32,
            };
            let base = color(&brush, &at, lighting.background, *heat, volume)?;
            // Własny kolor klawisza zakrywa efekt, ale nie błysk po naciśnięciu.
            let own = own.get(&key.hid).filter(|_| {
                lighting.effect != Effect::Desk
                    && (lighting.effect != Effect::Reactive || *heat <= 0.0)
            });
            Some((
                key.hid,
                own.map_or(base, |own| own.scale(lighting.brightness)),
            ))
        });
    fill(out, lit)
}

/// Diody w dowolnych miejscach klawiatury. Wzór układa się tak samo jak na
/// klawiszach. Klawiatura z kilkoma strefami reaguje na każdy klawisz, bo
/// odpowiada wtedy najbliższa dioda.
pub fn points(lighting: &Lighting, now: &Moment, board: Board, spots: &[Spot]) -> Option<Vec<Rgb>> {
    let mut out = Vec::with_capacity(spots.len());
    points_into(lighting, now, board, spots, &mut out).then_some(out)
}

pub(crate) fn points_into(
    lighting: &Lighting,
    now: &Moment,
    board: Board,
    spots: &[Spot],
    out: &mut Vec<Rgb>,
) -> bool {
    let field = Field::new(board.grid((0.5, 0.5)), false);
    let brush = Brush::local(lighting, now, field);
    let volume = volume(now, lighting.effect);
    let used = Used::new(lighting.effect, now, board, spots);
    let lit = |(n, spot): (usize, &Spot)| {
        let (u, v) = board.grid((spot.x, spot.y));
        let keys = used.keys(n, spot);
        let seed = if lighting.effect == Effect::Usage {
            let more = |most, key| match now.usage[key] >= now.usage[most] {
                true => key,
                false => most,
            };
            keys.reduce(more)
                .map_or(u32::MAX, |index| u32::from(KEYS[index].hid))
        } else {
            2000 + n as u32
        };
        let heat = match lighting.effect {
            Effect::Reactive => used
                .keys(n, spot)
                .map(|key| now.heat[key])
                .fold(0., f32::max),
            _ => 0.,
        };
        let at = Place {
            x: spot.x,
            y: 1.0 - spot.y,
            u,
            v,
            seed,
        };
        color(&brush, &at, lighting.background, heat, volume)
    };
    fill(out, spots.iter().enumerate().map(lit))
}

/// Klawisze, od których zależą kolory diod, i ich najbliższe diody.
struct Used {
    keys: [(u8, usize); KEYS.len()],
    count: usize,
}

impl Used {
    /// Dioda opisana klawiszem reaguje tylko na niego.
    const MAPPED: usize = usize::MAX;

    fn new(effect: Effect, now: &Moment, board: Board, spots: &[Spot]) -> Self {
        let mut used = Self {
            keys: [(0, Self::MAPPED); KEYS.len()],
            count: 0,
        };
        let state = match effect {
            Effect::Reactive => &now.heat,
            Effect::Usage => &now.usage,
            _ => return used,
        };
        let is_mapped = spots.iter().any(|spot| spot.key.is_some());
        for (n, key) in KEYS.iter().enumerate().filter(|(n, _)| state[*n] != 0.) {
            let spot = if is_mapped {
                Self::MAPPED
            } else {
                nearest(board, spots, key)
            };
            used.keys[used.count] = (n as u8, spot);
            used.count += 1;
        }
        used
    }

    /// Numery klawiszy diody `n`, w kolejności z `KEYS`.
    fn keys(&self, n: usize, spot: &Spot) -> impl Iterator<Item = usize> {
        let own = spot.key;
        self.keys[..self.count]
            .iter()
            .filter(move |(key, near)| match own {
                Some(hid) => KEYS[usize::from(*key)].hid == hid,
                None => *near == n,
            })
            .map(|(key, _)| usize::from(*key))
    }
}

/// To samo miejsce, które wybiera `Shape::spots_of`, bez listy na stercie.
fn nearest(board: Board, spots: &[Spot], key: &Key) -> usize {
    let mut best = (f32::INFINITY, Used::MAPPED);
    for (n, spot) in spots.iter().enumerate() {
        let (x, row) = board.grid((spot.x, spot.y));
        let far = (x - key.x).hypot(row - f32::from(key.row));
        if far < best.0 {
            best = (far, n);
        }
    }
    best.1
}

/// Efekty biegną wzdłuż osi, na której diody są bardziej rozrzucone.
pub(crate) fn along(element: Element, spots: &[Spot]) -> impl Iterator<Item = f32> {
    let spread = |axis: fn(&Spot) -> f32| {
        let values = || spots.iter().map(axis);
        values().fold(f32::MIN, f32::max) - values().fold(f32::MAX, f32::min)
    };
    let (wide, tall) = (spread(|spot| spot.x), spread(|spot| spot.y));
    let upright = tall > wide || (tall == wide && element == Element::Mouse);
    let axis = move |spot: &Spot| if upright { spot.y } else { spot.x };
    spots.iter().map(axis)
}

/// Strefy leżące w podanych miejscach, od 0.0 z przodu do 1.0 z tyłu.
/// Kręgi biegną po nich od przodu po każdym naciśnięciu i kliknięciu.
pub fn zones(lighting: &Lighting, now: &Moment, spots: &[f32]) -> Option<Vec<Rgb>> {
    zones_for(Element::Mouse, lighting, now, spots)
}

/// Pozostałe efekty zachowują własne, lokalne współrzędne stref.
pub fn zones_for(
    element: Element,
    lighting: &Lighting,
    now: &Moment,
    spots: &[f32],
) -> Option<Vec<Rgb>> {
    let mut out = Vec::with_capacity(spots.len());
    zones_into(element, lighting, now, spots.iter().copied(), &mut out).then_some(out)
}

pub(crate) fn zones_into(
    element: Element,
    lighting: &Lighting,
    now: &Moment,
    spots: impl Iterator<Item = f32>,
    out: &mut Vec<Rgb>,
) -> bool {
    if lighting.effect == Effect::Device {
        out.clear();
        return false;
    }
    if lighting.effect == Effect::Desk {
        let phase = now.time * tempo::turns(lighting.speed);
        let ripple = |spot| {
            let point = now.layout.strip(element, spot);
            let tinted = lighting.tinted(spot, phase);
            Some(now.desk_color(point, &tinted).scale(lighting.brightness))
        };
        return fill(out, spots.map(ripple));
    }
    let hottest = now
        .heat
        .iter()
        .fold(now.click, |most, heat| most.max(*heat));
    let field = Field::new((FLAT / 2.0, 0.0), true);
    let brush = Brush::local(lighting, now, field);
    let volume = volume(now, lighting.effect);
    let lit = |(n, spot): (usize, f32)| {
        let at = Place {
            x: spot,
            y: 0.3,
            u: spot * FLAT,
            v: 0.0,
            seed: 1000 + n as u32,
        };
        color(&brush, &at, lighting.background, hottest, volume)
    };
    fill(out, spots.enumerate().map(lit))
}

/// Strefa Rival 5 najbliższa danemu miejscu.
pub fn nearest_zone(spot: f32) -> usize {
    let distance = |n: &usize| (SPOTS[*n] - spot).abs();
    (0..ZONES)
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moment::Input;

    fn lighting(effect: Effect) -> Lighting {
        Lighting {
            effect,
            color: Rgb(200, 0, 0),
            accent: Rgb(0, 0, 200),
            ..Default::default()
        }
    }

    fn step(moment: &mut Moment, down: Option<&str>, bass: u8) {
        let input = Input {
            down: |key: &crate::keys::Key| Some(key.name) == down,
            click: false,
            spectrum: vec![bass; 32],
            cooling: 0.4,
        };
        moment.step(0.05, input);
    }

    fn every() -> impl Iterator<Item = Effect> {
        Effect::GROUPS
            .into_iter()
            .flat_map(|(_, list)| list)
            .map(|(effect, _)| *effect)
    }

    #[test]
    fn device_effect_never_touches_the_hardware() {
        let own = BTreeMap::from([(26, Rgb(1, 2, 3))]);
        let moment = Moment::default();
        assert_eq!(keys(&lighting(Effect::Device), &own, &moment, false), None);
        assert_eq!(zones(&lighting(Effect::Device), &moment, &SPOTS), None);
    }

    #[test]
    fn own_key_color_wins_until_the_key_is_pressed() {
        let light = lighting(Effect::Reactive);
        let own = BTreeMap::from([(26, Rgb(1, 2, 3))]);
        let w = KEYS.iter().position(|k| k.hid == 26).unwrap();
        let mut moment = Moment::default();
        let colors = keys(&light, &own, &moment, true).unwrap();
        assert_eq!(colors.len(), KEYS.len());
        assert_eq!(keys(&light, &own, &moment, false).unwrap().len(), 84);
        assert_eq!((colors[w].1, colors[0].1), (Rgb(1, 2, 3), Rgb(200, 0, 0)));
        moment.heat[w] = 1.0;
        let colors = keys(&light, &own, &moment, false).unwrap();
        assert_eq!(colors[w].1, Rgb(0, 0, 200));
    }

    #[test]
    fn only_a_reactive_flash_can_hide_a_keys_own_color() {
        let own = BTreeMap::from([(26, Rgb(1, 2, 3))]);
        let mut moment = Moment::default();
        step(&mut moment, Some("W"), 0);
        let w = KEYS.iter().position(|k| k.hid == 26).unwrap();
        assert!(moment.heat[w] > 0.);
        for effect in [Effect::Solid, Effect::Gradient] {
            let colors = keys(&lighting(effect), &own, &moment, true).unwrap();
            assert_eq!(colors[w].1, own[&26]);
        }
    }

    #[test]
    fn escape_usage_stays_on_escape_even_with_empty_spots() {
        let spots = [
            Spot::new(0., 0.).under(41),
            Spot::new(0.1, 0.).under(58),
            Spot::new(1., 1.),
        ];
        let paint = |m: &Moment| points(&lighting(Effect::Usage), m, Board::FULL, &spots).unwrap();
        let mut moment = Moment::default();
        let before = paint(&moment);
        moment.usage[KEYS.iter().position(|k| k.hid == 41).unwrap()] = 1.;
        let after = paint(&moment);
        assert_ne!(before[0], after[0]);
        assert_eq!(before[1..], after[1..]);
        moment.usage[KEYS.iter().position(|k| k.hid == 58).unwrap()] = 0.15;
        let f1 = paint(&moment)[1];
        assert_ne!(f1, after[0]);
        assert_ne!(f1, before[1]);
    }

    /// Każdy efekt z listy świeci, a ruszają się dokładnie te, które mają.
    #[test]
    fn effects_that_claim_to_move_do_move() {
        let none = BTreeMap::new();
        for effect in every() {
            for palette in Palette::ALL.map(|(palette, _)| palette) {
                let light = Lighting {
                    palette,
                    ..lighting(effect)
                };
                let mut moment = Moment::default();
                let mut seen = Vec::new();
                let mut spots = Vec::new();
                for frame in 0..120 {
                    let typed = (frame % 8 < 2).then_some("G");
                    step(&mut moment, typed, if frame % 10 < 3 { 230 } else { 60 });
                    seen.push(keys(&light, &none, &moment, false));
                    spots.push(zones(&light, &moment, &SPOTS));
                }
                for frames in [
                    seen.iter().any(|colors| *colors != seen[0]),
                    spots.iter().any(|colors| *colors != spots[0]),
                ] {
                    assert_eq!(frames, animated(&light), "{effect:?} {palette:?}");
                }
                let dark = seen
                    .iter()
                    .flatten()
                    .flatten()
                    .all(|(_, c)| *c == Rgb::default());
                let unlit = matches!(effect, Effect::Off | Effect::Device);
                assert_eq!(dark, unlit, "{effect:?} {palette:?}");
            }
        }
    }

    #[test]
    fn only_marked_effects_need_keys_or_sound() {
        let none = BTreeMap::new();
        for effect in every() {
            let light = lighting(effect);
            let (mut still, mut busy) = (Moment::default(), Moment::default());
            let (mut keyed, mut heard) = (false, false);
            for frame in 0..60 {
                step(&mut still, None, 0);
                step(&mut busy, (frame % 8 < 2).then_some("G"), 0);
                keyed |= keys(&light, &none, &still, true) != keys(&light, &none, &busy, true);
            }
            let (mut still, mut busy) = (Moment::default(), Moment::default());
            for frame in 0..60 {
                step(&mut still, None, 0);
                step(&mut busy, None, if frame % 10 < 3 { 230 } else { 60 });
                heard |= keys(&light, &none, &still, true) != keys(&light, &none, &busy, true);
            }
            assert_eq!(
                (keyed, heard),
                (effect.needs_keys(), effect.needs_sound()),
                "{effect:?}"
            );
        }
    }

    /// Edytor pyta `Shape::spots_of`, silnik szuka bez przydzielania pamięci.
    #[test]
    fn keys_light_the_same_spots_as_in_the_editor() {
        use crate::lights::Shape;
        let boards = [
            (Board::FULL, 40, false),
            (Board::TENKEYLESS, 7, false),
            (Board::FULL, 30, true),
        ];
        let mut moment = Moment::default();
        moment.heat.fill(1.0);
        for (board, count, mapped) in boards {
            // Równe odstępy dają też klawisze dokładnie między dwiema diodami.
            let spot = |n: usize| {
                let spot = Spot::new((n % 10) as f32 / 9.0, (n / 10) as f32 / 4.0);
                if mapped && !n.is_multiple_of(3) {
                    spot.under(KEYS[n / 2].hid)
                } else {
                    spot
                }
            };
            let shape = Shape::board(board, (0..count).map(spot));
            let used = Used::new(Effect::Reactive, &moment, board, shape.spots());
            for (n, key) in KEYS.iter().enumerate() {
                let spots = shape.spots().iter().enumerate();
                let lit: Vec<_> = spots
                    .filter(|(at, spot)| used.keys(*at, spot).any(|k| k == n))
                    .map(|(at, _)| at)
                    .collect();
                assert_eq!(lit, shape.spots_of(key), "{}", key.name);
            }
        }
    }

    /// Okno pyta `lights::paint`, silnik maluje w buforze poprzedniej klatki.
    #[test]
    fn a_reused_frame_matches_the_preview() {
        use crate::lights::{Look, Renderer, Shape, paint};
        use crate::live::Frame;
        let spots = |tall: f32| (0..9).map(move |n| Spot::new(n as f32 / 8.0, tall * n as f32));
        let shapes = [
            Shape::Keys { full: true },
            Shape::Zones(spots(0.02).collect()),
            Shape::Zones(spots(0.12).collect()),
            Shape::board(Board::TENKEYLESS, spots(0.1)),
        ];
        let mut renderer = Renderer::default();
        renderer.moment.time = 12.3;
        let mut frame = Frame::default();
        for effect in [Effect::Rainbow, Effect::Device, Effect::Plasma] {
            let mut look = Look::default();
            look.lighting.effect = effect;
            look.zones.insert(2, Rgb(1, 2, 3));
            for shape in &shapes {
                for part in [Element::Keyboard, Element::Mouse, Element::Strip] {
                    let expected = paint(&renderer.moment, part, shape, &look);
                    let lit = renderer.paint_into(part, shape, &look, &mut frame);
                    assert_eq!(lit, !frame.is_empty());
                    assert_eq!(lit.then(|| frame.clone()), expected, "{effect:?} {part:?}");
                }
            }
        }
    }

    #[test]
    fn the_desk_reaches_its_corner() {
        let reach = Field::new(DESK.middle, false).reach;
        assert!((DESK.reach - reach).abs() < 0.00001);
    }

    #[test]
    fn ripple_runs_away_from_the_key() {
        let light = lighting(Effect::Ripple);
        let mut moment = Moment::default();
        step(&mut moment, Some("G"), 0);
        let lit = |moment: &Moment, name: &str| {
            let n = KEYS.iter().position(|k| k.name == name).unwrap();
            keys(&light, &BTreeMap::new(), moment, true).unwrap()[n].1.2
        };
        assert!(lit(&moment, "G") > 150 && lit(&moment, "L") == 0);
        for _ in 0..8 {
            step(&mut moment, None, 0);
        }
        assert!(lit(&moment, "L") > lit(&moment, "G"));
    }

    #[test]
    fn local_background_reaches_keys_and_zones_before_brightness() {
        for effect in [
            Effect::Comet,
            Effect::Desk,
            Effect::Breathe,
            Effect::Ripple,
            Effect::Reactive,
        ] {
            let light = Lighting {
                effect,
                background: Rgb(16, 20, 200),
                brightness: 0.5,
                ..Default::default()
            };
            let now = Moment::default();
            let base = light.background.scale(0.5);
            let strip = zones(&light, &now, &[0.5]).unwrap();
            assert_eq!(strip, vec![base], "{effect:?}");
            let keyboard = keys(&light, &BTreeMap::new(), &now, true).unwrap();
            assert!(keyboard.iter().any(|(_, rgb)| *rgb == base));
        }
    }

    #[test]
    fn flashes_fade_back_to_the_background() {
        let none = BTreeMap::new();
        for effect in [
            Effect::Reactive,
            Effect::Ripple,
            Effect::Cross,
            Effect::Beats,
        ] {
            let light = lighting(effect);
            let mut moment = Moment::default();
            let calm = keys(&light, &none, &moment, true);
            step(&mut moment, Some("G"), 230);
            step(&mut moment, None, 0);
            assert_ne!(keys(&light, &none, &moment, true), calm, "{effect:?}");
            // Cały czas sprawdzamy też koniec: błysk nie może wrócić.
            for frame in 0..100 {
                step(&mut moment, None, 0);
                if frame > 35 {
                    assert_eq!(
                        keys(&light, &none, &moment, true),
                        calm,
                        "{effect:?} {frame}"
                    );
                }
            }
        }
    }

    #[test]
    fn spectrum_rises_from_the_bottom_row() {
        let light = lighting(Effect::Spectrum);
        let mut moment = Moment::default();
        step(&mut moment, None, 128);
        let colors = keys(&light, &BTreeMap::new(), &moment, false).unwrap();
        let lit = |name: &str| {
            let n = KEYS.iter().position(|k| k.name == name).unwrap();
            colors[n].1 != Rgb::default()
        };
        assert!(lit("Spacja") && !lit("Esc"));
    }

    /// Całe pole nie może migać: osoby z padaczką światłoczułą źle znoszą
    /// więcej niż trzy błyski na sekundę.
    #[test]
    fn nothing_flashes_all_over_too_often() {
        let none = BTreeMap::new();
        for effect in every().filter(|e| !e.needs_sound()) {
            let light = Lighting {
                accent: Rgb(255, 255, 255),
                speed: 1.0,
                ..lighting(effect)
            };
            let mut moment = Moment::default();
            let (mut low, mut rising, mut flashes) = (1f32, false, 0);
            let mut high = 0f32;
            for _ in 0..200 {
                step(&mut moment, None, 0);
                let colors = keys(&light, &none, &moment, false).unwrap_or_default();
                let sum: f32 = colors
                    .iter()
                    .map(|(_, c)| c.0 as f32 + c.1 as f32 + c.2 as f32)
                    .sum();
                let level = sum / (765.0 * 84.0);
                if rising {
                    high = high.max(level);
                    if level < high - 0.1 {
                        (rising, low) = (false, level);
                    }
                } else {
                    low = low.min(level);
                    if level > low + 0.1 {
                        (rising, high) = (true, level);
                        flashes += 1;
                    }
                }
            }
            assert!(flashes <= 30, "{effect:?}: {flashes} w 10 s");
        }
    }
}
