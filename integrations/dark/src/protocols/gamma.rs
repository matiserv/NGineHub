//! ALU87B Gamma (1CA4:0101) z przełącznikami magnetycznymi. Klawisze wskazuje
//! kod HID, a odległości są w mikrometrach. Ramki pochodzą z konfiguratora
//! producenta i nikt nie sprawdził ich jeszcze na sprzęcie, dlatego zapis zawsze
//! poprzedza pełny, poprawny odczyt.
//!
//! `functions` opisuje DKS, Mod-Tap i podobne działania, `macros` makra w pamięci
//! klawiatury, a `sensors` podgląd skoku i kalibrację. Funkcje, których nie
//! rozumiemy w całości, zostają bez zmian.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Error, Input, Magnetic, Origin, Setting, Settings, SnapPair, Step, Storage, Topic,
        Unit, key_name,
    },
    lights::{Shape, form::Form},
    t,
};

use super::{Family, Sensors, entries::FN, port::Port, retention::Board as _};

pub(crate) mod axes;
mod functions;
pub(crate) mod live;
mod macros;
mod sensors;

/// Raport bez numeru, więc zaczyna się dodatkowym zerem.
const REPORT_SIZE: usize = 65;
const MARK: u8 = 0x5c;
/// Dane zaczynają się po znaczniku, długości, poleceniu i sumie.
const HEADER: usize = 4;
const DATA_SIZE: usize = 60;
const REPLY: u8 = 0x80;
const REPLY_TIME: Duration = Duration::from_millis(400);
/// Tyle obcych raportów pomijamy, czekając na odpowiedź.
const REPLY_ATTEMPTS: usize = 16;
const DELAY: Duration = Duration::from_millis(5);
const WRITE_DELAY: Duration = Duration::from_millis(30);
/// Przywracanie ustawień fabrycznych przepisuje całą pamięć.
const RESET_DELAY: Duration = Duration::from_secs(2);

const SYSTEM: u8 = 0x00;
const VERSION: u8 = 0x01;
const LIGHTING: u8 = 0x18;
const PARAMETERS: u8 = 0x23;
const TRAVEL: u8 = 0x29;
const KEY_COLOURS: u8 = 0x2a;
const PAIRS: u8 = 0x2c;

const LIGHTING_SIZE: usize = 44;
const TRAVEL_SIZE: usize = 15;
const TABLE_SIZE: usize = 57;
/// Po bajcie kierunku mieści się 14 wpisów po cztery bajty.
const ENTRIES: usize = 14;
const MOST_PAIRS: usize = 10;

/// Pierwszy bajt danych mówi, czy klawiatura ma zapisać, czy odpowiedzieć.
const WRITE: u8 = 1;

/// Położenie pól podświetlenia, liczone od początku danych.
mod light {
    pub const COLOUR: usize = 5;
    pub const FLAGS: usize = 37;
    pub const BRIGHTNESS: usize = 38;
    pub const EFFECT: usize = 39;
    pub const SPEED: usize = 40;
    pub const COLOURS: usize = 42;
    pub const END: usize = 43;
}
const ON_BIT: u8 = 1;
const DIRECTION_BIT: u8 = 2;
const MULTICOLOUR: u8 = 7;
const PER_KEY: u8 = 21;
const HIGHEST_EFFECT: u8 = 19;
/// Zgaszone światła mają osobny bit, a nie numer efektu.
const OFF: u32 = 0xff;

/// Co opisuje wpis klawisza.
mod attribute {
    /// Zwykłe działanie. Warstwy Fn mają numery od 1 do 3.
    pub const BASE: u8 = 0;
    pub const LAYERS: u8 = 4;
    pub const ACTUATION: u8 = 4;
    pub const MODE: u8 = 8;
    pub const PARTNER: u8 = 9;
    /// To samo miejsce co `PARTNER`, a znaczenie zależy od trybu klawisza.
    pub const OUTPUTS: u8 = 9;
    pub const MOMENTS: u8 = 13;
    pub const MACRO_START: u8 = 17;
    pub const MACRO_COUNT: u8 = 18;
    pub const TIME: u8 = 19;
    pub const PRESS: u8 = 20;
    pub const RELEASE: u8 = 21;
}

/// Tryb klawisza. Dolne cztery bity to funkcja dodatkowa, np. makro.
mod mode {
    pub const FUNCTION: u16 = 0x0f;
    pub const PAIR: u16 = 8;
    pub const OWN_POINT: u16 = 16;
    pub const RAPID: u16 = 32;
    pub const KNOWN: u16 = FUNCTION | OWN_POINT | RAPID;
}

/// Setne części milimetra, w których panel podaje odległości.
const POINT_LIMITS: std::ops::RangeInclusive<u32> = 10..=370;
const POINT_STEP: u32 = 10;
const DEAD_ZONE_LIMITS: std::ops::RangeInclusive<u32> = 0..=100;
const RAPID_DEFAULT: u32 = 30;
const MICROMETRES: u32 = 10;

/// Klucz egzemplarza wskazuje wynik próby, czy klawiatura zapamiętuje kolory.
pub struct Gamma(pub String);

type Data = [u8; DATA_SIZE];

fn report(command: u8, length: usize, data: &[u8]) -> Vec<u8> {
    let mut report = vec![0; REPORT_SIZE];
    report[1..4].copy_from_slice(&[MARK, length as u8, command]);
    report[1 + HEADER..][..data.len()].copy_from_slice(data);
    let last = report[HEADER + length];
    report[4] = [MARK, length as u8, command, last]
        .into_iter()
        .fold(0x35, u8::wrapping_add);
    report
}

fn send(
    port: &mut dyn Port,
    command: u8,
    length: usize,
    data: &[u8],
    delay: Duration,
) -> Result<(), Error> {
    port.send_output(&report(command, length, data))?;
    port.pause(delay);
    Ok(())
}

/// Potwierdzenia zapisu mogą mieć numer odpowiedzi, więc najpierw opróżniamy
/// kolejkę, a potem sprawdzamy, czy odpowiedź dotyczy tego pytania.
fn ask(
    port: &mut dyn Port,
    command: u8,
    length: usize,
    data: &[u8],
    ours: impl Fn(&Data) -> bool,
) -> Result<Data, Error> {
    for _ in 0..REPLY_ATTEMPTS {
        if port.input(Duration::ZERO)?.is_none() {
            break;
        }
    }
    send(port, command, length, data, DELAY)?;
    for _ in 0..REPLY_ATTEMPTS {
        let Some(reply) = port.input(REPLY_TIME)? else {
            return Err(Error::Unavailable);
        };
        if reply.len() != REPORT_SIZE - 1 || reply[0] != MARK || reply[2] != command | REPLY {
            continue;
        }
        let data: Data = reply[HEADER..].try_into().unwrap();
        if ours(&data) {
            return Ok(data);
        }
    }
    Err(Error::UnexpectedReply)
}

/// Wpis każdego klawisza bez jego kodu, w kolejności `KEYS`.
fn read_table(port: &mut dyn Port, command: u8, attribute: u8) -> Result<Vec<[u8; 3]>, Error> {
    read_entries(port, command, attribute, &KEYS)
}

fn read_entries(
    port: &mut dyn Port,
    command: u8,
    attribute: u8,
    all: &[u8],
) -> Result<Vec<[u8; 3]>, Error> {
    let mut table = Vec::with_capacity(all.len());
    for keys in all.chunks(ENTRIES) {
        let mut request = [0; TABLE_SIZE];
        for (entry, key) in request[1..].as_chunks_mut::<4>().0.iter_mut().zip(keys) {
            entry[..2].copy_from_slice(&[*key, attribute]);
        }
        let entries = |data: &Data| -> Vec<[u8; 4]> {
            let (entries, _) = data[1..TABLE_SIZE].as_chunks();
            entries[..keys.len()].to_vec()
        };
        let data = ask(port, command, TABLE_SIZE, &request, |data| {
            entries(data).iter().zip(keys).all(|(entry, key)| {
                entry[0] == *key && (command == KEY_COLOURS || entry[1] == attribute)
            })
        })?;
        let entries = entries(&data).into_iter();
        table.extend(entries.map(|[_, first, second, third]| [first, second, third]));
    }
    Ok(table)
}

fn read_numbers(port: &mut dyn Port, attribute: u8) -> Result<Vec<u16>, Error> {
    let table = read_table(port, PARAMETERS, attribute)?;
    let numbers = table.into_iter();
    Ok(numbers
        .map(|[_, low, high]| u16::from_le_bytes([low, high]))
        .collect())
}

/// Klawiatura zmienia tylko klawisze z listy. Wolne miejsca wypełnia kod,
/// którego żaden klawisz nie ma, taki sam jak w konfiguratorze.
fn table(filler: u8, entries: &[[u8; 4]]) -> [u8; TABLE_SIZE] {
    let mut data = [filler; TABLE_SIZE];
    data[0] = WRITE;
    for (place, entry) in data[1..].as_chunks_mut::<4>().0.iter_mut().zip(entries) {
        place.copy_from_slice(entry);
    }
    data
}

fn write_parameters(port: &mut dyn Port, entries: &[[u8; 4]]) -> Result<(), Error> {
    for part in entries.chunks(ENTRIES) {
        send(port, PARAMETERS, TABLE_SIZE, &table(0, part), WRITE_DELAY)?;
    }
    Ok(())
}

fn send_colours(port: &mut dyn Port, entries: &[[u8; 4]], patience: Duration) -> Result<(), Error> {
    let data = table(0xff, entries);
    send(port, KEY_COLOURS, TABLE_SIZE, &data, Duration::ZERO)?;
    settle(port, KEY_COLOURS, patience)
}

/// Zmienia kolory tylko w pamięci ulotnej. Pakiet z dokładnie jednym klawiszem
/// firmware traktuje jako koniec edycji i zapisuje całą tabelę na stałe,
/// dlatego samotny klawisz idzie dwa razy. Opis: docs/dark-project.md.
fn paint(port: &mut dyn Port, entries: &[[u8; 4]]) -> Result<(), Error> {
    for part in entries.chunks(ENTRIES) {
        match part {
            [only] => send_colours(port, &[*only; 2], WRITE_DELAY)?,
            _ => send_colours(port, part, WRITE_DELAY)?,
        }
    }
    Ok(())
}

/// Zapisuje kolory na stałe. Robi to dopiero ostatni klawisz, wysłany osobno,
/// więc pamięć kasuje się raz, bez względu na liczbę zmian.
fn save_colours(port: &mut dyn Port, entries: &[[u8; 4]]) -> Result<(), Error> {
    let Some((last, rest)) = entries.split_last() else {
        return Ok(());
    };
    paint(port, rest)?;
    send_colours(port, &[*last], REPLY_TIME)
}

/// Czeka na potwierdzenie polecenia, ale najwyżej `patience`. Jego brak nie
/// jest błędem, bo zapis i tak sprawdza późniejszy odczyt.
fn settle(port: &mut dyn Port, command: u8, patience: Duration) -> Result<(), Error> {
    let end = Instant::now() + patience;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match port.input(left)? {
            Some(reply) if reply.starts_with(&[MARK]) && reply[2] == command | REPLY => {
                return Ok(());
            }
            Some(_) if !left.is_zero() => {}
            _ => return Ok(()),
        }
    }
}

/// Punkt zadziałania i obie martwe strefy całej klawiatury, w mikrometrach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Travel {
    point: u16,
    top: u16,
    bottom: u16,
}

impl Travel {
    fn read(port: &mut dyn Port) -> Result<Self, Error> {
        let data = ask(port, TRAVEL, TRAVEL_SIZE, &[], |_| true)?;
        let number = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let travel = Self {
            point: number(3),
            top: number(5),
            bottom: number(7),
        };
        // Konfigurator producenta też odrzuca wartości spoza skoku klawisza.
        let sound =
            (100..=4000).contains(&travel.point) && travel.top <= 1000 && travel.bottom <= 1000;
        sound.then_some(travel).ok_or(Error::UnexpectedReply)
    }

    fn write(self, port: &mut dyn Port) -> Result<(), Error> {
        let mut data = [0; TRAVEL_SIZE];
        data[0] = WRITE;
        data[3..5].copy_from_slice(&self.point.to_le_bytes());
        data[5..7].copy_from_slice(&self.top.to_le_bytes());
        data[7..9].copy_from_slice(&self.bottom.to_le_bytes());
        send(port, TRAVEL, TRAVEL_SIZE, &data, WRITE_DELAY)
    }
}

/// Wszystko, co panel pokazuje. Listy są w kolejności `KEYS`.
struct Memory {
    lighting: Data,
    colours: Vec<[u8; 3]>,
    /// Fn świeci, ale nie ma go w `KEYS`, bo nie wolno zmienić jego działania.
    fn_colour: Option<[u8; 3]>,
    /// Warstwa zwykła i te z klawiszem Fn, które klawiatura potrafi podać.
    layers: Vec<Vec<u16>>,
    travel: Travel,
    modes: Vec<u16>,
    points: Vec<u16>,
    press: Vec<u16>,
    release: Vec<u16>,
    /// Kod drugiego klawisza pary albo zero.
    partners: Vec<u8>,
    extras: Vec<functions::Extra>,
    /// `None`, gdy klawiatura nie oddaje zapisanych makr.
    macros: Option<macros::Macros>,
    version: Option<String>,
}

fn read_lighting(port: &mut dyn Port) -> Result<Data, Error> {
    let mut request = [0; LIGHTING_SIZE];
    request[light::END] = 0xff;
    let lighting = ask(port, LIGHTING, LIGHTING_SIZE, &request, |_| true)?;
    let effect = lighting[light::EFFECT];
    if (effect > HIGHEST_EFFECT && effect != PER_KEY)
        || lighting[light::BRIGHTNESS] > 4
        || lighting[light::SPEED] > 4
    {
        return Err(Error::UnexpectedReply);
    }
    Ok(lighting)
}

/// Tylko w tym efekcie widać kolory poszczególnych klawiszy.
fn shows_keys(lighting: &Data) -> bool {
    lighting[light::FLAGS] & ON_BIT != 0
        && lighting[light::EFFECT] == PER_KEY
        && lighting[light::BRIGHTNESS] > 0
}

impl Memory {
    fn read(port: &mut dyn Port) -> Result<Self, Error> {
        let lighting = read_lighting(port)?;
        let mut layers = vec![read_numbers(port, attribute::BASE)?];
        for layer in 1..attribute::LAYERS {
            // Konfigurator nigdy o nie nie pyta, więc starszy firmware może
            // tego nie umieć. Reszta ustawień działa i tak.
            match read_numbers(port, layer) {
                Ok(keys) => layers.push(keys),
                Err(error) => {
                    ngine_core::trace::error("dark", format_args!("Gamma Fn {layer}: {error:?}"));
                    break;
                }
            }
        }
        let modes = read_numbers(port, attribute::MODE)?;
        let is_paired = |mode: &u16| mode & mode::FUNCTION == mode::PAIR;
        let partners = match modes.iter().any(is_paired) {
            true => read_numbers(port, attribute::PARTNER)?,
            false => vec![0; KEYS.len()],
        };
        let partners =
            modes.iter().zip(partners).map(
                |(mode, partner)| {
                    if is_paired(mode) { partner as u8 } else { 0 }
                },
            );
        Ok(Self {
            lighting,
            colours: read_table(port, KEY_COLOURS, 0)?,
            fn_colour: read_fn_colour(port),
            layers,
            travel: Travel::read(port)?,
            partners: partners.collect(),
            extras: functions::read(port, &modes)?,
            macros: macros::Macros::read(port, &modes)?,
            modes,
            points: read_numbers(port, attribute::ACTUATION)?,
            press: read_numbers(port, attribute::PRESS)?,
            release: read_numbers(port, attribute::RELEASE)?,
            version: read_version(port).ok(),
        })
    }

    fn describe(&self) -> Settings {
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.can_restore_factory = true;
        if let Some(version) = &self.version {
            settings.details.push(("Firmware".into(), version.clone()));
        }
        let settings = self.describe_lighting(settings);
        let settings = self.describe_keys(settings);
        self.describe_travel(settings)
    }

    fn describe_lighting(&self, settings: Settings) -> Settings {
        let field = |at: usize| u32::from(self.lighting[at]);
        let is_on = self.lighting[light::FLAGS] & ON_BIT != 0;
        let effect = if is_on { field(light::EFFECT) } else { OFF };
        let direction = field(light::FLAGS) & u32::from(DIRECTION_BIT);
        let [blue, green, red] = self.lighting[light::COLOUR..][..3].try_into().unwrap();
        settings
            .with(Setting::Effect, Input::choice(effect, &effects()))
            .with(
                Setting::Brightness,
                Input::range(field(light::BRIGHTNESS), 0..=4, 1, Unit::Level),
            )
            .with(
                Setting::Speed,
                Input::range(field(light::SPEED), 0..=4, 1, Unit::Level),
            )
            // Producent opisuje kierunki inaczej przy odczycie i przy zapisie,
            // więc nie udajemy, że wiemy, który jest który.
            .with(
                Setting::Direction,
                Input::choice(
                    direction,
                    &Choice::list(&[(0, "1"), (DIRECTION_BIT.into(), "2")]),
                ),
            )
            .with(
                Setting::RandomColour,
                Input::Toggle(self.lighting[light::COLOURS] == MULTICOLOUR),
            )
            .with(Setting::Colour(1), Input::Colour(Rgb(red, green, blue)))
    }

    fn describe_keys(&self, mut settings: Settings) -> Settings {
        let actions = actions();
        for (index, &key) in KEYS.iter().enumerate() {
            let [red, green, blue] = self.colours[index];
            settings = settings.with(
                Setting::KeyColour(key),
                Input::Colour(Rgb(red, green, blue)),
            );
            for (layer, keys) in self.layers.iter().enumerate() {
                // Makro nadpisałoby wybór, dopóki klawisz ma jego tryb.
                if layer == 0 && self.function(index) != 0 && self.function(index) != mode::PAIR {
                    continue;
                }
                settings = settings.with(
                    Setting::LayerKey(layer as u8, key),
                    Input::choice(keys[index].into(), &actions),
                );
            }
        }
        if let Some([red, green, blue]) = self.fn_colour {
            let colour = Input::Colour(Rgb(red, green, blue));
            settings = settings.with(Setting::KeyColour(FN), colour);
        }
        for pair in SnapPair::ALL {
            if self.can_pair(pair) {
                settings = settings.with(Setting::SnapTap(pair), Input::Toggle(self.is_pair(pair)));
            }
        }
        settings
    }

    fn describe_travel(&self, settings: Settings) -> Settings {
        let zone = |value: u16| Input::range(hundredths(value), DEAD_ZONE_LIMITS, 1, Unit::Travel);
        let mut settings = settings
            .with(Setting::ActuationPoint, distance(self.travel.point))
            .with(Setting::TopDeadZone, zone(self.travel.top))
            .with(Setting::BottomDeadZone, zone(self.travel.bottom));
        let first = place(FIRST_KEY);
        if self.is_adjustable(first) {
            settings = settings
                .with(Setting::RapidTrigger, Input::Toggle(self.is_rapid(first)))
                .with(Setting::RapidTriggerPress, rapid(self.press[first]))
                .with(Setting::RapidTriggerRelease, rapid(self.release[first]));
        }
        for (index, &key) in KEYS.iter().enumerate() {
            settings = self.describe_function(settings, index, key);
            if !self.is_adjustable(index) {
                continue;
            }
            let field = |parameter| Setting::Magnetic(key.into(), parameter);
            settings = settings
                .with(field(Magnetic::Actuation), distance(self.point(index)))
                .with(field(Magnetic::Rapid), Input::Toggle(self.is_rapid(index)))
                .with(field(Magnetic::Press), rapid(self.press[index]))
                .with(field(Magnetic::Release), rapid(self.release[index]));
        }
        settings
    }

    /// Parę Snap Tap zmienia osobny przełącznik, a nieznanych bitów trybu nie
    /// ruszamy.
    fn describe_function(&self, settings: Settings, index: usize, key: u8) -> Settings {
        let function = self.function(index);
        if self.modes[index] & !mode::KNOWN != 0 || function == mode::PAIR {
            return settings;
        }
        let has_macros = self.macros.is_some();
        let extra = &self.extras[index];
        let settings = functions::page(has_macros).describe(settings, key, function, extra);
        let macros = self.macros.as_ref();
        match macros.and_then(|macros| macros.events(key)) {
            Some(events) => macros::describe(settings, key, events),
            None => settings,
        }
    }

    fn function(&self, index: usize) -> u16 {
        self.modes[index] & mode::FUNCTION
    }

    /// Klawisze z makrem, DKS i podobnymi oraz z nieznanymi bitami zostawiamy.
    fn is_adjustable(&self, index: usize) -> bool {
        self.modes[index] & !mode::KNOWN == 0 && matches!(self.function(index), 0 | mode::PAIR)
    }

    fn is_rapid(&self, index: usize) -> bool {
        self.modes[index] & mode::RAPID != 0
    }

    /// Bez własnego punktu klawisz korzysta ze wspólnego.
    fn point(&self, index: usize) -> u16 {
        let own = self.modes[index] & (mode::OWN_POINT | mode::RAPID) != 0;
        match self.points[index] {
            point if own && point != 0 => point,
            _ => self.travel.point,
        }
    }

    fn is_pair(&self, pair: SnapPair) -> bool {
        let [first, second] = pair.keys();
        self.partners[place(first)] == second && self.partners[place(second)] == first
    }

    /// Klawisz z inną funkcją albo innym partnerem straciłby swoje ustawienia.
    fn can_pair(&self, pair: SnapPair) -> bool {
        let free = |key| self.function(place(key)) == 0;
        self.is_pair(pair) || pair.keys().into_iter().all(free)
    }

    fn write_lighting(
        &self,
        port: &mut dyn Port,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<(), Error> {
        let mut data = [0; LIGHTING_SIZE];
        // Dalsze barwy efektu nie mają kontrolek, ale mają zostać.
        data[light::COLOUR..].copy_from_slice(&self.lighting[light::COLOUR..LIGHTING_SIZE]);
        data[0] = WRITE;
        data[light::FLAGS] &= ON_BIT | DIRECTION_BIT;
        data[light::SPEED + 1] = 0;
        data[light::END] = 0xff;
        for &setting in changed {
            let number = after.number(setting).unwrap_or_default();
            let flags = &mut data[light::FLAGS];
            match setting {
                Setting::Effect if number == OFF => *flags &= !ON_BIT,
                Setting::Effect => {
                    *flags |= ON_BIT;
                    data[light::EFFECT] = number as u8;
                }
                Setting::Brightness => data[light::BRIGHTNESS] = number as u8,
                Setting::Speed => data[light::SPEED] = number as u8,
                Setting::Direction => *flags = *flags & !DIRECTION_BIT | number as u8,
                Setting::RandomColour => {
                    let many = after.is_on(setting) == Some(true);
                    data[light::COLOURS] = if many { MULTICOLOUR } else { 0 };
                }
                Setting::Colour(1) => {
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    data[light::COLOUR..][..3].copy_from_slice(&[blue, green, red]);
                }
                _ => {}
            }
        }
        send(port, LIGHTING, LIGHTING_SIZE, &data, WRITE_DELAY)
    }

    fn write_travel(
        &self,
        port: &mut dyn Port,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<(), Error> {
        let mut travel = self.travel;
        for (setting, field) in [
            (Setting::ActuationPoint, &mut travel.point),
            (Setting::TopDeadZone, &mut travel.top),
            (Setting::BottomDeadZone, &mut travel.bottom),
        ] {
            if let Some(value) = after.number(setting).filter(|_| changed.contains(&setting)) {
                *field = micrometres(value);
            }
        }
        if travel != self.travel {
            travel.write(port)?;
        }
        let entries = self.switch_changes(changed, after);
        write_parameters(port, &entries)
    }

    /// Klawisze, które wracają do zwykłego działania. Dopiero po tym przyjmują
    /// wspólny punkt zadziałania albo parę.
    fn clear_functions(
        &mut self,
        port: &mut dyn Port,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<(), Error> {
        let mut entries = Vec::new();
        for (index, &key) in KEYS.iter().enumerate() {
            let own = Setting::Magnetic(key.into(), Magnetic::Function);
            if changed.contains(&own) && after.number(own) == Some(functions::NONE.into()) {
                self.modes[index] &= !mode::FUNCTION;
                let [low, high] = self.modes[index].to_le_bytes();
                entries.push([key, attribute::MODE, low, high]);
            }
        }
        write_parameters(port, &entries)
    }

    /// Klawisze, których funkcja albo któreś z jej pól się zmieniło.
    fn changed_functions(&self, changed: &[Setting], after: &Settings) -> Vec<(u8, u16)> {
        let mut functions = Vec::new();
        for &key in &KEYS {
            let is_touched = changed.iter().any(|setting| {
                matches!(setting, Setting::Magnetic(id, field) if *id == u16::from(key)
                    && !matches!(field, Magnetic::Actuation | Magnetic::Rapid
                        | Magnetic::Press | Magnetic::Release))
            });
            let own = Setting::Magnetic(key.into(), Magnetic::Function);
            let function = after.number(own).unwrap_or_default() as u16;
            if is_touched && function != functions::NONE {
                functions.push((key, function));
            }
        }
        functions
    }

    /// Wspólne suwaki obejmują wszystkie klawisze, a wybór dla jednego klawisza
    /// ma przed nimi pierwszeństwo.
    fn switch_changes(&self, changed: &[Setting], after: &Settings) -> Vec<[u8; 4]> {
        let mut entries = Vec::new();
        for (index, &key) in KEYS.iter().enumerate() {
            if !self.is_adjustable(index) {
                continue;
            }
            let chosen = |parameter, shared| {
                let own = Setting::Magnetic(key.into(), parameter);
                [own, shared]
                    .into_iter()
                    .find(|setting| changed.contains(setting))
            };
            let mut change = |attribute, value: u16| {
                let [low, high] = value.to_le_bytes();
                entries.push([key, attribute, low, high]);
            };
            let toggled = chosen(Magnetic::Rapid, Setting::RapidTrigger);
            let is_rapid = toggled
                .and_then(|setting| after.is_on(setting))
                .unwrap_or(self.is_rapid(index));
            let mut has_own_point = self.modes[index] & mode::OWN_POINT != 0;
            let point = chosen(Magnetic::Actuation, Setting::ActuationPoint);
            if let Some(setting) = point {
                has_own_point = setting != Setting::ActuationPoint;
                let value = micrometres(after.number(setting).unwrap_or_default());
                if has_own_point || is_rapid {
                    change(attribute::ACTUATION, value);
                }
            }
            for (parameter, shared, attribute, stored) in [
                (
                    Magnetic::Press,
                    Setting::RapidTriggerPress,
                    attribute::PRESS,
                    self.press[index],
                ),
                (
                    Magnetic::Release,
                    Setting::RapidTriggerRelease,
                    attribute::RELEASE,
                    self.release[index],
                ),
            ] {
                let setting = chosen(parameter, shared);
                let value = setting.and_then(|setting| after.number(setting));
                if let Some(value) = value {
                    change(attribute, micrometres(value));
                } else if is_rapid && !self.is_rapid(index) && stored == 0 {
                    // Zero po włączeniu nie miałoby sensu, a panel pokazał 0,3 mm.
                    change(attribute, micrometres(RAPID_DEFAULT));
                }
            }
            // Producent nigdy nie łączy obu bitów w jednym klawiszu.
            let own = match (is_rapid, has_own_point) {
                (true, _) => mode::RAPID,
                (false, true) => mode::OWN_POINT,
                (false, false) => 0,
            };
            let mode = self.function(index) | own;
            if mode != self.modes[index] && (toggled.is_some() || point.is_some()) {
                change(attribute::MODE, mode);
            }
        }
        entries
    }

    /// Klawiatura przyjmuje całą listę par naraz, więc dopisujemy do niej
    /// także te, których panel nie pokazuje.
    fn write_pairs(
        &self,
        port: &mut dyn Port,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<(), Error> {
        const ENABLE: [u8; 4] = [0x61, 1, 0xff, 0xff];
        let mut pairs: Vec<[u8; 2]> = Vec::new();
        for (&key, &partner) in KEYS.iter().zip(&self.partners) {
            if partner != 0 && !pairs.contains(&[partner, key]) {
                pairs.push([key, partner]);
            }
        }
        let mut freed = Vec::new();
        for pair in SnapPair::ALL {
            let setting = Setting::SnapTap(pair);
            if !changed.contains(&setting) {
                continue;
            }
            let keys = pair.keys();
            pairs.retain(|other| !keys.contains(&other[0]) && !keys.contains(&other[1]));
            if after.is_on(setting) == Some(true) {
                pairs.push(keys);
            } else {
                freed.extend(keys);
            }
        }
        if pairs.len() > MOST_PAIRS {
            return Err(Error::UnexpectedReply);
        }
        if !pairs.is_empty() {
            let mut data = vec![WRITE];
            data.extend(
                pairs
                    .iter()
                    .flat_map(|&[first, second]| [first, second, second, first]),
            );
            send(port, PAIRS, data.len(), &data, WRITE_DELAY)?;
            send(port, SYSTEM, ENABLE.len(), &ENABLE, WRITE_DELAY)?;
        }
        let entries: Vec<_> = freed
            .into_iter()
            .map(|key| {
                let mode = self.modes[place(key)] & !mode::FUNCTION;
                let [low, high] = mode.to_le_bytes();
                [key, attribute::MODE, low, high]
            })
            .collect();
        write_parameters(port, &entries)
    }
}

/// Nie wiemy, czy każdy firmware oddaje ten wpis, a reszta działa bez niego.
fn read_fn_colour(port: &mut dyn Port) -> Option<[u8; 3]> {
    match read_entries(port, KEY_COLOURS, 0, &[FN_LIGHT]) {
        Ok(entries) => entries.first().copied(),
        Err(error) => {
            ngine_core::trace::note("dark", format_args!("Gamma Fn light: {error:?}"));
            None
        }
    }
}

fn read_version(port: &mut dyn Port) -> Result<String, Error> {
    /// Tyle bajtów po numerach wersji części zajmuje opis tekstowy.
    const TEXT: std::ops::Range<usize> = 26..42;
    let data = ask(port, VERSION, 2, &[0xff, 0xff], |_| true)?;
    let text = data[TEXT].split(|&byte| byte == 0).next();
    let text = std::str::from_utf8(text.unwrap_or_default()).map_err(|_| Error::UnexpectedReply)?;
    let text = text.trim();
    let is_plain = !text.is_empty() && text.bytes().all(|byte| (0x20..0x7f).contains(&byte));
    is_plain
        .then(|| text.to_owned())
        .ok_or(Error::UnexpectedReply)
}

impl Family for Gamma {
    fn keyboard_shape(&self) -> Option<Shape> {
        Some(shape())
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let memory = self.memory(port)?;
        if let Some(version) = memory.version.clone() {
            let ready = shows_keys(&memory.lighting);
            live::Board::sessions().observe(&self.0, &live::Board { version }, ready);
        }
        Ok(memory.describe())
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let mut memory = self.memory(port)?;
        let now = memory.describe();
        let changed = after.changed_from(before);
        // Skrót na klawiaturze mógł zmienić to samo ustawienie, a po zmianie
        // efektu suwaki na stronie należą do poprzedniego.
        let is_light = |setting: &Setting| setting.topic() == Topic::Lighting;
        let touches_light = changed.iter().any(is_light);
        let is_stale = |setting: &Setting| now.value(*setting) != before.value(*setting);
        if changed.iter().any(is_stale) || touches_light && is_stale(&Setting::Effect) {
            return Err(Error::ChangedMeanwhile);
        }
        let functions = memory.changed_functions(&changed, after);
        let is_macro = |(_, function): &(u8, u16)| *function == functions::MACRO;
        let macro_keys = functions.iter().filter(|one| is_macro(one));
        let macro_keys: Vec<u8> = macro_keys.map(|(key, _)| *key).collect();
        let plans = match &mut memory.macros {
            Some(macros) => macros.plan(macro_keys, &changed, after)?,
            None if macro_keys.is_empty() => Vec::new(),
            None => return Err(Error::ChangedMeanwhile),
        };
        if touches_light {
            memory.write_lighting(port, &changed, after)?;
        }
        let mut colours = Vec::new();
        let mut layers = Vec::new();
        for &setting in &changed {
            match setting {
                Setting::KeyColour(key) => {
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    let code = if key == FN { FN_LIGHT } else { key };
                    colours.push([code, red, green, blue]);
                }
                Setting::LayerKey(layer, key) => {
                    let action = after.number(setting).unwrap_or_default() as u16;
                    let [code, kind] = action.to_le_bytes();
                    layers.push([key, layer, code, kind]);
                }
                _ => {}
            }
        }
        if !colours.is_empty() {
            save_colours(port, &self.repaint(colours))?;
        }
        write_parameters(port, &layers)?;
        memory.clear_functions(port, &changed, after)?;
        if changed.iter().any(|own| own.topic() == Topic::Response) {
            memory.write_travel(port, &changed, after)?;
        }
        if changed.iter().any(|own| matches!(own, Setting::SnapTap(_))) {
            memory.write_pairs(port, &changed, after)?;
        }
        for (key, function) in functions.into_iter().filter(|one| !is_macro(one)) {
            let index = place(key);
            let stored = (memory.function(index) == function).then_some(&memory.extras[index]);
            functions::write(port, key, function, stored, &changed, after)?;
        }
        plans.iter().try_for_each(|plan| plan.write(port))
    }

    /// Klawisz ma jedną funkcję naraz, więc wybór jednej chowa kontrolki innych.
    fn reshape_from(&self, stored: &Settings, changed: Setting, mut draft: Settings) -> Settings {
        let page = functions::page(true);
        match changed {
            Setting::Magnetic(id, Magnetic::Function) => {
                let base = |key| Setting::LayerKey(0, key);
                draft = page.reshape(stored, changed, draft, base);
                let first = Setting::Magnetic(id, Magnetic::Macro(1, Step::Event));
                let is_macro = draft.number(changed) == Some(functions::MACRO.into());
                match u8::try_from(id) {
                    Ok(key) if is_macro && draft.input(first).is_none() => {
                        macros::describe(draft, key, &macros::press(key))
                    }
                    _ => draft,
                }
            }
            Setting::Magnetic(id, Magnetic::Macro(step, _)) => match u8::try_from(id) {
                Ok(key) => macros::reshape(key, step, draft),
                Err(_) => draft,
            },
            _ => page.reshape(stored, changed, draft, |key| Setting::LayerKey(0, key)),
        }
    }

    fn paints_live(&self) -> bool {
        let state = live::Board::sessions().state(&self.0);
        state.is_some_and(|state| state.board.forgets())
    }

    fn sensors(&self) -> Option<&'static Sensors> {
        Some(&sensors::SENSORS)
    }

    fn restore_factory(&self, port: &mut dyn Port) -> Result<(), Error> {
        const RESET: [u8; 3] = [0x11, 0xff, 0xff];
        // Obca elektronika za tym samym numerem nie dostanie tego polecenia.
        Memory::read(port)?;
        live::Board::sessions().repainted(&self.0, None);
        send(port, SYSTEM, RESET.len(), &RESET, RESET_DELAY)
    }
}

impl Gamma {
    /// W czasie próby i animacji klawiatura oddaje nasze kolory, a strona ma
    /// pokazać te, które wybrał użytkownik.
    fn memory(&self, port: &mut dyn Port) -> Result<Memory, Error> {
        let mut memory = Memory::read(port)?;
        if let Some(own) = live::Board::sessions().own(&self.0) {
            let mut own = own
                .into_iter()
                .map(|Rgb(red, green, blue)| [red, green, blue]);
            memory.colours = own.by_ref().take(KEYS.len()).collect();
            memory.fn_colour = memory.fn_colour.and(own.next());
        }
        Ok(memory)
    }

    /// Zapis utrwala całą tabelę, więc w czasie próby i animacji najpierw
    /// wracają do niej wszystkie kolory użytkownika, nie tylko zmienione.
    fn repaint(&self, changes: Vec<[u8; 4]>) -> Vec<[u8; 4]> {
        let sessions = live::Board::sessions();
        let Some(mut own) = sessions.own(&self.0) else {
            return changes;
        };
        for (code, colour) in live::codes().zip(&mut own) {
            if let Some([_, r, g, b]) = changes.iter().find(|change| change[0] == code) {
                *colour = Rgb(*r, *g, *b);
            }
        }
        sessions.repainted(&self.0, Some(own.clone()));
        live::entries(&own).collect()
    }
}

fn hundredths(micrometres: u16) -> u32 {
    u32::from(micrometres) / MICROMETRES
}

fn micrometres(hundredths: u32) -> u16 {
    (hundredths * MICROMETRES) as u16
}

fn distance(value: u16) -> Input {
    Input::range(hundredths(value), POINT_LIMITS, POINT_STEP, Unit::Travel)
}

fn rapid(value: u16) -> Input {
    let value = match hundredths(value) {
        0 => RAPID_DEFAULT,
        value => value,
    };
    Input::range(value, POINT_LIMITS, POINT_STEP, Unit::Travel)
}

/// Producent nadał efektom same numery i tak podpisuje je w konfiguratorze.
fn effects() -> Arc<[Choice]> {
    const NUMBERED: [&str; HIGHEST_EFFECT as usize] = [
        "M1", "M2", "M3", "M4", "M5", "M6", "M7", "M8", "M9", "M10", "M11", "M12", "M13", "M14",
        "M15", "M16", "M17", "M18", "M19",
    ];
    let named = [
        (OFF, t!("device.light.off")),
        (0, t!("device.light.static")),
        (PER_KEY.into(), t!("device.light.per_key")),
    ];
    let numbered = (1..).zip(NUMBERED);
    let all: Vec<_> = named.into_iter().chain(numbered).collect();
    Choice::list(&all)
}

/// Kod i rodzaj działania w kolejności, w jakiej leżą w pamięci.
const fn action(kind: u8, code: u8) -> u32 {
    (kind as u32) << 8 | code as u32
}

/// Klawisze multimedialne to kody HID z dopisaną jedynką. Konfigurator ma
/// pomyłkę w „ciszej” i „następny”, dlatego trzymamy się numerów z normy.
const fn media(usage: u16) -> u32 {
    0x1000 | usage as u32
}

fn actions() -> Arc<[Choice]> {
    const MOUSE: u8 = 0x73;
    let special = [
        (action(0xff, 0xff), t!("device.key.disabled")),
        (action(FN, 1), "Fn 1"),
        (action(FN, 2), "Fn 2"),
        (action(FN, 3), "Fn 3"),
        (media(0xe9), t!("device.key.volume_up")),
        (media(0xea), t!("device.key.volume_down")),
        (media(0xe2), t!("device.key.mute")),
        (media(0xcd), t!("device.key.play")),
        (media(0xb5), t!("device.key.next")),
        (media(0xb6), t!("device.key.previous")),
        (action(MOUSE, 1), t!("device.key.left_click")),
        (action(MOUSE, 2), t!("device.key.right_click")),
        (action(MOUSE, 3), t!("device.key.middle_click")),
        (action(MOUSE, 4), t!("device.mouse.back")),
        (action(MOUSE, 5), t!("device.mouse.forward")),
        (action(MOUSE, 8), t!("device.mouse.wheel_up")),
        (action(MOUSE, 9), t!("device.mouse.wheel_down")),
    ];
    let keys = KEYS.iter().map(|&key| (action(0, key), key_name(key)));
    let all: Vec<_> = special.into_iter().chain(keys).collect();
    Choice::list(&all)
}

const FIRST_KEY: u8 = 0x04;
/// Pod takim kodem klawiatura trzyma kolor diody Fn.
const FN_LIGHT: u8 = 1;

/// Miejsca wszystkich klawiszy. Ostatni jest Fn, który też ma diodę.
fn shape() -> Shape {
    Form::Tenkeyless.shape(KEYS.into_iter().chain([FN]))
}

fn place(key: u8) -> usize {
    KEYS.iter()
        .position(|&other| other == key)
        .expect("klawisz spoza układu")
}

/// Kody HID klawiszy układu ANSI. Nie ma tu Fn, którego nie wolno zabrać.
#[rustfmt::skip]
const KEYS: [u8; 86] = [
    0x29, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x35, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a, 0x49, 0x4a,
    0x4b, 0x2b, 0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30, 0x31, 0x4c,
    0x4d, 0x4e, 0x39, 0x04, 0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x28, 0xe1,
    0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xe5, 0x52, 0xe0, 0xe3, 0xe2, 0x2c,
    0xe6, 0x65, 0xe4, 0x50, 0x51, 0x4f,
];

#[cfg(test)]
mod tests;
