//! Punkty przywracania: ustawienia odczytane z urządzenia tuż przed zapisem.
//! Plik zostaje na tym komputerze, a urządzenia mają w nim te same klucze co
//! w `lights.json`.

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Connection, Identity, Origin, Setting, Settings, Value};
use crate::layout::Element;
use crate::trace;

const PER_DEVICE: usize = 5;
/// Razem z urządzeniami, których dawno nikt nie podłączył.
const TOTAL: usize = 100;
const MAX_FILE_SIZE: u64 = 4 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_millis(200);
/// Jedno ustawienie odblokowuje drugie, a dłuższych łańcuchów nie ma.
const PASSES: usize = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Entry {
    Known(Setting, Value),
    /// Ustawienie z innej wersji programu.
    Unknown(serde_json::Value),
}

impl Entry {
    fn known(&self) -> Option<(Setting, Value)> {
        match self {
            Self::Known(setting, value) => Some((*setting, *value)),
            Self::Unknown(_) => None,
        }
    }

    fn is_in(&self, settings: &Settings) -> bool {
        let known = self.known();
        known.is_some_and(|(setting, value)| settings.value(setting) == Some(value))
    }
}

/// Bieżące ustawienia ze zmianami, które użytkownik mógłby wybrać sam.
/// Wartość, której urządzenie już nie przyjmuje, zostaje taka jak teraz.
fn apply(entries: &[Entry], now: &Settings, connection: &dyn Connection) -> Settings {
    let mut wanted = now.clone();
    for _ in 0..PASSES {
        let mut moved = false;
        for (setting, value) in entries.iter().filter_map(Entry::known) {
            if wanted.value(setting) != Some(value) && wanted.set(setting, value) {
                wanted = connection.reshape(setting, wanted);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    wanted
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Sekundy od 1970 roku.
    pub at: u64,
    /// Odczyt obejmuje tylko profil, który był wtedy włączony.
    profile: Option<u8>,
    /// Za wspólnym odbiornikiem może stać już inna mysz.
    model: Identity,
    values: Vec<Entry>,
}

impl Point {
    /// `None`, gdy panel pokazywał tylko wartości początkowe. Nie wiadomo wtedy,
    /// co jest w urządzeniu, więc nie ma do czego wracać.
    pub fn of(settings: &Settings) -> Option<Self> {
        if settings.origin == Origin::Assumed {
            return None;
        }
        let values: Vec<_> = settings
            .controls
            .iter()
            .filter(|(setting, _)| !settings.not_reported.contains(setting))
            .map(|(setting, input)| Entry::Known(*setting, input.value()))
            .collect();
        (!values.is_empty()).then(|| Self {
            at: trace::now() / 1_000_000,
            profile: settings.profiles.map(|profiles| profiles.active),
            model: settings.identity.clone(),
            values,
        })
    }

    /// Czy to ten sam profil tego samego modelu.
    pub fn fits(&self, now: &Settings) -> bool {
        self.profile == now.profiles.map(|profiles| profiles.active) && self.is_from(now)
    }

    /// Czy odpowiada ten sam model. Przy `Identity::Unknown` to tylko przypuszczenie.
    pub fn is_from(&self, now: &Settings) -> bool {
        self.model == now.identity
    }

    pub fn has_known_model(&self) -> bool {
        self.model != Identity::Unknown
    }

    fn is_same(&self, other: &Self) -> bool {
        (self.profile, &self.model, &self.values) == (other.profile, &other.model, &other.values)
    }

    pub fn apply(&self, now: &Settings, connection: &dyn Connection) -> Settings {
        apply(&self.values, now, connection)
    }

    /// Ile zapamiętanych wartości nie ma w tych ustawieniach.
    pub fn missing_in(&self, settings: &Settings) -> usize {
        let missing = |entry: &&Entry| !entry.is_in(settings);
        self.values.iter().filter(missing).count()
    }
}

/// Rozpoczęty zapis, o którym nie wiadomo, czy dotarł do urządzenia w całości.
#[derive(Clone, Debug, PartialEq)]
pub struct Unfinished {
    /// Ustawienia sprzed zapisu.
    pub point: Point,
    mark: Mark,
}

/// Znacznik przy punkcie w pliku. Trafia tam, zanim cokolwiek zostanie wysłane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    /// Nazwa na stronie. Za tym samym odbiornikiem może stać już inna mysz.
    name: String,
    /// Wartości, które miały się zmienić. Pusto po przywracaniu fabrycznych.
    tried: Vec<Entry>,
}

impl Unfinished {
    /// `older` to poprzednia nieudana próba. Nie wiadomo, która z nich dotarła
    /// do urządzenia, więc powrót obejmuje obie.
    pub fn new(
        name: &str,
        before: &Settings,
        after: &Settings,
        older: Option<&Self>,
    ) -> Option<Self> {
        let point = match older {
            Some(older) => older.point.clone(),
            None => Point::of(before)?,
        };
        let changed = after.changed_from(before).into_iter();
        let mut tried: Vec<_> = changed
            .filter_map(|setting| Some(Entry::Known(setting, after.value(setting)?)))
            .collect();
        if let Some(older) = older {
            tried.retain(|entry| !point.values.contains(entry));
            let new: Vec<_> = tried.iter().filter_map(Entry::known).collect();
            let is_new = |entry: &&Entry| {
                let own = entry.known().map(|(setting, _)| setting);
                own.is_none_or(|own| new.iter().all(|(setting, _)| *setting != own))
            };
            tried.extend(older.mark.tried.iter().filter(is_new).cloned());
        }
        Some(Self {
            point,
            mark: Mark {
                name: name.to_owned(),
                tried,
            },
        })
    }

    /// Czy to nadal to samo urządzenie z tym samym profilem.
    pub fn fits(&self, name: &str, now: &Settings) -> bool {
        self.mark.name == name && self.point.fits(now)
    }

    /// `false`, gdy odczyt dowodzi, że nie ma czego cofać: zapis się udał albo
    /// niczego nie zmienił. Bez odczytu z urządzenia widać tylko ostatni udany
    /// zapis programu, więc stare wartości niczego nie dowodzą.
    pub fn is_needed(&self, name: &str, now: &Settings) -> bool {
        let tried = &self.mark.tried;
        let finished = !tried.is_empty() && tried.iter().all(|entry| entry.is_in(now));
        let untouched = now.origin == Origin::Device && self.point.missing_in(now) == 0;
        !self.fits(name, now) || !(finished || untouched)
    }

    /// Co może być teraz w urządzeniu. Bez odczytu część wartości mogła już
    /// dotrzeć, choć program o tym nie wie.
    pub fn possible(&self, now: &Settings, connection: &dyn Connection) -> Settings {
        match now.origin {
            Origin::Device => now.clone(),
            _ => apply(&self.mark.tried, now, connection),
        }
    }
}

/// Punkty przywracania jednego urządzenia.
#[derive(Clone, Debug)]
pub struct History {
    path: PathBuf,
    key: String,
}

impl History {
    /// Bez identyfikatora egzemplarza nie wiadomo, czyje to ustawienia.
    pub fn open(element: Element, instance: &str) -> Option<Self> {
        if instance.trim().is_empty() {
            return None;
        }
        let folder = ngine_platform::data_dir()
            .inspect_err(|error| report("opened", error))
            .ok()?;
        let key = crate::lights::key(element, instance);
        Some(Self::at(folder.join("device-history.json"), key))
    }

    pub fn at(path: PathBuf, key: String) -> Self {
        Self { path, key }
    }

    /// Od najnowszego.
    pub fn points(&self) -> Vec<Point> {
        self.read_own().iter().rev().filter_map(parse).collect()
    }

    fn read_own(&self) -> Vec<Raw> {
        let mut devices = read(&self.path).unwrap_or_else(|error| {
            report("read", &error);
            Devices::new()
        });
        devices.remove(&self.key).unwrap_or_default()
    }

    /// Brak miejsca na dysku nie może zablokować zapisu ustawień w urządzeniu.
    pub fn remember(&self, settings: &Settings) {
        if let Some(point) = Point::of(settings) {
            self.update(|own| put(own, &point));
        }
    }

    /// Punkt razem ze znacznikiem. Wołaj to przed pierwszą wysłaną wartością.
    pub fn begin(&self, save: &Unfinished) {
        self.update(|own| {
            // Kolejna próba cofnięcia tego samego zapisu nie odmładza punktu.
            let again = |raw: &Raw| is_marked(raw) && is_state(raw, &save.point);
            if !own.iter().any(again) {
                put(own, &save.point)?;
            }
            mark(own, Some(save))
        });
    }

    /// Znacznik zostaje tylko przy zapisie, który nadal może wymagać cofnięcia.
    pub fn settle(&self, left: Option<&Unfinished>) {
        self.update(|own| mark(own, left));
    }

    /// Zapis przerwany wcześniej, także przez zamknięcie programu.
    pub fn unfinished(&self) -> Option<Unfinished> {
        let own = self.read_own();
        own.iter().rev().find_map(|raw| {
            Some(Unfinished {
                mark: Mark::deserialize(raw.get(MARK)?).ok()?,
                point: parse(raw)?,
            })
        })
    }

    fn update(&self, change: impl FnOnce(&mut Vec<Raw>) -> io::Result<()>) {
        if let Err(error) = self.try_update(change) {
            report("saved", &error);
        }
    }

    fn try_update(&self, change: impl FnOnce(&mut Vec<Raw>) -> io::Result<()>) -> io::Result<()> {
        let folder = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        let _guard = lock(&self.path)?;
        let mut devices = match read(&self.path) {
            // Uszkodzony plik blokowałby każdy następny zapis. Kopia zostaje obok.
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                std::fs::rename(&self.path, self.path.with_extension("broken.json"))?;
                Devices::new()
            }
            other => other?,
        };
        let own = devices.entry(self.key.clone()).or_default();
        let old = own.clone();
        change(own)?;
        if *own == old {
            return Ok(());
        }
        trim(&mut devices, &self.key);
        write(&self.path, &devices)
    }
}

/// Bez treści błędu, bo może zawierać ścieżkę z nazwą użytkownika.
fn report(what: &str, error: &io::Error) {
    let kind = error.kind();
    trace::error("device", format_args!("restore points not {what}: {kind}"));
}

/// Punkt z nowszej wersji programu zostaje w pliku, choć go nie rozumiemy.
type Raw = serde_json::Value;
type Devices = BTreeMap<String, Vec<Raw>>;

/// Pole punktu, od którego zaczął się niedokończony zapis.
const MARK: &str = "unfinished";

fn parse(raw: &Raw) -> Option<Point> {
    Point::deserialize(raw).ok()
}

fn is_marked(raw: &Raw) -> bool {
    raw.get(MARK).is_some()
}

fn is_state(raw: &Raw, point: &Point) -> bool {
    parse(raw).is_some_and(|old| old.is_same(point))
}

/// Stawia punkt na końcu. Ten sam stan zajmuje jedno miejsce.
fn put(own: &mut Vec<Raw>, point: &Point) -> io::Result<()> {
    let is_same = |raw: &Raw| is_state(raw, point);
    if own.last().is_some_and(is_same) {
        return Ok(());
    }
    let mut new = serde_json::to_value(point)?;
    let old = own.iter().filter(|raw| is_same(raw));
    if let Some(mark) = old.filter_map(|raw| raw.get(MARK)).next() {
        new[MARK] = mark.clone();
    }
    // Przełączanie tam i z powrotem nie może wypchnąć innych ustawień.
    own.retain(|raw| !is_same(raw));
    own.push(new);
    while own.len() > PER_DEVICE
        && let Some(oldest) = own.iter().position(|raw| !is_marked(raw))
    {
        own.remove(oldest);
    }
    Ok(())
}

/// Urządzenie ma najwyżej jeden znacznik.
fn mark(own: &mut Vec<Raw>, save: Option<&Unfinished>) -> io::Result<()> {
    for raw in own.iter_mut().filter_map(Raw::as_object_mut) {
        raw.remove(MARK);
    }
    let Some(save) = save else {
        return Ok(());
    };
    let is_same = |raw: &Raw| is_state(raw, &save.point);
    let at = own.iter().rposition(is_same).unwrap_or_else(|| {
        let later = |raw: &Raw| age(raw) > save.point.at;
        own.iter().position(later).unwrap_or(own.len())
    });
    if !own.get(at).is_some_and(is_same) {
        own.insert(at, serde_json::to_value(&save.point)?);
    }
    own[at][MARK] = serde_json::to_value(&save.mark)?;
    Ok(())
}

fn age(raw: &Raw) -> u64 {
    raw["at"].as_u64().unwrap_or_default()
}

/// Usuwa najstarsze punkty ponad wspólny limit. Punkt zapisany przed chwilą
/// zostaje, nawet gdy po cofnięciu zegara wygląda na najstarszy. Zostają też
/// punkty niedokończonych zapisów.
fn trim(devices: &mut Devices, saved: &str) {
    let count: usize = devices.values().map(Vec::len).sum();
    for _ in TOTAL..count {
        let removable = devices.iter_mut().filter_map(|(key, points)| {
            let at = points.iter().position(|raw| !is_marked(raw))?;
            (at + usize::from(key == saved) < points.len()).then_some((at, points))
        });
        let Some((at, points)) = removable.min_by_key(|(at, points)| age(&points[*at])) else {
            break;
        };
        points.remove(at);
    }
    devices.retain(|_, points| !points.is_empty());
}

fn read(path: &Path) -> io::Result<Devices> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Devices::new()),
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

fn write(path: &Path, devices: &Devices) -> io::Result<()> {
    let bytes = serde_json::to_vec(devices)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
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

/// Hub i okna marek zapisują ten sam plik z osobnych procesów.
fn lock(path: &Path) -> io::Result<File> {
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

#[cfg(test)]
mod tests;
