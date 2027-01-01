//! Wygląd świateł jednego urządzenia. Wszystkie marki mają ten sam katalog
//! efektów, te same ustawienia i ten sam zapis. Integracja podaje tylko, gdzie
//! są diody, i wysyła do nich gotowe kolory.

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::config::{Effect, Lighting, Rgb};
use crate::desk::DeskInput;
use crate::device::{Error, LightZone};
use crate::effects;
use crate::keys::Key;
use crate::layout::{Element, LayoutCache};
use crate::live::Frame;
use crate::moment::{Input, Moment};

/// Maximum idle time supported by the shared lighting power control.
/// Zero disables the timer.
pub const MAX_IDLE_MINUTES: u16 = 60;

pub mod aliases;
pub mod argb;
pub mod channels;
pub mod form;
pub mod outputs;
pub mod rates;
pub mod stored;
pub mod watch;
pub mod wear;
pub mod zone_map;

/// Efekt i miejsca pomalowane ręcznie, które go zasłaniają.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub lighting: Lighting,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<u8, Rgb>,
    /// Numer strefy z `Shape::Zones`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub zones: BTreeMap<u16, Rgb>,
    /// Przy zmiennej długości ARGB indeks jest względny wobec układu
    /// wyjść znanego w chwili malowania.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zone_map: zone_map::Map,
}

impl Look {
    /// Czy program ma przejąć światła. Bez tego urządzenie świeci samo.
    pub fn is_ours(&self) -> bool {
        self.lighting.effect != Effect::Device
    }
}

/// Dioda albo strefa na rysunku urządzenia. Obie osie biegną od 0.0 do 1.0,
/// `y` rośnie w dół, czyli w myszy od kabla do nadgarstka.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub name: Option<LightZone>,
    /// Kod HID klawisza nad diodą. Bez niego o reakcji decyduje odległość.
    pub key: Option<u8>,
}

impl Spot {
    pub const fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            name: None,
            key: None,
        }
    }

    pub const fn named(self, name: LightZone) -> Self {
        Self {
            name: Some(name),
            ..self
        }
    }

    pub const fn under(self, hid: u8) -> Self {
        Self {
            key: Some(hid),
            ..self
        }
    }
}

/// Rozmieszczenie diod.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Dioda pod każdym klawiszem. `full`: razem z blokiem numerycznym.
    Keys { full: bool },
    /// Strefy w kolejności, w jakiej przyjmuje je urządzenie.
    Zones(Arc<[Spot]>),
    /// Klawiatura z diodami, które nie odpowiadają dokładnie klawiszom.
    /// Rozmiar pozwala ułożyć na niej wzór w tej samej skali co na innych.
    Board { size: Board, spots: Arc<[Spot]> },
}

/// Rozmiar klawiatury w zwykłych klawiszach. Diody zajmują go od 0.0 do 1.0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Board {
    pub columns: f32,
    /// Bez rzędu F pierwszy jest rząd cyfr, czyli 1.
    pub first_row: u8,
}

impl Board {
    pub const FULL: Self = Self {
        columns: 22.5,
        first_row: 0,
    };
    pub const TENKEYLESS: Self = Self {
        columns: 18.25,
        first_row: 0,
    };

    /// Miejsce diody w szerokościach klawisza i rzędach, jak w `KEYS`.
    pub fn grid(self, (x, y): (f32, f32)) -> (f32, f32) {
        let first = f32::from(self.first_row);
        (x * self.columns, first + y * (5. - first))
    }
}

impl Shape {
    pub fn zones(spots: impl IntoIterator<Item = Spot>) -> Self {
        Self::Zones(spots.into_iter().collect())
    }

    pub fn board(size: Board, spots: impl IntoIterator<Item = Spot>) -> Self {
        Self::Board {
            size,
            spots: spots.into_iter().collect(),
        }
    }

    /// Diody spoza siatki klawiszy, w kolejności urządzenia.
    pub fn spots(&self) -> &[Spot] {
        match self {
            Self::Keys { .. } => &[],
            Self::Zones(spots) | Self::Board { spots, .. } => spots,
        }
    }

    /// Diody, które należą do klawisza: opisane jego kodem albo najbliższa.
    pub fn spots_of(&self, key: &Key) -> Vec<usize> {
        spots_of(self.board_size(), self.spots(), key)
    }

    pub fn board_size(&self) -> Board {
        match self {
            Self::Board { size, .. } => *size,
            Self::Keys { full: false } => Board::TENKEYLESS,
            Self::Keys { full: true } | Self::Zones(_) => Board::FULL,
        }
    }

    /// `count` diod w jednej linii wzdłuż dłuższej osi urządzenia.
    pub fn line(element: Element, count: usize) -> Self {
        let upright = matches!(
            element,
            Element::Mouse | Element::Microphone | Element::Ram | Element::Headset
        );
        Self::zones((0..count).map(|n| {
            let along = (n as f32 + 0.5) / count as f32;
            if upright {
                Spot::new(0.5, along)
            } else {
                Spot::new(along, 0.5)
            }
        }))
    }
}

/// Nazwane strefy w jednej linii, w kolejności urządzenia.
fn spots_of_zones(element: Element, zones: &[LightZone]) -> Shape {
    let line = Shape::line(element, zones.len());
    let places = line.spots().iter().zip(zones);
    Shape::zones(places.map(|(spot, zone)| spot.named(*zone)))
}

pub(crate) fn spots_of(board: Board, spots: &[Spot], key: &Key) -> Vec<usize> {
    let own: Vec<_> = (0..spots.len())
        .filter(|n| spots[*n].key == Some(key.hid))
        .collect();
    if !own.is_empty() {
        return own;
    }
    let distance = |n: &usize| {
        let (x, row) = board.grid((spots[*n].x, spots[*n].y));
        (x - key.x).hypot(row - f32::from(key.row))
    };
    // Dioda innego klawisza zapaliłaby się pod niewciśniętym.
    let nearest = (0..spots.len())
        .filter(|n| spots[*n].key.is_none())
        .min_by(|a, b| distance(a).total_cmp(&distance(b)));
    let is_mapped = spots.iter().any(|spot| spot.key.is_some());
    nearest.filter(|_| !is_mapped).into_iter().collect()
}

/// Otwarte urządzenie, które przyjmuje kolory na żywo. Wolno tu użyć tylko
/// poleceń, które nie zapisują pamięci, bo klatki idą wiele razy na sekundę.
/// Jedyny wyjątek to `stored`, za zgodą użytkownika zapisaną w `wear`.
pub trait Output {
    fn send(&mut self, frame: &Frame) -> Result<(), Error>;

    /// Wyjście z kolejką przejmuje pomiar właściwego zapisu w swoim wątku.
    /// Wywołanie raz przy otwarciu, przed pierwszą klatką.
    fn track_queue(&mut self, _device: &str) -> bool {
        false
    }

    /// Dodatkowe odświeżenie wyświetlacza, np. przy zmianie czasu na zegarze.
    fn refresh(&self) -> bool {
        self.refresh_at().is_some_and(|at| at <= Instant::now())
    }

    fn refresh_at(&self) -> Option<Instant> {
        None
    }

    /// Zmiana zapisanego wyglądu tego wyjścia, niezależna od koloru klatki.
    fn selected(&mut self) {}

    /// Wynik pracy w tle trzeba odebrać także przy nieruchomym obrazie.
    fn status(&self) -> Result<(), Error> {
        Ok(())
    }

    /// Oddaje światła urządzeniu, czyli przywraca jego zapisany efekt.
    fn release(&mut self) -> Result<(), Error> {
        Ok(())
    }

    /// Najkrótsza przerwa między klatkami, jaką znosi urządzenie. Wolniejsze
    /// łącze samo wydłuża ją w `pacing::Pace`.
    fn pause(&self) -> Duration {
        Duration::from_millis(16)
    }

    /// Przerwa, gdy użytkownik nie wybrał własnej częstotliwości. Dłuższa od
    /// `pause`, gdy nie każdy egzemplarz nadąża za najszybszym tempem.
    fn usual_pause(&self) -> Duration {
        self.pause().max(Duration::from_millis(25))
    }

    /// Tyle po powrocie z `send` sprzęt może jeszcze odbierać klatkę, bo wysyła
    /// ją za nas inny program.
    fn settles(&self) -> Duration {
        Duration::ZERO
    }

    /// Klatki, które od otwarcia urządzenia zastąpiła nowsza, zanim wyszły.
    fn dropped(&self) -> u64 {
        0
    }
}

/// Mysz i klawiatura za jednym odbiornikiem mają ten sam identyfikator USB,
/// więc klucz zawiera też rodzaj urządzenia. Służy zapisowi i klatkom na żywo.
pub fn key(element: Element, instance: &str) -> String {
    format!("{element:?}/{instance}").to_lowercase()
}

pub type Looks = BTreeMap<String, Look>;

const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("lights.json"))
}

pub use stored::Canvas;

type Entries = BTreeMap<String, serde_json::Value>;

/// Wpisy z nowszej wersji programu zostają w pliku, choć ich nie rozumiemy.
fn entries(path: &Path) -> io::Result<Entries> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Entries::new()),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn read(path: &Path) -> io::Result<Looks> {
    let known = entries(path)?.into_iter();
    Ok(known
        .filter_map(|(key, look)| Some((key, serde_json::from_value(look).ok()?)))
        .collect())
}

fn write(path: &Path, looks: &Entries) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    let bytes = serde_json::to_vec_pretty(looks)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    temp.write_all(&bytes)?;
    // Bez tego po zaniku zasilania zostaje pusty plik pod właściwą nazwą.
    temp.as_file().sync_all()?;
    let until = Instant::now() + PATIENCE;
    loop {
        match temp.persist(path) {
            Ok(_) => return Ok(()),
            // Windows nie podmieni pliku, który ktoś właśnie czyta.
            Err(error)
                if error.error.kind() == io::ErrorKind::PermissionDenied
                    && Instant::now() < until =>
            {
                temp = error.file;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error.error),
        }
    }
}

/// Zapis wywołuje też okno, więc nie może czekać długo.
const PATIENCE: Duration = Duration::from_millis(200);

/// Silniki marek zapisują ten sam plik z osobnych procesów. System zwalnia
/// blokadę razem z uchwytem, także po awarii.
pub(crate) fn lock(path: &Path) -> io::Result<File> {
    let guard = File::create(path.with_extension("lock"))?;
    let until = Instant::now() + PATIENCE;
    loop {
        match guard.try_lock() {
            Ok(()) => return Ok(guard),
            Err(TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

pub fn load(key: &str) -> io::Result<Look> {
    Ok(read(&file()?)?.remove(key).unwrap_or_default())
}

/// Compare and update under the same file lock as the desktop editor.
pub fn save_current(key: &str, expected: &Look, next: &Look) -> io::Result<bool> {
    let path = file()?;
    std::fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lock(&path)?;
    let mut all = entries(&path)?;
    let current = all
        .get(key)
        .cloned()
        .map(serde_json::from_value::<Look>)
        .transpose()?
        .unwrap_or_default();
    if &current != expected {
        return Ok(false);
    }
    all.insert(key.to_owned(), serde_json::to_value(next)?);
    write(&path, &all)?;
    watch::changed();
    Ok(true)
}

pub fn save(key: &str, look: &Look) -> io::Result<()> {
    save_in(&file()?, key, look, true)?;
    watch::changed();
    Ok(())
}

/// Przenosi wygląd ze starszej wersji. Nowszy wybór użytkownika zostaje.
pub fn adopt(key: &str, look: &Look) -> io::Result<()> {
    save_in(&file()?, key, look, false)?;
    watch::changed();
    Ok(())
}

/// To samo urządzenie pod innym kluczem USB, np. po przejściu z kabla na
/// odbiornik. Bez zapisanego wyglądu niczego nie zmienia.
pub fn carry(from: &str, to: &str, replace: bool) -> io::Result<()> {
    if carry_in(&file()?, from, to, replace)? {
        watch::changed();
    }
    Ok(())
}

fn carry_in(path: &Path, from: &str, to: &str, replace: bool) -> io::Result<bool> {
    let Some(look) = read(path)?.remove(from) else {
        return Ok(false);
    };
    save_in(path, to, &look, replace)?;
    Ok(true)
}

fn save_in(path: &Path, key: &str, look: &Look, replace: bool) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let _guard = lock(path)?;
    let mut looks = match entries(path) {
        // Uszkodzony plik blokowałby każdy następny zapis. Kopia zostaje obok.
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            std::fs::rename(path, path.with_extension("broken.json"))?;
            Entries::new()
        }
        other => other?,
    };
    if !replace && looks.contains_key(key) {
        return Ok(());
    }
    let look = serde_json::to_value(look)?;
    if looks.get(key) != Some(&look) {
        looks.insert(key.to_owned(), look);
        write(path, &looks)?;
    }
    Ok(())
}

/// Zapisane wyglądy dla sterownika. Plik sprawdza najwyżej co ćwierć sekundy
/// i od razu po zapisie z tego procesu.
pub struct LooksCache {
    path: Option<PathBuf>,
    looks: Looks,
    checked: Option<Instant>,
    /// Wersja ustawień z `watch` podczas ostatniego sprawdzenia.
    revision: u64,
    stamp: Option<(SystemTime, u64)>,
}

impl Default for LooksCache {
    fn default() -> Self {
        Self {
            path: file().ok(),
            looks: Looks::new(),
            checked: None,
            revision: 0,
            stamp: None,
        }
    }
}

impl LooksCache {
    const REFRESH: Duration = Duration::from_millis(250);

    pub fn current(&mut self) -> &Looks {
        let revision = watch::revision();
        let is_old = |at: Instant| at.elapsed() >= Self::REFRESH;
        if self.revision != revision || self.checked.is_none_or(is_old) {
            self.checked = Some(Instant::now());
            self.revision = revision;
            self.refresh();
        }
        &self.looks
    }

    pub fn get(&mut self, key: &str) -> Look {
        self.current().get(key).cloned().unwrap_or_default()
    }

    fn refresh(&mut self) {
        let Some(path) = &self.path else { return };
        let stamp = std::fs::metadata(path)
            .ok()
            .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
        if stamp == self.stamp {
            return;
        }
        // W razie błędu zostaje ostatni poprawny wygląd.
        if let Ok(looks) = read(path) {
            self.looks = looks;
            self.stamp = stamp;
        }
    }
}

/// Zegar, klawiatura, mysz i dźwięk, z których korzystają efekty. Jeden na
/// wątek sterownika, wspólny dla wszystkich jego urządzeń.
pub struct Renderer {
    pub moment: Moment,
    layout: LayoutCache,
    desk: Option<DeskInput>,
    last: Instant,
}

impl Default for Renderer {
    fn default() -> Self {
        Self {
            moment: Moment::default(),
            layout: LayoutCache::default(),
            desk: None,
            last: Instant::now(),
        }
    }
}

impl Renderer {
    /// Przesuwa zegar. Wywołaj raz na klatkę, przed malowaniem urządzeń.
    pub fn step<'a>(&mut self, looks: impl Iterator<Item = &'a Lighting> + Clone) {
        let now = Instant::now();
        let passed = (now - self.last).as_secs_f32();
        self.last = now;
        let used = |test: fn(&Lighting) -> bool| {
            let mut looks = looks.clone();
            looks.any(|light| light.brightness > 0. && test(light))
        };
        let desk = used(|light| light.effect == Effect::Desk);
        if desk {
            self.moment.refresh_layout(&mut self.layout);
            let input = self.desk.get_or_insert_default();
            let mut pulses = self.moment.desk.take().unwrap_or_default();
            input.sample_into(&self.moment.layout, &mut pulses);
            self.moment.desk = Some(pulses);
        } else {
            self.desk = None;
            self.moment.desk = None;
        }
        let watched = used(|light| light.effect != Effect::Desk && light.effect.needs_keys());
        let down = |vk: u16| watched && is_down(vk);
        let mut spectrum = std::mem::take(&mut self.moment.spectrum);
        spectrum.clear();
        if used(|light| light.effect.needs_sound() && light.studio_profile().is_none()) {
            crate::spectrum::bands_into(&mut spectrum);
        }
        let cooling = looks.clone().map(|light| light.speed).fold(0., f32::max);
        self.moment.step(
            if desk { passed } else { passed.min(0.2) },
            Input {
                down: |key: &Key| key.vk != 0 && down(key.vk),
                // Lewy, prawy, środkowy i dwa boczne przyciski myszy.
                click: [1, 2, 4, 5, 6].into_iter().any(down),
                spectrum,
                cooling,
            },
        );
        self.moment.step_studio(looks);
    }

    /// `None`, gdy urządzenie ma świecić samo.
    pub fn paint(&self, element: Element, shape: &Shape, look: &Look) -> Option<Frame> {
        paint(&self.moment, element, shape, look)
    }

    pub fn paint_for(
        &self,
        element: Element,
        instance: Option<&str>,
        shape: &Shape,
        look: &Look,
    ) -> Option<Frame> {
        paint_for(&self.moment, element, instance, shape, look)
    }

    /// To samo w buforze poprzedniej klatki. `false` zostawia ją pustą.
    pub fn paint_into(
        &self,
        element: Element,
        shape: &Shape,
        look: &Look,
        frame: &mut Frame,
    ) -> bool {
        self.paint_into_for(element, None, shape, look, frame)
    }

    pub fn paint_into_for(
        &self,
        element: Element,
        instance: Option<&str>,
        shape: &Shape,
        look: &Look,
        frame: &mut Frame,
    ) -> bool {
        paint_into(&self.moment, element, instance, shape, look, frame)
    }

    /// Przerwa do następnej klatki. Nieruchome światła czekają na zmianę zapisu.
    pub fn delay<'a>(looks: impl Iterator<Item = &'a Lighting>) -> Duration {
        let mut looks = looks;
        Duration::from_millis(if looks.any(is_moving) { 40 } else { 250 })
    }
}

/// Czy obraz zmienia się sam, bez zmiany zapisu.
pub fn is_moving(light: &Lighting) -> bool {
    effects::animated(light) && light.brightness > 0.
}

/// Kolory wszystkich diod w tej chwili. Tak samo liczy je sterownik i podgląd.
pub fn paint(moment: &Moment, element: Element, shape: &Shape, look: &Look) -> Option<Frame> {
    paint_for(moment, element, None, shape, look)
}

pub fn paint_for(
    moment: &Moment,
    element: Element,
    instance: Option<&str>,
    shape: &Shape,
    look: &Look,
) -> Option<Frame> {
    let mut frame = Frame::default();
    paint_into(moment, element, instance, shape, look, &mut frame).then_some(frame)
}

fn paint_into(
    moment: &Moment,
    element: Element,
    instance: Option<&str>,
    shape: &Shape,
    look: &Look,
    frame: &mut Frame,
) -> bool {
    let light = &look.lighting;
    frame.keys.clear();
    frame.zones.clear();
    if crate::desk::local::paint_into(moment, element, instance, shape, look, frame) {
        painted_zones(look, &mut frame.zones);
        return true;
    }
    let Frame { keys, zones } = frame;
    let spots = match shape {
        Shape::Keys { full } => {
            return effects::keys_into(light, &look.keys, moment, *full, keys);
        }
        Shape::Zones(spots) | Shape::Board { spots, .. } => spots,
    };
    let lit = if element == Element::Keyboard {
        effects::points_into(light, moment, shape.board_size(), spots, zones)
    } else if element == Element::Mouse && light.effect == Effect::Desk && instance.is_some() {
        // Starsza fala na biurku. Każda mysz ma własne położenie, a jej
        // boczne diody leżą po dwóch stronach osi kółka i logo.
        let mouse = moment.layout.instance_placement(element, instance);
        zones.extend(spots.iter().map(|spot| {
            let point = if spot.x == 0.5 {
                mouse.strip(spot.y)
            } else {
                mouse.point(spot.x, spot.y)
            };
            moment.desk_zone(point, light, spot.y)
        }));
        true
    } else {
        effects::zones_into(
            element,
            light,
            moment,
            effects::along(element, spots),
            zones,
        )
    };
    painted_zones(look, zones);
    lit
}

fn painted_zones(look: &Look, zones: &mut [Rgb]) {
    for (number, colour) in &look.zones {
        if let Some(zone) = zones.get_mut(usize::from(*number)) {
            *zone = colour.scale(look.lighting.brightness);
        }
    }
}

#[cfg(windows)]
fn is_down(vk: u16) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // SAFETY: funkcja tylko odczytuje stan klawisza.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

#[cfg(not(windows))]
fn is_down(_: u16) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(effect: Effect) -> Look {
        Look {
            lighting: Lighting {
                effect,
                color: Rgb(200, 0, 0),
                accent: Rgb(0, 0, 200),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn every_effect_of_the_catalogue_works_on_every_kind_of_device() {
        let shapes = [
            (Element::Keyboard, Shape::Keys { full: true }, 101),
            (Element::Keyboard, Shape::line(Element::Keyboard, 5), 5),
            (
                Element::Keyboard,
                Shape::board(Board::TENKEYLESS, [Spot::new(0.1, 0.1); 7]),
                7,
            ),
            (Element::Mouse, Shape::line(Element::Mouse, 3), 3),
            (Element::Headset, Shape::line(Element::Headset, 1), 1),
            (Element::Gpu, Shape::line(Element::Gpu, 20), 20),
        ];
        let moment = Moment::default();
        for (_, effects) in Effect::GROUPS {
            for (effect, name) in effects {
                for (element, shape, count) in &shapes {
                    let frame = paint(&moment, *element, shape, &look(*effect));
                    if *effect == Effect::Device {
                        assert_eq!(frame, None);
                        continue;
                    }
                    let frame = frame.unwrap_or_else(|| panic!("{name} {element:?}"));
                    assert_eq!(frame.keys.len() + frame.zones.len(), *count, "{name}");
                }
            }
        }
    }

    #[test]
    fn a_small_keyboard_lights_up_under_the_pressed_key() {
        use crate::moment::Input;
        let mut moment = Moment::default();
        moment.step(
            0.03,
            Input {
                down: |key: &Key| key.name == "Backspace",
                click: false,
                spectrum: Vec::new(),
                cooling: 0.4,
            },
        );
        // Klawiatura 60%: Backspace kończy jej pierwszy rząd.
        let size = Board {
            columns: 15.,
            first_row: 1,
        };
        let shape = Shape::board(size, [Spot::new(0.95, 0.), Spot::new(0.62, 0.)]);
        let frame = paint(&moment, Element::Keyboard, &shape, &look(Effect::Reactive)).unwrap();
        assert_ne!(frame.zones[0], frame.zones[1]);
        assert_eq!(frame.zones[0], Rgb(0, 0, 200));
    }

    #[test]
    fn desk_wave_uses_each_mouse_and_preserves_a_painted_zone() {
        let mut moment = Moment::default();
        let mouse = Element::Mouse;
        moment.layout.assign(mouse, "first", "Rival 5 #1");
        moment.layout.assign(mouse, "second", "Rival 5 #2");
        let spots = [
            Spot::new(0.1, 0.3),
            Spot::new(0.9, 0.3),
            Spot::new(0.5, 0.8),
        ];
        let shape = Shape::zones(spots);
        let mut look = look(Effect::Desk);
        look.lighting.brightness = 0.5;
        look.zones.insert(2, Rgb(0, 100, 0));
        let origin = moment
            .layout
            .instance_point(mouse, Some("second"), 0.1, 0.3);
        moment.desk = Some(vec![crate::desk::Impulse { origin, age: 0. }]);
        let sample = |id| {
            paint_for(&moment, mouse, Some(id), &shape, &look)
                .unwrap()
                .zones
        };
        let second = sample("second");
        assert_eq!(second[0], moment.desk_zone(origin, &look.lighting, 0.3));
        assert_ne!(second[0], second[1]);
        assert_ne!(second[0], sample("first")[0]);
        assert_eq!(second[2], Rgb(0, 50, 0));
    }

    #[test]
    fn a_painted_zone_covers_the_effect_and_follows_brightness() {
        let mut look = look(Effect::Solid);
        look.zones.insert(1, Rgb(0, 100, 0));
        look.zones.insert(9, Rgb(1, 1, 1));
        look.lighting.brightness = 0.5;
        let shape = Shape::line(Element::Mouse, 2);
        let frame = paint(&Moment::default(), Element::Mouse, &shape, &look).unwrap();
        assert_eq!(frame.zones, [Rgb(100, 0, 0), Rgb(0, 50, 0)]);
    }

    #[test]
    fn saved_looks_are_separate_and_a_broken_file_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("NGineHub").join("lights.json");
        let mouse = key(Element::Mouse, "receiver:1");
        let board = key(Element::Keyboard, "receiver:1");
        assert_ne!(mouse, board);
        let mut painted = look(Effect::Aurora);
        painted.keys.insert(4, Rgb(1, 2, 3));
        save_in(&path, &board, &painted, true).unwrap();
        save_in(&path, &mouse, &look(Effect::Fire), true).unwrap();
        let looks = read(&path).unwrap();
        assert_eq!(looks[&board], painted);
        assert_eq!(looks[&mouse], look(Effect::Fire));
        // Starszy wygląd nie zastępuje wybranego, a obcy wpis zostaje w pliku.
        save_in(&path, &mouse, &painted, false).unwrap();
        assert_eq!(read(&path).unwrap()[&mouse], look(Effect::Fire));
        let mut newer = entries(&path).unwrap();
        let unknown = serde_json::json!({"lighting": {"effect": "z przyszłości"}});
        newer.insert("mouse/new".into(), unknown.clone());
        write(&path, &newer).unwrap();
        save_in(&path, &mouse, &painted, true).unwrap();
        assert_eq!(read(&path).unwrap().len(), 2);
        assert_eq!(entries(&path).unwrap()["mouse/new"], unknown);

        std::fs::write(&path, "{").unwrap();
        save_in(&path, &mouse, &painted, true).unwrap();
        assert_eq!(read(&path).unwrap().len(), 1);
        let broken = path.with_extension("broken.json");
        assert_eq!(std::fs::read(broken).unwrap(), b"{");
    }

    #[test]
    fn a_look_follows_the_device_to_its_new_key() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lights.json");
        let [cable, radio] = ["cable", "radio"].map(|id| key(Element::Keyboard, id));
        // Bez zapisanego wyglądu nie powstaje nawet plik.
        assert!(!carry_in(&path, &cable, &radio, true).unwrap());
        assert!(!path.exists());
        save_in(&path, &cable, &look(Effect::Fire), true).unwrap();
        assert!(carry_in(&path, &cable, &radio, true).unwrap());
        assert_eq!(read(&path).unwrap()[&radio], look(Effect::Fire));
        save_in(&path, &cable, &look(Effect::Solid), true).unwrap();
        carry_in(&path, &radio, &cable, false).unwrap();
        assert_eq!(read(&path).unwrap()[&cable], look(Effect::Solid));
    }

    #[test]
    fn saving_waits_for_the_lock_and_preserves_a_change_on_retry() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lights.json");
        // Blokada osobnego uchwytu działa tak samo jak innego procesu.
        let other = File::create(path.with_extension("lock")).unwrap();
        other.lock().unwrap();
        // Trzymamy blokadę do końca próby. Wynik nie zależy od tego, czy
        // drugi wątek zdąży wykonać sync_all w limicie czasu zapisu.
        let ours = look(Effect::Wave);
        let start = Instant::now();
        let error = save_in(&path, "mouse/a", &ours, true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert!(start.elapsed() >= PATIENCE);
        assert!(!path.try_exists().unwrap());

        let fire = serde_json::to_value(look(Effect::Fire)).unwrap();
        let theirs = Entries::from([("mouse/b".to_owned(), fire)]);
        write(&path, &theirs).unwrap();
        drop(other);
        save_in(&path, "mouse/a", &ours, true).unwrap();
        let saved = read(&path).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved["mouse/a"], ours);
        assert_eq!(saved["mouse/b"], look(Effect::Fire));
    }

    #[test]
    fn the_cache_notices_a_change_and_keeps_the_last_good_look() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lights.json");
        let mut cache = LooksCache {
            path: Some(path.clone()),
            ..Default::default()
        };
        assert!(!cache.get("mouse/a").is_ours());
        save_in(&path, "mouse/a", &look(Effect::Wave), true).unwrap();
        cache.refresh();
        assert!(cache.get("mouse/a").is_ours());
        std::fs::write(&path, "[").unwrap();
        cache.refresh();
        assert!(cache.get("mouse/a").is_ours());
    }
}
