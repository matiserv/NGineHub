//! Animacje. Wszystkie poza grą w życie i kotem liczą obraz z samego czasu,
//! więc nie muszą niczego pamiętać między klatkami.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::time::Duration;

use ngine_core::noise::{rnd, smooth};
use ngine_core::oled::{Font, Live, Scene};

use super::bitmap::Bitmap;
use super::text::Fonts;

/// To, czego nie da się policzyć z samego czasu.
#[derive(Default)]
pub struct Memory {
    life: HashMap<(usize, usize), Life>,
    keys: Option<u32>,
    typed: Option<Duration>,
}

impl Memory {
    pub fn draw(
        &mut self,
        out: &mut Bitmap,
        scene: Scene,
        live: &Live,
        now: Duration,
        fonts: &mut Fonts,
    ) {
        // Reszta z dzielenia pilnuje dokładności ułamków po wielu dniach.
        let t = (now.as_millis() % 36_000_000) as f32 / 1000.0;
        match scene {
            Scene::Cat => self.cat(out, live, now, t),
            Scene::Life => self.life(out, now),
            Scene::Bounce => {
                let text = fonts.render(&live.time.clock(false, false), Font::Bahnschrift, 20);
                let room = |all: usize, own: usize| all as f32 - own as f32;
                let x = bounce(t * 11.0, room(out.width(), text.width()));
                let y = bounce(t * 7.0, room(out.height(), text.height()));
                out.stamp(&text, x.round() as i32, y.round() as i32, false);
            }
            Scene::Eyes => eyes(out, t),
            Scene::Matrix => matrix(out, t),
            Scene::Stars => stars(out, t),
            Scene::Snow => snow(out, t),
            Scene::Rain => rain(out, t),
            Scene::Fire => shaded(out, |x, y, _, h| {
                let up = (h - y) / h.max(1.0);
                let flame = smooth(x / 7.0, y / 9.0 + t * 5.0) * 0.65
                    + smooth(x / 3.0, y / 4.0 + t * 9.0) * 0.35;
                flame * 1.5 - up * 1.05 + 0.12
            }),
            Scene::Plasma => shaded(out, |x, y, w, h| {
                let far = (x - w / 2.0).hypot(y - h / 2.0);
                let sum = (x * 0.09 + t).sin()
                    + (y * 0.13 - t * 0.8).sin()
                    + ((x + y) * 0.07 + t * 1.2).sin()
                    + (far * 0.16 - t * 1.7).sin();
                0.5 + sum * 0.24
            }),
            Scene::Waves => waves(out, t),
            Scene::Tunnel => tunnel(out, t),
            Scene::Cube => cube(out, t),
            Scene::Fireworks => fireworks(out, t),
            Scene::Aquarium => aquarium(out, t),
            Scene::Pong => pong(out, t),
            Scene::Cardiogram => cardiogram(out, t),
        }
    }

    fn cat(&mut self, out: &mut Bitmap, live: &Live, now: Duration, t: f32) {
        if self.keys.is_some_and(|keys| keys != live.keys) {
            self.typed = Some(now);
        }
        self.keys = Some(live.keys);
        let since = self.typed.map(|at| now.saturating_sub(at).as_secs_f32());
        let hits = since.is_some_and(|s| s < 0.12);
        let asleep = since.is_none_or(|s| s > 60.0);
        draw_cat(out, hits.then_some(live.keys.is_multiple_of(2)), asleep, t);
    }

    fn life(&mut self, out: &mut Bitmap, now: Duration) {
        let size = ((out.width() / 2).max(1), (out.height() / 2).max(1));
        // Zmiana rozmiaru w edytorze tworzy nowe plansze, stare są zbędne.
        if self.life.len() > 8 && !self.life.contains_key(&size) {
            self.life.clear();
        }
        let life = self
            .life
            .entry(size)
            .or_insert_with(|| Life::new(size, now, 1));
        if now.saturating_sub(life.at) >= Duration::from_millis(110) {
            life.next(now);
        }
        for (n, _) in life.cells.iter().enumerate().filter(|(_, on)| **on) {
            out.fill((n % size.0 * 2) as i32, (n / size.0 * 2) as i32, 2, 2, true);
        }
    }
}

struct Life {
    size: (usize, usize),
    cells: Vec<bool>,
    before: Vec<bool>,
    at: Duration,
    born: Duration,
    round: u32,
}

impl Life {
    fn new(size: (usize, usize), now: Duration, round: u32) -> Self {
        let cells = (0..size.0 * size.1)
            .map(|n| rnd(n as u32, round) < 0.3)
            .collect();
        Self {
            size,
            cells,
            before: Vec::new(),
            at: now,
            born: now,
            round,
        }
    }

    /// Plansza jest zawinięta, więc szybowce wracają z drugiej strony.
    fn next(&mut self, now: Duration) {
        let (w, h) = self.size;
        let near = |x: usize, y: usize| {
            let around = [
                (w - 1, h - 1),
                (0, h - 1),
                (1, h - 1),
                (w - 1, 0),
                (1, 0),
                (w - 1, 1),
                (0, 1),
                (1, 1),
            ];
            around
                .iter()
                .filter(|(dx, dy)| self.cells[(y + dy) % h * w + (x + dx) % w])
                .count()
        };
        let next: Vec<bool> = (0..w * h)
            .map(|n| match near(n % w, n / w) {
                3 => true,
                2 => self.cells[n],
                _ => false,
            })
            .collect();
        let stuck = next == self.cells || next == self.before;
        if stuck || now.saturating_sub(self.born) > Duration::from_secs(45) {
            *self = Self::new(self.size, now, self.round + 1);
            return;
        }
        self.before = std::mem::replace(&mut self.cells, next);
        self.at = now;
    }
}

/// Droga tam i z powrotem między 0 a `room`.
fn bounce(way: f32, room: f32) -> f32 {
    if room <= 0.0 {
        return room / 2.0;
    }
    room - (way.rem_euclid(room * 2.0) - room).abs()
}

/// Jasność 0.0–1.0 oddana gęstością kropek.
fn shaded(out: &mut Bitmap, light: impl Fn(f32, f32, f32, f32) -> f32) {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    let (w, h) = (out.width() as f32, out.height() as f32);
    for y in 0..out.height() {
        for x in 0..out.width() {
            let edge = (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.0;
            out.set(x, y, light(x as f32, y as f32, w, h) > edge);
        }
    }
}

fn matrix(out: &mut Bitmap, t: f32) {
    let rows = out.height() as i32 / 6 + 1;
    for column in 0..out.width() as u32 / 5 + 1 {
        let pace = 5.0 + rnd(column, 1) * 9.0;
        let length = 4 + (rnd(column, 2) * 6.0) as i32;
        let head = (t * pace + rnd(column, 3) * 60.0) as i32 % (rows + length + 3);
        for back in 0..length {
            let row = head - back;
            if row < 0 || row >= rows {
                continue;
            }
            // Znak na końcu ogona rozpada się na pojedyncze kropki.
            let whole = 1.0 - (back as f32 / length as f32).powi(2);
            let change = (t * 3.0 * rnd(column, row as u32 + 9)) as u32;
            for bit in 0..12u32 {
                let own = column * 977 + row as u32 * 31 + change * 7;
                if rnd(own, bit) < 0.55 && (back == 0 || rnd(own + 1, bit) < whole) {
                    let (x, y) = (column * 5 + bit % 3, row as u32 * 6 + bit / 3);
                    out.plot(x as i32, y as i32, true);
                }
            }
        }
    }
}

fn stars(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    for n in 0..(w * h / 70.0).ceil() as u32 {
        let run = t * 0.35 + rnd(n, 1);
        let turn = run.floor() as u32;
        let depth = 1.0 - run.fract() * 0.97;
        let angle = rnd(n, turn.wrapping_mul(3) + 2) * TAU;
        let start = 0.04 + rnd(n, turn.wrapping_mul(3) + 3) * 0.3;
        let at = |depth: f32| {
            let far = start / depth * w;
            (w / 2.0 + angle.cos() * far, h / 2.0 + angle.sin() * far)
        };
        // Bliskie gwiazdy zostawiają smugę.
        out.line(at(depth), at((depth + 0.05).min(1.0)));
    }
}

fn snow(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    for n in 0..(w * h / 130.0).ceil() as u32 {
        let near = rnd(n, 1);
        let y = (rnd(n, 2) * h + t * (4.0 + near * 11.0)).rem_euclid(h + 2.0) - 1.0;
        let sway = (t * (0.6 + rnd(n, 3)) + rnd(n, 4) * TAU).sin() * 3.0;
        let x = (rnd(n, 5) * w + sway).rem_euclid(w);
        let side = if near > 0.75 { 2 } else { 1 };
        out.fill(x as i32, y as i32, side, side, true);
    }
}

fn rain(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    for n in 0..(w * h / 130.0).ceil() as u32 {
        let run = t * (1.1 + rnd(n, 1) * 0.9) + rnd(n, 2) * 9.0;
        let (turn, part) = (run.floor() as u32, run.fract());
        let x = rnd(n, turn.wrapping_add(7)) * (w + 8.0);
        let fall = part * 1.25 * h;
        if fall < h - 1.0 {
            out.line(
                (x - fall * 0.12, fall),
                (x - (fall + 5.0) * 0.12, (fall + 5.0).min(h - 1.0)),
            );
        } else {
            // Kropla rozpryskuje się na dwie strony.
            let wide = ((fall - h) / h * 16.0) as i32 + 1;
            let foot = (x - h * 0.12) as i32;
            for side in [-wide, wide] {
                out.plot(foot + side, h as i32 - 2 - (wide == 2) as i32, true);
            }
        }
    }
}

fn waves(out: &mut Bitmap, t: f32) {
    let h = out.height() as f32;
    for x in 0..out.width() {
        let at = x as f32;
        let line = |n: f32| {
            let swell = (at * (0.05 + n * 0.012) + t * (1.6 - n * 0.4) + n * 2.0).sin()
                + 0.4 * (at * 0.13 - t * 1.1 + n).sin();
            h * (0.35 + n * 0.2) + swell * h * 0.11
        };
        let lines = [line(0.0), line(1.0), line(2.0)];
        for y in 0..out.height() {
            let under = lines.iter().filter(|line| y as f32 > **line).count();
            let crest = lines.iter().any(|line| (y as f32 - line).abs() < 0.8);
            let fill = match under {
                0 => false,
                1 => x % 4 == 0 && y % 4 == 0,
                2 => (x + y) % 4 == 0,
                _ => (x + y) % 2 == 0,
            };
            out.set(x, y, crest || fill);
        }
    }
}

fn tunnel(out: &mut Bitmap, t: f32) {
    let sway = ((t * 0.7).sin() * 0.12, (t * 0.9).cos() * 0.12);
    shaded(out, |x, y, w, h| {
        let (dx, dy) = (x - w * (0.5 + sway.0), y - h * (0.5 + sway.1));
        let far = dx.hypot(dy).max(0.5);
        let ring = (h * 0.9 / far + t * 2.0).rem_euclid(2.0) < 1.0;
        let side = (dy.atan2(dx) / TAU * 12.0 + t * 0.8).rem_euclid(2.0) < 1.0;
        // Im dalej w głąb, tym ciemniej.
        if ring == side {
            (far / h * 2.2).min(1.0)
        } else {
            0.0
        }
    });
}

fn cube(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let size = w.min(h) * 0.72;
    let corner = |n: usize| {
        let side = |bit: usize| if n >> bit & 1 == 1 { 0.5 } else { -0.5 };
        let (x, y, z) = (side(0), side(1), side(2));
        let (a, b) = (t * 0.9, t * 0.6);
        let (x, z) = (x * a.cos() - z * a.sin(), x * a.sin() + z * a.cos());
        let (y, z) = (y * b.cos() - z * b.sin(), y * b.sin() + z * b.cos());
        let near = 1.9 / (2.4 + z);
        (w / 2.0 + x * size * near, h / 2.0 + y * size * near)
    };
    for n in 0..8usize {
        for bit in (0..3).filter(|bit| n >> bit & 1 == 0) {
            out.line(corner(n), corner(n | 1 << bit));
        }
    }
}

fn fireworks(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    for rocket in 0..3u32 {
        let run = t * 0.42 + rocket as f32 / 3.0 + 0.5;
        let (turn, part) = (run.floor() as u32, run.fract());
        let own = |k: u32| rnd(turn * 3 + rocket, k);
        let (x, top) = (w * (0.15 + own(1) * 0.7), h * (0.18 + own(2) * 0.3));
        if part < 0.3 {
            let y = h - (h - top) * (part / 0.3);
            out.line((x, y), (x, (y + 3.0).min(h - 1.0)));
            continue;
        }
        let age = (part - 0.3) / 0.7;
        let reach = h * (0.28 + own(3) * 0.2) * (1.0 - (1.0 - age).powi(3));
        for n in 0..26u32 {
            if rnd(n, turn + 50) < (age - 0.35) * 1.6 {
                continue;
            }
            let angle = n as f32 / 26.0 * TAU;
            let far = reach * if n % 2 == 0 { 1.0 } else { 0.6 };
            let drop = age * age * h * 0.25;
            let at = |far: f32, drop: f32| (x + angle.cos() * far, top + angle.sin() * far + drop);
            // Iskra ciągnie ogon, który znika razem z rozpędem.
            out.line(at(far, drop), at(far * (0.45 + age * 0.5), drop * 0.8));
        }
    }
}

fn eyes(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    // Co chwilę inne spojrzenie, a przejście między nimi jest płynne.
    let look = |turn: u32| match rnd(turn, 1) {
        r if r < 0.35 => (0.0, 0.0),
        _ => (rnd(turn, 2) * 2.0 - 1.0, rnd(turn, 3) * 1.6 - 0.8),
    };
    let run = t / 1.7;
    let (turn, part) = (run.floor() as u32 + 1, run.fract());
    let (from, to) = (look(turn - 1), look(turn));
    let ease = (part * 7.0).min(1.0);
    let (lx, ly) = (
        from.0 + (to.0 - from.0) * ease,
        from.1 + (to.1 - from.1) * ease,
    );
    let blink = (t / 3.3).fract() * 3.3;
    let open = if blink < 0.24 {
        ((blink - 0.12).abs() / 0.12).max(0.06)
    } else {
        1.0
    };
    let (rx, ry) = ((h * 0.36).min(w * 0.18), h * 0.4);
    for side in [-1.0, 1.0] {
        let cx = w / 2.0 + side * rx * 1.35 + lx * rx * 0.2;
        let cy = h / 2.0 + ly * h * 0.05;
        let (px, py) = (cx + lx * rx * 0.42, cy + ly * ry * 0.42);
        for y in 0..out.height() {
            for x in 0..out.width() {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let white = ((fx - cx) / rx).powi(2) + ((fy - cy) / (ry * open)).powi(2) <= 1.0;
                let pupil = (fx - px).hypot(fy - py) <= rx * 0.46;
                let shine = (fx - px + rx * 0.16).hypot(fy - py + rx * 0.18) <= rx * 0.13;
                if white && (!pupil || shine) {
                    out.set(x, y, true);
                }
            }
        }
    }
}

const FISH: [&[u8]; 2] = [
    b"#...####..|##.######.|.######.##|##.######.|#...####..",
    b"#..##.|.####.|#..##.",
];

fn aquarium(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    for n in 0..5u32 {
        let shape = FISH[(n % 2) as usize];
        let rows: Vec<&[u8]> = shape.split(|byte| *byte == b'|').collect();
        let long = rows[0].len() as f32;
        let run = t * (6.0 + rnd(n, 1) * 9.0) / (w + long * 2.0) + rnd(n, 2);
        let (turn, part) = (run.floor() as u32, run.fract());
        let left = rnd(n, turn + 5) < 0.5;
        let way = part * (w + long * 2.0) - long;
        let x = if left { w - way - long } else { way };
        let depth = 0.08 + rnd(n, turn + 20) * 0.62;
        let y = h * depth + (t * 1.5 + n as f32).sin() * 1.5;
        for (dy, row) in rows.iter().enumerate() {
            for (dx, byte) in row.iter().enumerate() {
                let dx = if left { row.len() - 1 - dx } else { dx };
                if *byte == b'#' {
                    out.plot(x as i32 + dx as i32, y as i32 + dy as i32, true);
                }
            }
        }
    }
    for n in 0..6u32 {
        let run = t * (0.12 + rnd(n, 31) * 0.12) + rnd(n, 32);
        let x = w * rnd(n, 33) + (t * 2.0 + n as f32).sin() * 1.5;
        let y = h * (1.0 - run.fract());
        out.frame(x as i32, y as i32, 2 + (n % 2) as i32, 2 + (n % 2) as i32);
    }
    // Wodorosty i dno.
    for n in 0..(w / 16.0).ceil() as u32 {
        let foot = n as f32 * 16.0 + rnd(n, 41) * 10.0;
        for up in 0..(h * (0.12 + rnd(n, 42) * 0.22)) as i32 {
            let sway = (t * 1.2 + up as f32 * 0.35 + n as f32).sin() * up as f32 * 0.12;
            out.plot((foot + sway) as i32, h as i32 - 1 - up, true);
        }
    }
    out.fill(0, h as i32 - 1, w as i32, 1, true);
}

fn pong(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let bat = (h * 0.28).max(3.0);
    let x = 3.0 + bounce(t * 46.0, w - 9.0);
    let y = bounce(t * 27.0, h - 3.0);
    // Rakietki znają drogę piłki, ale spóźniają się, gdy jest daleko.
    for (side, away) in [(0.0, x / w), (w - 2.0, 1.0 - x / w)] {
        let lag = bounce((t - away * 0.5) * 27.0, h - 2.0);
        let aim = y + (lag - y) * away;
        let top = (aim + 1.0 - bat / 2.0).min(h - bat).max(0.0);
        out.fill(side as i32, top as i32, 2, bat as i32, true);
    }
    for dash in (0..h as i32).step_by(6) {
        out.fill(w as i32 / 2, dash, 1, 3, true);
    }
    out.fill(x as i32, y as i32, 3, 3, true);
}

fn cardiogram(out: &mut Bitmap, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    let bump = |at: f32, middle: f32, wide: f32| (-((at - middle) / wide).powi(2)).exp();
    let trace = |x: f32| {
        let at = (x / 58.0).rem_euclid(1.0);
        let beat = 0.13 * bump(at, 0.25, 0.04) - 0.14 * bump(at, 0.39, 0.012)
            + bump(at, 0.42, 0.014)
            - 0.3 * bump(at, 0.455, 0.014)
            + 0.22 * bump(at, 0.66, 0.05);
        h * 0.68 - beat * h * 0.58
    };
    // Kreska biegnie od lewej i zamazuje to, co narysowała poprzednio.
    let run = t * 42.0;
    let head = run.rem_euclid(w);
    for x in 0..out.width() {
        let back = (head - x as f32).rem_euclid(w);
        if back > w * 0.88 {
            continue;
        }
        let at = run - back;
        out.line((x as f32, trace(at - 1.0)), (x as f32, trace(at)));
    }
    out.fill(head as i32 - 1, trace(run) as i32 - 1, 3, 3, true);
}

/// Kot za klawiaturą: łapki trafiają w klawisze razem z użytkownikiem.
fn draw_cat(out: &mut Bitmap, paw: Option<bool>, asleep: bool, t: f32) {
    let (w, h) = (out.width() as f32, out.height() as f32);
    // Rysunek ma 64 na 40 i rośnie razem z polem.
    let size = (w / 64.0).min(h / 40.0);
    let left = (w - 64.0 * size) / 2.0;
    let breath = if asleep { (t * 1.6).sin() * 0.7 } else { 0.0 };
    let at = |x: f32, y: f32| (left + x * size, h - (40.0 - y) * size);
    let path = |out: &mut Bitmap, points: &[(f32, f32)]| {
        for pair in points.windows(2) {
            out.line(at(pair[0].0, pair[0].1), at(pair[1].0, pair[1].1));
        }
    };
    let b = breath;
    // Głowa z uszami.
    let head = [
        (11.0, 30.0),
        (11.5, 20.0 + b),
        (13.0, 13.0 + b),
        (14.0, 4.0 + b),
        (21.0, 9.0 + b),
        (32.0, 8.0 + b),
        (43.0, 9.0 + b),
        (50.0, 4.0 + b),
        (51.0, 13.0 + b),
        (52.5, 20.0 + b),
        (53.0, 30.0),
    ];
    path(out, &head);
    let blink = !asleep && (t / 4.1).fract() < 0.04;
    for x in [23.0, 41.0] {
        if asleep || blink {
            path(
                out,
                &[(x - 2.5, 18.0 + b), (x, 19.2 + b), (x + 2.5, 18.0 + b)],
            );
        } else {
            let (cx, cy) = at(x, 17.5);
            let r = (1.7 * size).max(1.0);
            for y in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
                for x in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
                    if (x as f32 - cx).hypot(y as f32 - cy) <= r {
                        out.plot(x, y, true);
                    }
                }
            }
        }
    }
    path(
        out,
        &[
            (28.5, 21.5 + b),
            (30.0, 23.0 + b),
            (32.0, 21.5 + b),
            (34.0, 23.0 + b),
            (35.5, 21.5 + b),
        ],
    );
    for (x, way) in [(16.0, -1.0), (48.0, 1.0)] {
        path(out, &[(x, 20.5 + b), (x + way * 7.0, 19.0 + b)]);
        path(out, &[(x, 22.5 + b), (x + way * 7.0, 23.5 + b)]);
    }
    // Klawiatura.
    path(
        out,
        &[
            (4.0, 34.0),
            (60.0, 34.0),
            (62.0, 39.0),
            (2.0, 39.0),
            (4.0, 34.0),
        ],
    );
    for n in 0..11 {
        let x = 7.0 + n as f32 * 5.0;
        path(out, &[(x, 36.5), (x + 2.5, 36.5)]);
    }
    // Łapki: uniesiona czeka, opuszczona leży na klawiszach.
    for (right, x) in [(false, 18.0), (true, 46.0)] {
        let low = asleep || paw == Some(right);
        let y = if low { 33.0 } else { 26.5 };
        let (cx, cy) = at(x, y);
        let (rx, ry) = (4.2 * size, 3.0 * size);
        for py in (cy - ry).floor() as i32..=(cy + ry).ceil() as i32 {
            for px in (cx - rx).floor() as i32..=(cx + rx).ceil() as i32 {
                let far = ((px as f32 - cx) / rx).powi(2) + ((py as f32 - cy) / ry).powi(2);
                if far <= 1.0 {
                    // Wypełnione tło zakrywa kreski głowy pod łapką.
                    let rim = far > 1.0 - 2.2 / rx.max(3.0);
                    out.plot(px, py, rim || low && !asleep);
                }
            }
        }
    }
    if asleep {
        for n in 0..3 {
            let run = (t * 0.35 + n as f32 / 3.0).fract();
            let (x, y) = at(52.0 + run * 9.0 + (run * PI * 3.0).sin(), 14.0 - run * 13.0);
            let side = (1.5 + run * 2.5) * size.max(0.8);
            out.line((x, y), (x + side, y));
            out.line((x + side, y), (x, y + side));
            out.line((x, y + side), (x + side, y + side));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        memory: &mut Memory,
        scene: Scene,
        size: (usize, usize),
        live: &Live,
        ms: u64,
    ) -> Bitmap {
        let mut out = Bitmap::new(size.0, size.1);
        let now = Duration::from_millis(ms);
        memory.draw(&mut out, scene, live, now, &mut Fonts::default());
        out
    }

    #[test]
    fn every_scene_moves_and_never_fills_the_screen() {
        let live = Live::example();
        for scene in Scene::ALL.map(|(scene, _)| scene) {
            for size in [(128, 64), (128, 40)] {
                let mut memory = Memory::default();
                let frames: Vec<_> = (0..40)
                    .map(|n| frame(&mut memory, scene, size, &live, n * 120))
                    .collect();
                let changes = frames.windows(2).filter(|pair| pair[0] != pair[1]).count();
                // Oczy zatrzymują wzrok, reszta rusza się prawie cały czas.
                let least = if scene == Scene::Eyes { 6 } else { 15 };
                assert!(changes >= least, "{scene:?} {size:?} {changes}");
                for image in &frames {
                    let lit = image.lit() as f32 / (size.0 * size.1) as f32;
                    // Mniej świecących punktów to wolniejsze zużycie ekranu.
                    assert!((0.002..0.75).contains(&lit), "{scene:?} {size:?} {lit}");
                }
            }
        }
    }

    #[test]
    fn odd_sizes_and_long_runs_never_panic() {
        let live = Live::default();
        let mut memory = Memory::default();
        for scene in Scene::ALL.map(|(scene, _)| scene) {
            for size in [(1, 1), (2, 3), (1, 64), (128, 1), (256, 128)] {
                for ms in [0, 999, 86_400_000 * 40] {
                    frame(&mut memory, scene, size, &live, ms);
                }
            }
        }
    }

    #[test]
    fn the_cat_hits_with_alternating_paws_and_falls_asleep() {
        let mut memory = Memory::default();
        let mut live = Live::example();
        let mut at = |keys: u32, ms: u64| {
            live.keys = keys;
            frame(&mut memory, Scene::Cat, (128, 52), &live, ms)
        };
        at(5, 1000);
        let (left, right) = (at(6, 1500), at(7, 1600));
        let waiting = at(7, 2000);
        assert!(left != right && left != waiting && right != waiting);
        assert_eq!(waiting, at(7, 2100));
        assert_ne!(waiting, at(7, 90_000));
    }

    #[test]
    fn life_starts_over_before_it_gets_boring() {
        let mut life = Life::new((64, 32), Duration::ZERO, 1);
        for step in 1..500u64 {
            life.next(Duration::from_millis(step * 110));
        }
        assert!(life.round > 1 && life.cells.iter().any(|on| *on));
    }
}
