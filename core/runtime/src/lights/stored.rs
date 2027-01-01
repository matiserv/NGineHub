//! Obraz wysyłany zwykłym zapisem ustawień. Tak świecą urządzenia, które nie
//! mają polecenia na kolory na żywo i trzymają każdy kolor w trwałej pamięci.
//! Działa tylko za zgodą użytkownika z `wear`.
//!
//! Najpierw na dysk trafia kopia jego świateł, a dopiero potem idzie pierwszy
//! kolor. Strona urządzenia widzi przez `guard` ustawienia użytkownika, nie
//! bieżącą klatkę.
use super::{
    Arc, BTreeMap, Duration, Element, File, Frame, Instant, Output, Rgb, Shape, io, key,
    spots_of_zones, watch,
    wear::{self, Kept},
};
use crate::{
    device::{
        Battery, Calibration, Connection, Error, Identity, Input, KeyTravel, LightZone, Setting,
        Settings, Value, history::Point, within_frame,
    },
    t, trace,
};
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Częściej nie zapisujemy, żeby pamięć zużywała się wolniej.
pub const PAUSE: Duration = Duration::from_millis(200);
/// Mniejszej zmiany nie widać w ruchu, więc czeka, aż obraz się uspokoi.
const VISIBLE: u8 = 10;
const CALM: Duration = Duration::from_secs(1);
/// Kody HID klawiatury numerycznej.
const KEYPAD: std::ops::RangeInclusive<u8> = 83..=99;

/// Czym da się malować zwykłymi ustawieniami tego modelu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Canvas {
    /// Każdy klawisz osobno. `full`: razem z blokiem numerycznym.
    Keys {
        full: bool,
    },
    Zones(Vec<LightZone>),
    /// Jeden kolor całego urządzenia.
    Whole,
}

impl Canvas {
    /// Najdokładniejszy podział, jaki zna urządzenie. `None`, gdy jego
    /// ustawienia nie pozwalają wybrać dowolnego koloru.
    pub fn of(now: &Settings, connection: &dyn Connection) -> Option<Self> {
        let keys = with_effect(now, connection, &[t!("device.light.per_key")]);
        if let Some(keys) = keys {
            let mut codes = keys.controls().filter_map(|(setting, _)| match setting {
                Setting::KeyColour(code) => Some(code),
                _ => None,
            });
            if let Some(first) = codes.next() {
                let full = KEYPAD.contains(&first) || codes.any(|code| KEYPAD.contains(&code));
                return Some(Self::Keys { full });
            }
        }
        let still = with_effect(now, connection, &still_names())?;
        let zones = zones(&still);
        if !zones.is_empty() {
            return Some(Self::Zones(zones));
        }
        still.colour(Setting::Colour(1)).map(|_| Self::Whole)
    }

    pub fn shape(&self, element: Element, connection: &dyn Connection) -> Shape {
        match self {
            Self::Keys { full } => connection
                .keyboard_shape()
                .unwrap_or(Shape::Keys { full: *full }),
            Self::Zones(zones) => spots_of_zones(element, zones),
            Self::Whole => Shape::line(element, 1),
        }
    }

    /// Ustawienia z efektem, w którym widać kolory tego podziału.
    fn arrange(&self, now: &Settings, connection: &dyn Connection) -> Option<Settings> {
        let names = match self {
            Self::Keys { .. } => vec![t!("device.light.per_key")],
            Self::Zones(_) | Self::Whole => still_names(),
        };
        let wanted = with_effect(now, connection, &names)?;
        let is_same = match self {
            Self::Keys { .. } => wanted
                .controls()
                .any(|(setting, _)| matches!(setting, Setting::KeyColour(_))),
            Self::Zones(known) => zones(&wanted) == *known,
            Self::Whole => wanted.colour(Setting::Colour(1)).is_some(),
        };
        is_same.then_some(wanted)
    }

    fn colours(&self, frame: &Frame, keys: &[Option<u8>]) -> Vec<(Setting, Rgb)> {
        let zones = frame.zones.iter().copied();
        match self {
            Self::Keys { .. } if frame.zones.is_empty() => {
                let keys = frame.keys.iter();
                keys.map(|&(code, colour)| (Setting::KeyColour(code), colour))
                    .collect()
            }
            Self::Keys { .. } => keys
                .iter()
                .zip(zones)
                .filter_map(|(code, colour)| Some((Setting::KeyColour((*code)?), colour)))
                .collect(),
            Self::Zones(known) => known
                .iter()
                .zip(zones)
                .map(|(zone, colour)| (Setting::ZoneColour(*zone), colour))
                .collect(),
            Self::Whole => zones
                .take(1)
                .map(|colour| (Setting::Colour(1), colour))
                .collect(),
        }
    }
}

fn still_names() -> Vec<&'static str> {
    vec![t!("device.light.static"), t!("steel.controls.steady")]
}

fn zones(settings: &Settings) -> Vec<LightZone> {
    let zones = settings
        .controls()
        .filter_map(|(setting, input)| match (setting, input) {
            (Setting::ZoneColour(zone), Input::Colour(_)) => Some(zone),
            _ => None,
        });
    zones.collect()
}

/// Włącza efekt o jednej z tych nazw i gasi losowe kolory. `None`, gdy
/// urządzenie ma efekty, ale nie ten.
fn with_effect(
    now: &Settings,
    connection: &dyn Connection,
    names: &[&'static str],
) -> Option<Settings> {
    let mut changes = Vec::new();
    for (setting, input) in now.controls() {
        if let (Setting::Effect | Setting::ZoneEffect(_), Input::Choice { options, .. }) =
            (setting, input)
        {
            let named = options.iter().find(|option| names.contains(&option.label));
            changes.push((setting, Value::Number(named?.value)));
        }
        if let Setting::ZonePower(_) = setting {
            changes.push((setting, Value::Toggle(true)));
        }
    }
    let mut next = now.clone();
    let mut change = |setting, value| {
        if next.value(setting).is_none_or(|old| old == value) {
            return true;
        }
        let is_set = next.set(setting, value);
        if is_set {
            next = connection.reshape_from(now, setting, next.clone());
        }
        is_set
    };
    for (setting, value) in changes {
        if !change(setting, value) {
            return None;
        }
    }
    change(Setting::RandomColour, Value::Toggle(false)).then_some(())?;
    // Przy wyłączonych światłach obrazu nie byłoby widać.
    let dark = next
        .controls()
        .find_map(|(setting, input)| match (setting, input) {
            (
                Setting::Brightness,
                Input::Range {
                    value, min, max, ..
                },
            ) if value == min => Some(Value::Number(*max)),
            _ => None,
        });
    if let Some(full) = dark
        && next.set(Setting::Brightness, full)
    {
        next = connection.reshape_from(now, Setting::Brightness, next);
    }
    Some(next)
}

/// Ile razy strona urządzenia zmieniła coś od startu programu.
static REVISIONS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

fn revisions() -> MutexGuard<'static, BTreeMap<String, u64>> {
    REVISIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn revision(key: &str) -> u64 {
    revisions().get(key).copied().unwrap_or_default()
}

fn kept(key: &str, now: &Settings) -> Result<Option<Kept>, Error> {
    let row = wear::row(key).map_err(|_| Error::HistoryUnavailable)?;
    let own = row.map(|row| row.own).unwrap_or_default();
    Ok(own.into_iter().find(|kept| kept.lights.lights_fit(now)))
}

/// Przywraca światła użytkownika. `None`, gdy nie ma czego oddawać.
fn give_back(
    key: &str,
    connection: &dyn Connection,
) -> Result<Option<(Settings, Option<Kept>)>, Error> {
    let row = wear::row(key).map_err(|_| Error::HistoryUnavailable)?;
    if row.is_none_or(|row| row.own.is_empty()) {
        return Ok(None);
    }
    let mut now = connection.read()?;
    // Kopia innego profilu czeka, aż użytkownik do niego wróci.
    let Some(kept) = kept(key, &now)? else {
        return Ok(Some((now, None)));
    };
    for point in kept.canvas.iter().chain([&kept.lights]) {
        let wanted = point.apply_lights(&now, connection);
        if !wanted.changed_from(&now).is_empty() {
            now = connection.write(&now, &wanted)?;
        }
    }
    let missing = kept.lights.missing_in(&now);
    if missing > 0 {
        trace::error("rgb", format_args!("{missing} light settings not restored"));
    }
    Ok(Some((now, Some(kept))))
}

struct Stored {
    key: String,
    instance: String,
    connection: Arc<dyn Connection>,
    canvas: Canvas,
    model: Identity,
    /// Klawisz pod każdą diodą, gdy klatka ma diody zamiast klawiszy.
    keys: Vec<Option<u8>>,
    /// Ostatni potwierdzony stan urządzenia.
    now: Option<Settings>,
    revision: u64,
    shown: Vec<(Setting, Rgb)>,
    sent: Option<Instant>,
    /// Kiedy dosłać drobną zmianę, na którą nie warto było zużyć zapisu.
    late: Option<Instant>,
    /// Hub i osobne okno marki nie mogą zapisywać na zmianę.
    _alone: File,
}

/// Otwiera światła urządzenia, któremu użytkownik na to pozwolił, albo takiego,
/// któremu trzeba jeszcze oddać jego własne. Nie rozmawia z urządzeniem.
pub fn open(
    element: Element,
    instance: &str,
    connection: Arc<dyn Connection>,
) -> Option<(Shape, Box<dyn Output>)> {
    let key = key(element, instance);
    let row = wear::row(&key).ok()??;
    let canvas = row.canvas.clone()?;
    if !row.allowed && !row.is_owed() {
        return None;
    }
    let shape = canvas.shape(element, connection.as_ref());
    let keys = shape.spots().iter().map(|spot| spot.key).collect();
    let revision = revision(&key);
    let stored = Stored {
        _alone: alone(&key).ok()?,
        instance: instance.to_owned(),
        key,
        connection,
        canvas,
        model: row.model,
        keys,
        now: None,
        revision,
        shown: Vec::new(),
        sent: None,
        late: None,
    };
    Some((shape, Box::new(stored)))
}

fn alone(key: &str) -> io::Result<File> {
    let name: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let folder = wear::folder()?.join("rgb-wear");
    std::fs::create_dir_all(&folder)?;
    let file = File::create(folder.join(name).with_extension("lock"))?;
    file.try_lock()?;
    Ok(file)
}

impl Stored {
    /// Pierwsza klatka po otwarciu albo po zmianie ustawień na stronie.
    fn enter(&self) -> Result<Settings, Error> {
        let connection = self.connection.as_ref();
        let now = connection.read()?;
        if now.identity != self.model {
            return Err(Error::OtherModel);
        }
        let wanted = self
            .canvas
            .arrange(&now, connection)
            .ok_or(Error::OtherModel)?;
        // Po awarii programu w urządzeniu jest nasz obraz, a nie światła
        // użytkownika, więc wcześniejsza kopia ma pierwszeństwo.
        let is_new = kept(&self.key, &now)?.is_none();
        let keep = |kept| wear::keep(&self.key, kept).map_err(|_| Error::HistoryUnavailable);
        let lights = Point::lights_of(&now).filter(|_| is_new);
        if let Some(lights) = lights.clone() {
            keep(Kept {
                lights,
                canvas: None,
            })?;
        }
        if wanted.changed_from(&now).is_empty() {
            return Ok(now);
        }
        // Kolory tego efektu urządzenie pokazuje dopiero po jego włączeniu,
        // a zaraz je zamalujemy.
        let ready = connection.write(&now, &wanted)?;
        if let Some(lights) = lights {
            keep(Kept {
                lights,
                canvas: Point::lights_of(&ready),
            })?;
        }
        Ok(ready)
    }

    fn write(&mut self, colours: &[(Setting, Rgb)]) -> Result<(), Error> {
        let before = match self.now.take() {
            Some(now) => now,
            None => self.enter()?,
        };
        let mut after = before.clone();
        for &(setting, colour) in colours {
            after.set(setting, Value::Colour(colour));
        }
        self.now = Some(match after.changed_from(&before).is_empty() {
            true => before,
            false => self.connection.write(&before, &after)?,
        });
        Ok(())
    }
}

fn difference(shown: &[(Setting, Rgb)], next: &[(Setting, Rgb)]) -> u8 {
    if shown.len() != next.len() {
        return u8::MAX;
    }
    let pairs = shown.iter().zip(next);
    pairs
        .map(|((_, a), (_, b))| {
            let parts = [(a.0, b.0), (a.1, b.1), (a.2, b.2)];
            parts
                .map(|(a, b)| a.abs_diff(b))
                .into_iter()
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
}

impl Output for Stored {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let latest = revision(&self.key);
        if self.revision != latest {
            self.revision = latest;
            self.now = None;
        }
        let colours = self.canvas.colours(frame, &self.keys);
        let small = self.now.is_some() && difference(&self.shown, &colours) < VISIBLE;
        if let Some(sent) = self.sent.filter(|sent| small && sent.elapsed() < CALM) {
            self.late = Some(sent + CALM);
            return Ok(());
        }
        let instance = self.instance.clone();
        let sent = within_frame(&instance, || match self.write(&colours) {
            // Ktoś zmienił ustawienia skrótem albo na innej stronie. Druga
            // próba zaczyna od świeżego odczytu.
            Err(Error::ChangedMeanwhile | Error::NotConfirmed) => self.write(&colours),
            result => result,
        });
        self.late = None;
        self.sent = Some(Instant::now());
        self.shown = colours;
        // `ChangedMeanwhile` znaczyłoby, że nie ma już czego oddawać.
        sent.map_err(|error| match error {
            Error::ChangedMeanwhile => Error::NotConfirmed,
            error => error,
        })
    }

    fn refresh(&self) -> bool {
        self.late.is_some_and(|at| at <= Instant::now()) || self.revision != revision(&self.key)
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.late
    }

    fn release(&mut self) -> Result<(), Error> {
        self.now = None;
        self.late = None;
        self.shown.clear();
        within_frame(&self.instance, || {
            let back = give_back(&self.key, self.connection.as_ref())?;
            if let Some((_, Some(kept))) = back {
                wear::forget(&self.key, &kept.lights).map_err(|_| Error::HistoryUnavailable)?;
            }
            Ok(())
        })
    }

    fn pause(&self) -> Duration {
        PAUSE
    }
}

/// Spowalnia sterownik marki, gdy jego klatki trafiają do trwałej pamięci.
pub struct Gentle(pub Box<dyn Output>);

impl Output for Gentle {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.0.send(frame)
    }
    fn track_queue(&mut self, device: &str) -> bool {
        self.0.track_queue(device)
    }
    fn refresh(&self) -> bool {
        self.0.refresh()
    }
    fn refresh_at(&self) -> Option<Instant> {
        self.0.refresh_at()
    }
    fn selected(&mut self) {
        self.0.selected();
    }
    fn status(&self) -> Result<(), Error> {
        self.0.status()
    }
    fn release(&mut self) -> Result<(), Error> {
        self.0.release()
    }
    fn pause(&self) -> Duration {
        self.0.pause().max(PAUSE)
    }
    fn settles(&self) -> Duration {
        self.0.settles()
    }
    fn dropped(&self) -> u64 {
        self.0.dropped()
    }
}

/// Połączenie dla strony urządzenia. Gdy leci obraz, strona widzi światła
/// użytkownika, a jej zapis trafia na nie, nie na bieżącą klatkę.
pub fn guard(
    element: Element,
    instance: &str,
    connection: Arc<dyn Connection>,
) -> Arc<dyn Connection> {
    Arc::new(Guard {
        key: key(element, instance),
        inner: connection,
    })
}

struct Guard {
    key: String,
    inner: Arc<dyn Connection>,
}

impl Guard {
    /// Oddaje światła, wykonuje polecenie i każe zacząć obraz od nowa.
    fn alone(
        &self,
        run: impl FnOnce(Option<Settings>) -> Result<Settings, Error>,
    ) -> Result<Settings, Error> {
        let back = give_back(&self.key, self.inner.as_ref());
        *revisions().entry(self.key.clone()).or_default() += 1;
        let (now, kept) = match back? {
            Some((now, kept)) => (Some(now), kept),
            None => (None, None),
        };
        let result = run(now)?;
        // Następna klatka zrobi kopię już z nowych ustawień.
        if let Some(kept) = kept {
            wear::forget(&self.key, &kept.lights).map_err(|_| Error::HistoryUnavailable)?;
        }
        watch::changed();
        Ok(result)
    }
}

impl Connection for Guard {
    fn lacks_lighting(&self) -> bool {
        self.inner.lacks_lighting()
    }

    fn paints_live(&self) -> bool {
        self.inner.paints_live()
    }

    fn keyboard_shape(&self) -> Option<Shape> {
        self.inner.keyboard_shape()
    }

    fn can_preview_travel(&self) -> bool {
        self.inner.can_preview_travel()
    }

    fn preview_travel(&self, key: u16) -> Result<Box<dyn KeyTravel>, Error> {
        self.inner.preview_travel(key)
    }

    fn can_calibrate(&self) -> bool {
        self.inner.can_calibrate()
    }

    fn calibrate(&self) -> Result<Box<dyn Calibration>, Error> {
        self.inner.calibrate()
    }

    fn gamepad(&self) -> Option<&dyn crate::gamepad::Gamepad> {
        self.inner.gamepad()
    }

    fn read(&self) -> Result<Settings, Error> {
        let now = self.inner.read()?;
        Ok(match kept(&self.key, &now)? {
            Some(kept) => kept.lights.apply_lights(&now, self.inner.as_ref()),
            None => now,
        })
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.inner.battery()
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.alone(|now| {
            let Some(now) = now else {
                return self.inner.write(before, after);
            };
            let is_same =
                now.changed_from(before).is_empty() && before.changed_from(&now).is_empty();
            if !is_same {
                return Err(Error::ChangedMeanwhile);
            }
            self.inner.write(&now, after)
        })
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.inner.reshape(changed, draft)
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        self.inner.reshape_from(stored, changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.alone(|_| self.inner.select_profile(number))
    }

    fn select_profile_from(&self, shown: &Settings, number: u8) -> Result<Settings, Error> {
        self.alone(|_| self.inner.select_profile_from(shown, number))
    }

    fn restore_factory(&self) -> Result<Settings, Error> {
        self.alone(|_| self.inner.restore_factory())
    }
}

#[cfg(test)]
mod tests;
