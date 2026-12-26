//! Efekty świetlne. Liczy je silnik dla urządzeń i panel dla podglądu.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use crate::config::{Axis, Effect, Lighting, Palette, Rgb, Tint};
use crate::desk;
use crate::keys::{KEYS, width};
use crate::layout::Element;
use crate::lights::{Board, Spot, spots_of};
use crate::moment::{Moment, Spark};
use crate::noise::rnd;

/// Strefy Rival 5, do których odwołują się gry: kółko, cztery pary punktów
/// na paskach i logo, od przodu myszy do tyłu.
pub const ZONES: usize = 10;
pub const SPOTS: [f32; ZONES] = [0.05, 0.2, 0.2, 0.4, 0.4, 0.6, 0.6, 0.8, 0.8, 1.0];
/// Długość myszy w szerokościach klawisza: tak daleko biegną po niej kręgi.
const FLAT: f32 = 6.0;

pub fn animated(lighting: &Lighting) -> bool {
    !matches!(
        lighting.effect,
        Effect::Device | Effect::Off | Effect::Solid | Effect::Gradient
    )
}

/// Świecące miejsce: klawisz albo strefa myszy lub podkładki.
struct Place {
    /// Od 0.0 do 1.0, `y` rośnie w górę.
    x: f32,
    y: f32,
    /// To samo w szerokościach klawisza i rzędach od góry.
    u: f32,
    v: f32,
    middle: (f32, f32),
    seed: u32,
    /// Strefy leżą w jednej linii, więc „w górę” to dla nich „wzdłuż”.
    flat: bool,
}

impl Place {
    fn from_middle(&self) -> f32 {
        (self.u - self.middle.0).hypot(self.v - self.middle.1)
    }

    fn along(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Across => self.x,
            Axis::Center => self.from_middle() / self.middle.0.hypot(self.middle.1).max(0.1),
            _ if self.flat => self.x,
            Axis::Up => self.y,
            Axis::Diagonal => (self.x + self.y * 0.4) / 1.4,
        }
    }

    fn turn(&self) -> f32 {
        let (dx, dy) = (self.u - self.middle.0, (self.v - self.middle.1) * 1.6);
        dy.atan2(dx) / TAU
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
pub(crate) fn paint(light: &Lighting, t: f32) -> Rgb {
    let t = t.rem_euclid(1.0);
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
fn shade(light: &Lighting, t: f32) -> Rgb {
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
fn single(light: &Lighting, t: f32) -> Rgb {
    match light.palette {
        Palette::Own => light.color,
        _ => paint(light, t),
    }
}

/// Błysk na tle: własny drugi kolor albo przypadkowy z zestawu.
fn flash(light: &Lighting, amount: f32, seed: u32, back: f32) -> Rgb {
    if light.background != Rgb::default() {
        let front = if light.palette == Palette::Own {
            light.accent
        } else {
            paint(light, rnd(seed, 5))
        };
        return light.background.mix(front, amount);
    }
    match light.palette {
        Palette::Own => light.color.scale(back).mix(light.accent, amount),
        _ => paint(light, rnd(seed, 5)).scale(amount),
    }
}

/// Najjaśniejszy z błysków i jego numer.
fn brightest(sparks: &[Spark], glow: impl Fn(&Spark) -> f32) -> (f32, u32) {
    sparks.iter().fold((0.0, 0), |best, spark| {
        let glow = glow(spark);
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
#[derive(Clone, Copy)]
struct Sample<'a> {
    time: f32,
    volume: f32,
    local: Option<&'a Moment>,
}

impl<'a> Sample<'a> {
    fn local(now: &'a Moment, effect: Effect) -> Self {
        let volume = if matches!(effect, Effect::Volume | Effect::Sparks) {
            now.loudness()
        } else {
            0.
        };
        Self {
            time: now.time,
            volume,
            local: Some(now),
        }
    }
}

fn color(
    light: &Lighting,
    at: &Place,
    heat: f32,
    sparks: &[Spark],
    now: Sample<'_>,
) -> Option<Rgb> {
    let pace = light.speed.clamp(0.0, 1.0);
    let speed = 0.05 + pace * 0.6;
    let phase = now.time * if light.reverse { -speed } else { speed };
    // Upływ czasu w efektach bez kierunku.
    let flow = now.time * (0.3 + pace * 2.5);
    // Większy wzór to mniej powtórzeń.
    let dense = 2f32.powf((0.5 - light.size.clamp(0.0, 1.0)) * 4.0);
    let (x, y) = (at.x, at.y);
    let along = at.along(light.axis);
    let custom = (light.tint != Tint::Original).then(|| light.tinted(along, phase));
    let light = custom.as_ref().unwrap_or(light);
    // Mieszamy przed regulacją jasności. Czerń zachowuje poziomy spoczynkowe
    // starych profili, również w efektach z delikatną poświatą.
    let fade = |front: Rgb, amount: f32| light.background.mix(front, amount);
    let glow = |front: Rgb, level: f32, idle: f32| {
        if light.background == Rgb::default() {
            front.scale(idle + (1. - idle) * level)
        } else {
            fade(front, level)
        }
    };
    let color = match light.effect {
        Effect::Device => return None,
        Effect::Off => Rgb::default(),
        Effect::Solid => light.color,
        Effect::Desk => {
            let now = now.local?;
            let point = now.layout.keyboard(at.u, at.v);
            now.desk_color(point, light)
        }
        Effect::Gradient if light.tint != Tint::Original => light.color,
        Effect::Gradient => shade(light, if light.reverse { 1.0 - along } else { along }),

        Effect::Breathe => {
            let breath = 0.5 - 0.5 * (phase * TAU).cos();
            fade(single(light, phase.floor() * 0.23), breath)
        }
        Effect::Cycle => paint(light, phase * 0.5),
        Effect::Heartbeat => {
            let turn = (now.time * (0.6 + pace * 0.8)).fract();
            let bump = |at: f32, wide: f32| (-((turn - at) / wide).powi(2)).exp();
            let beat = bump(0.12, 0.05) + 0.7 * bump(0.34, 0.07);
            let far = if light.palette == Palette::Own {
                beat
            } else {
                along
            };
            glow(shade(light, far), beat, 0.12)
        }
        Effect::Aurora => {
            let drift = flow * 0.4;
            let veil =
                0.5 + 0.5 * (x * 7.0 * dense - drift * 0.9 + (drift * 0.5).sin() * 2.0).sin();
            let hue = 0.5 + 0.5 * (x * 3.0 * dense + drift * 0.6 + (y * 2.0 + drift).sin()).sin();
            glow(shade(light, hue), veil * (0.55 + 0.45 * y), 0.15)
        }
        Effect::Lava => {
            let field: f32 = (0..4)
                .map(|n| {
                    let own = |k: u32| rnd(n, k);
                    let cx = 0.5 + 0.5 * (flow * (0.25 + own(1) * 0.3) + own(2) * TAU).sin();
                    let cy = 0.5 + 0.6 * (flow * (0.3 + own(3) * 0.3) + own(4) * TAU).sin();
                    let (dx, dy) = ((x - cx) * 3.0 * dense, (y - cy) * dense);
                    0.1 / (dx * dx + dy * dy + 0.05)
                })
                .sum();
            shade(light, (field - 0.35) * 1.1)
        }
        Effect::Ocean => {
            let swell = (x * 7.0 * dense + flow * 1.1).sin() * 0.18
                + (x * 13.0 * dense - flow * 1.7).sin() * 0.09;
            if at.flat {
                shade(light, 0.4 + swell * 2.2)
            } else {
                let depth = 0.6 + swell - y;
                let foam = 1.0 - depth * 4.0;
                let water = shade(light, foam).scale(0.35 + 0.65 * foam.clamp(0.0, 1.0));
                fade(water, 1.0 + depth.min(0.0) * 9.0)
            }
        }
        Effect::Plasma => {
            let far = at.from_middle() * 0.35 * dense;
            let sum = (x * 6.0 * dense + flow).sin()
                + (y * 4.0 * dense - flow * 0.7).sin()
                + ((x + y) * 5.0 * dense + flow * 1.3).sin()
                + (far - flow * 0.9).sin();
            paint(light, sum / 8.0 + flow * 0.05)
        }

        Effect::Rainbow => {
            let slant = if light.axis == Axis::Across && !at.flat {
                y * 0.15
            } else {
                0.0
            };
            let hue = along * dense + slant - phase;
            if light.tint == Tint::Original {
                Rgb::hue(hue)
            } else {
                paint(light, hue)
            }
        }
        Effect::Wave => paint(light, along * dense - phase + 0.25),
        Effect::Stripes => {
            let turn = (along * 3.0 * dense - phase * 1.5).rem_euclid(1.0);
            // Brzeg pasa jest lekko rozmyty, żeby nie przeskakiwał po klawiszach.
            let edge = ((0.25 - (turn - 0.5).abs()) * 14.0 + 0.5).clamp(0.0, 1.0);
            shade(light, edge)
        }
        Effect::Comet => {
            let way = if light.reverse { -1.0 } else { 1.0 };
            let behind = (phase * 1.4 - along * way).rem_euclid(1.4);
            fade(
                single(light, phase.floor() * 0.23 + behind * 0.3),
                1.0 - behind * 2.2 * dense,
            )
        }
        Effect::Scanner => {
            let eye = 1.0 - (2.0 * (phase * 0.6).rem_euclid(1.0) - 1.0).abs();
            fade(
                single(light, along),
                1.0 - (along - eye).abs() * 5.0 * dense,
            )
        }
        Effect::Swirl => paint(light, at.turn() - phase + at.from_middle() * 0.06 * dense),
        Effect::Radar => {
            let way = if light.reverse { -1.0 } else { 1.0 };
            let behind = (phase * way - at.turn() * way).rem_euclid(1.0);
            fade(
                single(light, at.from_middle() * 0.08),
                1.0 - behind * 1.6 * dense.min(3.0),
            )
        }
        Effect::Fire => {
            // Trzy fale o niewspółmiernych okresach wyglądają jak przypadek.
            let t = now.time * (1.0 + pace * 5.0);
            let flicker = (x * 23.0 + t * 1.7).sin()
                + (x * 11.0 - t * 2.3).sin()
                + (x * 41.0 + t * 3.1).sin();
            let warmth = (1.15 - y + flicker * 0.14).clamp(0.0, 1.0);
            fade(shade(light, (warmth - 0.55) * 1.6), warmth)
        }
        Effect::Stars => {
            let run = now.time * (0.25 + pace) + rnd(at.seed, 1) * 9.0;
            let (turn, part) = (run.floor() as u32, run.fract());
            let lit = rnd(at.seed, turn.wrapping_add(11)) < 0.35;
            let glow = if lit { (part * PI).sin().powi(2) } else { 0.0 };
            fade(shade(light, rnd(at.seed, turn.wrapping_add(99))), glow)
        }
        Effect::Rain => {
            let column = if at.flat { 0 } else { at.u.floor() as u32 };
            let down = if at.flat { x } else { 1.0 - y };
            let fall = if light.reverse { 1.0 - down } else { down };
            let run =
                now.time * (0.3 + pace * 1.4) * (0.7 + 0.6 * rnd(column, 1)) + rnd(column, 2) * 9.0;
            let behind = run.fract() * 2.0 - fall;
            let falls = rnd(column, (run.floor() as u32).wrapping_add(40)) > 0.2;
            match behind {
                b if !falls || b < 0.0 => light.background,
                b if b < 0.18 => shade(light, 1.0),
                b => fade(shade(light, 0.0), 1.0 - (b - 0.18) * 1.5),
            }
        }
        Effect::Storm => {
            // Najwyżej jeden piorun na sekundę: szybsze błyski bywają groźne
            // dla osób z padaczką.
            let run = now.time * (0.3 + pace * 0.6);
            let (turn, part) = (run.floor() as u32, run.fract());
            let strikes = rnd(turn, 3) < 0.6;
            let glow = (-part * 11.0).exp();
            let near = (1.0 - (x - rnd(turn, 4)).abs() * 1.4).max(0.12);
            let glow = if strikes { glow * near } else { 0.0 };
            if light.background == Rgb::default() {
                shade(light, 0.0).scale(0.14).mix(shade(light, 1.0), glow)
            } else {
                fade(shade(light, 1.0), glow)
            }
        }

        Effect::Reactive if light.background != Rgb::default() => flash(light, heat, at.seed, 1.0),
        Effect::Reactive => match light.palette {
            Palette::Own => light.color.mix(light.accent, heat),
            _ => paint(light, along).scale(0.08 + 0.92 * heat),
        },
        Effect::Ripple => {
            let (glow, seed) = brightest(sparks, |spark| {
                let far = (at.u - spark.x).hypot(at.v - spark.y);
                let ring = 1.0 - (far - spark.age * (4.0 + pace * 14.0)).abs() * 0.75 * dense;
                ring.max(0.0) * (1.0 - spark.age / 1.6)
            });
            flash(light, glow, seed, 1.0)
        }
        Effect::Cross => {
            let (glow, seed) = brightest(sparks, |spark| {
                let (dx, dy) = ((at.u - spark.x).abs(), (at.v - spark.y).abs());
                let far = if dy < 0.5 {
                    dx
                } else if dx < 0.6 {
                    dy
                } else {
                    return 0.0;
                };
                let reached = far <= spark.age * (8.0 + pace * 30.0);
                if reached {
                    1.0 - spark.age * 1.3 - far * 0.04
                } else {
                    0.0
                }
            });
            flash(light, glow, seed, 1.0)
        }
        Effect::Typing => {
            // 420 uderzeń na minutę to już bardzo szybko.
            let level = now.local?.pace() / 420.0;
            fade(shade(light, along), (level - along) * 8.0 + 0.2)
        }
        Effect::Usage => {
            let now = now.local?;
            let used = if at.flat {
                now.usage.iter().fold(0f32, |most, usage| most.max(*usage))
            } else {
                KEYS.iter()
                    .position(|k| k.hid as u32 == at.seed)
                    .map_or(0.0, |n| now.usage[n])
            };
            glow(shade(light, used * 1.3), (used * 2.0).min(1.0), 0.2)
        }

        Effect::Spectrum => {
            let level = band(&now.local?.spectrum, x);
            if at.flat {
                fade(shade(light, level), level)
            } else {
                fade(shade(light, y), (level - y) * 6.0 + 0.6)
            }
        }
        Effect::Bands => fade(paint(light, x * 0.5), band(&now.local?.spectrum, x)),
        Effect::Volume => {
            let far = (x - 0.5).abs() * 2.0;
            fade(
                shade(light, far),
                (now.volume - far) * 6.0 + 0.3 * (now.volume * 10.).min(1.),
            )
        }
        Effect::Pulse => glow(single(light, now.time * 0.05), now.local?.bass(), 0.12),
        Effect::Beats => {
            let (glow, seed) = brightest(&now.local?.beats, |beat| {
                let ring =
                    1.0 - (at.from_middle() - beat.age * (5.0 + pace * 14.0)).abs() * 0.5 * dense;
                ring.max(0.0) * (1.0 - beat.age / 1.5)
            });
            flash(light, glow, seed, 0.12)
        }
        Effect::Sparks => {
            let run = now.time * 2.2 + rnd(at.seed, 1) * 9.0;
            let (turn, part) = (run.floor() as u32, run.fract());
            let lit = rnd(at.seed, turn.wrapping_add(11)) < now.volume * 0.9;
            let glow = if lit { 1.0 - part } else { 0.0 };
            fade(shade(light, rnd(at.seed, turn.wrapping_add(99))), glow)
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
        | Effect::Swirl => color.over(light.background),
        Effect::Ocean if at.flat => color.over(light.background),
        _ => color,
    };
    Some(color.scale(light.brightness))
}

/// Próbka tego samego wzoru na całej mapie. Ziarno zależy od miejsca,
/// więc nie zmienia się przy ponownym podłączeniu kontrolera.
pub(crate) fn desktop(light: &Lighting, point: desk::Point, time: f32, volume: f32) -> Rgb {
    let now = Sample {
        time,
        volume,
        local: None,
    };
    color(light, &desktop_place(point), 0., &[], now).unwrap_or_default()
}

pub(crate) fn desktop_axis(point: desk::Point, axis: Axis) -> f32 {
    desktop_place(point).along(axis)
}

fn desktop_place(point: desk::Point) -> Place {
    use crate::layout::{HEIGHT, WIDTH};
    Place {
        x: point.x / WIDTH,
        y: 1.0 - point.y / HEIGHT,
        u: point.x,
        v: point.y,
        middle: (WIDTH / 2., HEIGHT / 2.),
        seed: (point.y as u32) * 128 + point.x as u32,
        flat: false,
    }
}

/// `None`: klawiatura świeci sama. `full`: ma blok numeryczny.
pub fn keys(
    lighting: &Lighting,
    own: &BTreeMap<u8, Rgb>,
    now: &Moment,
    full: bool,
) -> Option<Vec<(u8, Rgb)>> {
    let wide = width(full);
    let sample = Sample::local(now, lighting.effect);
    KEYS.iter()
        .zip(&now.heat)
        .filter(|(key, _)| full || !key.is_numpad())
        .map(|(key, heat)| {
            let at = Place {
                x: key.x / wide,
                y: 1.0 - key.row as f32 / 5.0,
                u: key.x,
                v: key.row as f32,
                middle: (wide / 2.0, 2.5),
                seed: key.hid as u32,
                flat: false,
            };
            let base = color(lighting, &at, *heat, &now.presses, sample)?;
            // Własny kolor klawisza zakrywa efekt, ale nie błysk po naciśnięciu.
            let own = own
                .get(&key.hid)
                .filter(|_| *heat <= 0.0 && lighting.effect != Effect::Desk);
            Some((
                key.hid,
                own.map_or(base, |own| own.scale(lighting.brightness)),
            ))
        })
        .collect()
}

/// Diody w dowolnych miejscach klawiatury. Wzór układa się tak samo jak na
/// klawiszach. Klawiatura z kilkoma strefami reaguje na każdy klawisz, bo
/// odpowiada wtedy najbliższa dioda.
pub fn points(lighting: &Lighting, now: &Moment, board: Board, spots: &[Spot]) -> Option<Vec<Rgb>> {
    let sample = Sample::local(now, lighting.effect);
    let mut heat = vec![0f32; spots.len()];
    let mut favourite = vec![0; spots.len()];
    for (n, key) in KEYS.iter().enumerate() {
        if now.heat[n] == 0. && now.usage[n] == 0. {
            continue;
        }
        for at in spots_of(board, spots, key) {
            heat[at] = heat[at].max(now.heat[n]);
            if now.usage[n] >= now.usage[favourite[at]] {
                favourite[at] = n;
            }
        }
    }
    let lit = |(n, spot): (usize, &Spot)| {
        let (u, v) = board.grid((spot.x, spot.y));
        let seed = if lighting.effect == Effect::Usage {
            u32::from(KEYS[favourite[n]].hid)
        } else {
            2000 + n as u32
        };
        let at = Place {
            x: spot.x,
            y: 1.0 - spot.y,
            u,
            v,
            middle: board.grid((0.5, 0.5)),
            seed,
            flat: false,
        };
        color(lighting, &at, heat[n], &now.presses, sample)
    };
    spots.iter().enumerate().map(lit).collect()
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
    if lighting.effect == Effect::Device {
        return None;
    }
    if lighting.effect == Effect::Desk {
        return Some(
            spots
                .iter()
                .map(|&spot| {
                    let point = now.layout.strip(element, spot);
                    let tinted = lighting.tinted(spot, now.time * (0.05 + lighting.speed * 0.6));
                    now.desk_color(point, &tinted).scale(lighting.brightness)
                })
                .collect(),
        );
    }
    let hottest = now
        .heat
        .iter()
        .fold(now.click, |most, heat| most.max(*heat));
    let sparks: Vec<Spark> = now
        .presses
        .iter()
        .chain(&now.clicks)
        .map(|spark| Spark {
            x: 0.0,
            y: 0.0,
            ..*spark
        })
        .collect();
    let places = spots.iter().enumerate().map(|(n, spot)| Place {
        x: *spot,
        y: 0.3,
        u: spot * FLAT,
        v: 0.0,
        middle: (FLAT / 2.0, 0.0),
        seed: 1000 + n as u32,
        flat: true,
    });
    let sample = Sample::local(now, lighting.effect);
    places
        .map(|at| color(lighting, &at, hottest, &sparks, sample))
        .collect()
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
