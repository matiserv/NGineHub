//! Efekty pisane przez użytkownika. Skrypt opisuje kolor jednego punktu mapy,
//! a program liczy z niego obraz 64 × 36, który trafia na wszystkie urządzenia
//! tą samą drogą co obrazy. Język nie ma dostępu do plików, sieci, zegara ani
//! nazw klawiszy i nie zna pętli bez końca. Opis: `sdk/rgb-effect/README.md`.
use super::media::{HEIGHT, ImageFrame, WIDTH};
use super::{Impulse, Point, SyncFrame, SyncMode, SyncProfile, sync};
use crate::config::Rgb;
use crate::effects::{Inks, desktop_axis, paint};
use crate::i18n::language;
use crate::layout;
use compile::{Compiled, input};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

mod check;
mod compile;
mod library;
mod run;

pub use check::check;
pub use library::{EXAMPLES, Entry, Library};

pub const MAX_SOURCE: usize = 16 * 1024;
pub const MAX_KNOBS: usize = compile::MAX_KNOBS;
/// Skrypt widzi najnowsze naciśnięcia, reszta zwykle już zgasła.
const PRESSES: usize = 12;
/// Wspólny krok czasu. Procesy liczą obraz dla tych samych chwil.
const FRAME: u64 = 33;

/// Wskazanie skryptu w profilu. Skrót treści odróżnia wersje, a znaczniki
/// mówią silnikom, czy uruchamiać zegar, naciśnięcia i pomiar głośności.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Script {
    pub id: u64,
    pub time: bool,
    pub presses: bool,
    pub audio: bool,
}

impl Script {
    pub(super) fn animated(self) -> bool {
        self.time || self.presses || self.audio
    }

    pub(super) fn path(self, dir: &Path) -> PathBuf {
        dir.join(format!("rgb-effect-{:016x}.txt", self.id))
    }

    pub(super) fn save(self, dir: &Path, source: &str) -> io::Result<()> {
        if self.id != id(source) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        sync::replace(&self.path(dir), source.as_bytes())
    }

    /// Kopię mógł usunąć inny efekt, a skrypt nadal jest na liście. Bez niego
    /// zostaje jednolity kolor, dlatego błąd nie przerywa zapisu profilu.
    pub(super) fn restore(self, dir: &Path) {
        if self.load_from(dir).is_err()
            && let Some(source) = library::find(&dir.join(library::FOLDER), self.id)
        {
            let _ = self.save(dir, &source);
        }
    }

    /// Kopia zastosowanego skryptu. Zmieniona poza programem nie przejdzie.
    pub fn load(self) -> io::Result<String> {
        self.load_from(&sync::path("")?)
    }

    fn load_from(self, dir: &Path) -> io::Result<String> {
        let source = read(&self.path(dir))?;
        if id(&source) != self.id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(source)
    }
}

fn id(source: &str) -> u64 {
    let digest = Sha256::digest(source.as_bytes());
    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

fn read(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_SOURCE as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SOURCE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Tekst jest gotowy do pokazania w bieżącym języku.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub text: String,
}

impl Error {
    fn new(line: usize, text: impl Into<String>) -> Self {
        Self {
            line,
            text: text.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&crate::t!("scripts.error.line", self.line, self.text))
    }
}

/// Z czego korzysta skrypt. Edytor pokazuje tylko te ustawienia.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Uses {
    pub time: bool,
    pub presses: bool,
    pub audio: bool,
    pub size: bool,
    pub axis: bool,
    pub reverse: bool,
    pub color1: bool,
    pub color2: bool,
    pub palette: bool,
}

/// Własny suwak albo przełącznik. Profil przechowuje położenie 0–1.
#[derive(Clone, Debug, PartialEq)]
pub struct Knob {
    label: String,
    pub toggle: bool,
    from: f32,
    to: f32,
    start: f32,
}

impl Knob {
    pub fn label(&self) -> &str {
        translated(&self.label)
    }

    pub fn value(&self, position: f32) -> f32 {
        self.from + (self.to - self.from) * position.clamp(0., 1.)
    }
}

/// Napis może zawierać cztery wersje: `"polski|English|Deutsch|français"`.
fn translated(text: &str) -> &str {
    let mut parts = text.split('|').map(str::trim);
    let first = parts.clone().next().unwrap_or_default();
    parts
        .nth(language() as usize)
        .filter(|part| !part.is_empty())
        .unwrap_or(first)
}

#[derive(Debug)]
pub struct Program {
    id: u64,
    compiled: Compiled,
    canvas: Mutex<Canvas>,
}

/// Pamięć poprzedniej klatki, żeby następna nie przydzielała nowej.
#[derive(Debug)]
struct Canvas {
    regs: Vec<run::Row>,
    image: ImageFrame,
}

impl Program {
    pub fn parse(source: &str) -> Result<Self, Error> {
        if source.len() > MAX_SOURCE {
            return Err(Error::new(1, crate::t!("scripts.error.too_long")));
        }
        // Notatnik potrafi dopisać znacznik BOM na początku pliku.
        let compiled = compile::compile(source.trim_start_matches('\u{feff}'))?;
        Ok(Self {
            id: id(source),
            compiled,
            canvas: Mutex::new(Canvas {
                regs: Vec::new(),
                image: ImageFrame::black(),
            }),
        })
    }

    pub fn script(&self) -> Script {
        let uses = self.compiled.uses;
        Script {
            id: self.id,
            time: uses.time,
            presses: uses.presses,
            audio: uses.audio,
        }
    }

    pub fn name(&self) -> Option<&str> {
        Some(translated(&self.compiled.name)).filter(|name| !name.is_empty())
    }

    pub fn uses(&self) -> Uses {
        self.compiled.uses
    }

    pub fn knobs(&self) -> &[Knob] {
        &self.compiled.knobs
    }

    /// Wartości początkowe w kolejności zapisanej w skrypcie.
    pub fn defaults(&self) -> [f32; MAX_KNOBS] {
        let knobs = self.knobs();
        std::array::from_fn(|i| knobs.get(i).map_or(0., |knob| knob.start))
    }

    /// Część dopuszczalnego kosztu, od 0 do 1.
    pub fn load(&self) -> f32 {
        self.compiled.load
    }

    /// `place`: gdzie w punkcie obrazu liczyć kolor. Zwykle w jego środku.
    fn render(&self, profile: &SyncProfile, moment: Moment, place: Point) -> ImageFrame {
        let c = &self.compiled;
        let mut canvas = self.canvas.lock().unwrap_or_else(|e| e.into_inner());
        let Canvas { regs, image } = &mut *canvas;
        regs.clone_from(&c.regs);
        let fill = |regs: &mut [run::Row], reg: u16, value: f32| {
            regs[reg as usize] = [value; WIDTH];
        };
        for (x, v) in regs[input::X as usize].iter_mut().enumerate() {
            *v = (x as f32 + place.x) / WIDTH as f32;
        }
        fill(regs, input::TIME, moment.seconds);
        fill(regs, input::SIZE, profile.size);
        let direction = if profile.reverse { -1. } else { 1. };
        fill(regs, input::DIRECTION, direction);
        fill(regs, input::AUDIO, moment.audio);
        for (first, Rgb(r, g, b)) in [
            (input::COLOR1, profile.color),
            (input::COLOR2, profile.accent),
        ] {
            for (reg, v) in (first..).zip([r, g, b]) {
                fill(regs, reg, f32::from(v) / 255.);
            }
        }
        for (reg, (knob, position)) in (input::KNOBS..).zip(c.knobs.iter().zip(profile.knobs)) {
            fill(regs, reg, knob.value(position));
        }
        let shades = shades(profile, c.uses.palette);
        run::run(&c.once, regs, &shades);

        let pixels = image.pixels_mut();
        for y in 0..HEIGHT {
            fill(regs, input::Y, (y as f32 + place.y) / HEIGHT as f32);
            if c.uses.axis {
                for (x, v) in regs[input::ALONG as usize].iter_mut().enumerate() {
                    let along = desktop_axis(spot(x, y, place), profile.axis);
                    *v = if profile.reverse { 1. - along } else { along };
                }
            }
            let mut done = 0;
            for each in &c.loops {
                run::run(&c.rows[done..each.start], regs, &shades);
                for press in moment.presses {
                    for (reg, v) in (input::PRESS..).zip(press) {
                        fill(regs, reg, *v);
                    }
                    run::run(&c.rows[each.clone()], regs, &shades);
                }
                done = each.end;
            }
            run::run(&c.rows[done..], regs, &shades);
            run::store(pixels, y, regs, c.channels);
        }
        image.clone()
    }
}

/// Dane, które zmieniają się z klatki na klatkę.
struct Moment<'a> {
    seconds: f32,
    audio: f32,
    /// Położenie 0–1 i wiek w sekundach. Bez informacji, co naciśnięto.
    presses: &'a [[f32; 3]],
}

/// Najnowsze naciśnięcia, od ostatniego, i ich liczba.
fn newest(events: &[Impulse]) -> ([[f32; 3]; PRESSES], usize) {
    let mut list = [[0f32; 3]; PRESSES];
    let mut count = 0;
    for Impulse { origin, age } in events {
        let at = list[..count].partition_point(|[.., older]| older.total_cmp(age).is_le());
        if at < PRESSES {
            count = PRESSES.min(count + 1);
            list[at..count].rotate_right(1);
            list[at] = [origin.x / layout::WIDTH, origin.y / layout::HEIGHT, *age];
        }
    }
    (list, count)
}

const MIDDLE: Point = Point { x: 0.5, y: 0.5 };

fn spot(x: usize, y: usize, place: Point) -> Point {
    Point {
        x: (x as f32 + place.x) * layout::WIDTH / WIDTH as f32,
        y: (y as f32 + place.y) * layout::HEIGHT / HEIGHT as f32,
    }
}

fn center(x: usize, y: usize) -> Point {
    spot(x, y, MIDDLE)
}

/// Obraz gęstszy od tego, z którego biorą kolory diody. Na dużej miniaturze
/// widać wtedy cały wzór, a nie powiększone punkty.
pub struct Picture {
    fine: usize,
    colors: Vec<Rgb>,
}

impl Picture {
    pub fn at(&self, at: Point) -> Rgb {
        let place = |v: f32, whole: f32, count: usize| {
            let count = count * self.fine;
            ((v / whole * count as f32) as usize).min(count - 1)
        };
        let x = place(at.x, layout::WIDTH, WIDTH);
        let y = place(at.y, layout::HEIGHT, HEIGHT);
        self.colors[y * WIDTH * self.fine + x]
    }
}

impl Program {
    /// `width`: ile punktów ma pokazać rząd obrazu. Program liczy kilka
    /// zwykłych obrazów, każdy przesunięty o ułamek punktu.
    pub fn picture(&self, mut frame: SyncFrame, width: usize) -> Picture {
        let fine = width.div_ceil(WIDTH).clamp(1, 6);
        let row = WIDTH * fine;
        let mut colors = vec![Rgb::default(); row * HEIGHT * fine];
        for part in 0..fine * fine {
            let (i, j) = (part % fine, part / fine);
            let place = |n: usize| (n as f32 + 0.5) / fine as f32;
            let place = Point {
                x: place(i),
                y: place(j),
            };
            frame = frame.with_script_at(Some(self), place);
            for y in 0..HEIGHT {
                let row = &mut colors[(y * fine + j) * row..][..row];
                for (x, color) in row.iter_mut().skip(i).step_by(fine).enumerate() {
                    *color = frame.at(center(x, y));
                }
            }
        }
        Picture { fine, colors }
    }
}

fn shades(profile: &SyncProfile, used: bool) -> run::Shades {
    if !used {
        return [[0.; 3]; 256];
    }
    let inks = Inks::from(profile);
    std::array::from_fn(|i| {
        let Rgb(r, g, b) = paint(inks, i as f32 / 256.);
        [r, g, b].map(|v| f32::from(v) / 255.)
    })
}

impl SyncFrame {
    /// Bez programu zostaje jednolity kolor z profilu.
    pub fn with_script(self, program: Option<&Program>) -> Self {
        self.with_script_at(program, MIDDLE)
    }

    fn with_script_at(mut self, program: Option<&Program>, place: Point) -> Self {
        self.draw_script(program, place);
        self
    }

    pub(super) fn draw_script(&mut self, program: Option<&Program>, place: Point) {
        let (presses, count) = newest(&self.events);
        let image = program.map(|program| {
            let moment = Moment {
                seconds: self.scaled_seconds(),
                audio: self.audio_level(),
                presses: &presses[..count],
            };
            program.render(&self.profile, moment, place)
        });
        self.image = image;
    }
}

/// Jeden obraz na chwilę dla całego procesu. Hub potrafi mieć kilka wątków
/// urządzeń i każdy z nich liczyłby to samo.
#[derive(Default)]
struct Shared {
    program: Option<(u64, Program)>,
    retry: Option<(u64, u64)>,
    last: Option<(u64, SyncProfile, Option<ImageFrame>)>,
}

impl Shared {
    fn frame(
        &mut self,
        frame: SyncFrame,
        script: Script,
        now: u64,
        load: impl FnOnce(Script) -> io::Result<String>,
    ) -> SyncFrame {
        if let Some((at, profile, image)) = &self.last
            && *at == now
            && *profile == frame.profile
        {
            return frame.with_image(image.clone());
        }
        if self.program.as_ref().is_none_or(|(id, _)| *id != script.id) {
            self.program = None;
            let waiting = self
                .retry
                .is_some_and(|(id, at)| id == script.id && now < at);
            if !waiting {
                self.program = load(script)
                    .ok()
                    .and_then(|source| Program::parse(&source).ok())
                    .map(|program| (script.id, program));
                self.retry = Some((script.id, now.saturating_add(1000)));
            }
        }
        // Poprzedni obraz może już posłużyć jako bufor.
        self.last = None;
        let frame = frame.with_script(self.program.as_ref().map(|(_, program)| program));
        self.last = Some((now, frame.profile, frame.image()));
        frame
    }
}

/// Ostatni zegar w procesie zwalnia program i obraz.
#[derive(Default)]
pub(super) struct Input(Option<Arc<Mutex<Shared>>>);

impl Input {
    pub(super) fn moment(profile: &SyncProfile, now: u64) -> u64 {
        match profile.mode {
            SyncMode::Script(_) => now - now % FRAME,
            _ => now,
        }
    }

    pub(super) fn frame(&mut self, frame: SyncFrame, now: u64) -> SyncFrame {
        static SHARED: Mutex<Weak<Mutex<Shared>>> = Mutex::new(Weak::new());
        let profile = frame.profile;
        let SyncMode::Script(script) = profile.mode else {
            self.0 = None;
            return frame;
        };
        if !profile.enabled || profile.brightness == 0. || profile.intensity == 0. {
            self.0 = None;
            return frame;
        }
        let shared = self.0.get_or_insert_with(|| {
            let mut current = SHARED.lock().unwrap();
            current.upgrade().unwrap_or_else(|| {
                let shared = Arc::default();
                *current = Arc::downgrade(&shared);
                shared
            })
        });
        shared
            .lock()
            .unwrap()
            .frame(frame, script, now, Script::load)
    }
}

#[cfg(test)]
mod tests;
