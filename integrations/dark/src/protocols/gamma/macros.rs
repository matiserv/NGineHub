//! Makra w pamięci klawiatury. Makro to lista kroków po cztery bajty: kod
//! klawisza, zero i dwunastobitowa pauza w milisekundach z kierunkiem ruchu
//! w najwyższych bitach. Klawisz pamięta adres pierwszego kroku i ich liczbę.
//!
//! Konfigurator tylko zapisuje makra i każde kładzie pod tym samym adresem,
//! więc ostatnie zasłania poprzednie. Dajemy im osobne miejsca, a edycję
//! włączamy dopiero wtedy, gdy klawiatura umie też oddać zapisane kroki.

use std::collections::BTreeMap;
use std::time::Duration;

use ngine_core::device::{Error, Setting, Settings};

use super::{
    KEYS, PARAMETERS, WRITE, ask, attribute, functions, mode, place, read_numbers, send,
    write_table,
};
pub use crate::protocols::macros::press;
use crate::protocols::{
    macros::{Event, Owner, Script},
    port::Port,
};

const COMMAND: u8 = 0x20;
const SIZE: usize = 60;
/// Kierunek, adres i liczba kroków w tym pakiecie.
const PREFIX: usize = 4;
/// Tyle kroków mieści jeden pakiet.
const PART: usize = 14;
const DELAY: Duration = Duration::from_millis(50);

/// Pierwszy krok pierwszego makra. Pod tym adresem zapisuje je konfigurator.
const FIRST: u16 = 0x0100;
const SLOTS: u16 = 7;
pub const MOST: usize = 32;
/// Ostatni pakiet obszaru, do którego sięga konfigurator. Nasze makra tam nie
/// dochodzą, więc samo pytanie niczego nie narazi.
const SPARE: u16 = 0x01ee;

const PRESS: u8 = 0x80;
const RELEASE: u8 = 0x10;
const LONGEST_PAUSE: u16 = 0x0fff;

/// Tak konfigurator wypełnia miejsca za ostatnim krokiem.
const EMPTY: [u8; 4] = [0, 0, 0, PRESS];

fn encode(event: &Event) -> [u8; 4] {
    let [low, high] = event.pause.min(LONGEST_PAUSE).to_le_bytes();
    let direction = if event.is_press { PRESS } else { RELEASE };
    [event.code, 0, low, high | direction]
}

fn decode([code, zero, low, high]: [u8; 4]) -> Option<Event> {
    let is_press = match high & 0xf0 {
        PRESS => true,
        RELEASE => false,
        _ => return None,
    };
    (zero == 0 && KEYS.contains(&code)).then_some(Event {
        code,
        is_press,
        pause: u16::from_le_bytes([low, high & 0x0f]),
    })
}

fn script(key: u8) -> Script<'static> {
    Script {
        owner: Owner::Key(key),
        keys: &KEYS,
        most: MOST,
        shortest: 0,
    }
}

/// Adres i długość makra jednego klawisza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: u16,
    count: u16,
}

impl Span {
    fn overlaps(self, other: Self) -> bool {
        let end = |span: Self| u32::from(span.start) + u32::from(span.count);
        u32::from(self.start) < end(other) && u32::from(other.start) < end(self)
    }
}

/// Makra wszystkich klawiszy, które je mają.
#[derive(Default)]
pub struct Macros {
    spans: BTreeMap<u8, Span>,
    /// Bez makr, których kroków nie rozumiemy. Te zostają, jakie były.
    events: BTreeMap<u8, Vec<Event>>,
}

impl Macros {
    /// `None`, gdy klawiatura nie oddaje kroków, więc zapisu nie dałoby się
    /// sprawdzić.
    pub fn read(port: &mut dyn Port, modes: &[u16]) -> Result<Option<Self>, Error> {
        if let Err(error) = read_part(port, SPARE, PART) {
            ngine_core::trace::note("dark", format_args!("Gamma macros: {error:?}"));
            return Ok(None);
        }
        let used = KEYS.iter().zip(modes);
        let used = used.filter(|(_, mode)| *mode & mode::FUNCTION == functions::MACRO);
        let used: Vec<u8> = used.map(|(key, _)| *key).collect();
        let mut macros = Self::default();
        if used.is_empty() {
            return Ok(Some(macros));
        }
        let starts = read_numbers(port, attribute::MACRO_START)?;
        let counts = read_numbers(port, attribute::MACRO_COUNT)?;
        for key in used {
            let (start, count) = (starts[place(key)], counts[place(key)]);
            macros.spans.insert(key, Span { start, count });
            if (1..=MOST).contains(&usize::from(count))
                && let Some(events) = read_events(port, start, count.into())?
            {
                macros.events.insert(key, events);
            }
        }
        Ok(Some(macros))
    }

    pub fn events(&self, key: u8) -> Option<&[Event]> {
        self.events.get(&key).map(Vec::as_slice)
    }

    /// Miejsce klawisza, o ile nikt inny z niego nie korzysta, albo pierwsze
    /// wolne. Konfigurator potrafi dać kilku klawiszom to samo makro.
    fn room(&self, key: u8) -> Result<Span, Error> {
        let slots = (0..SLOTS).map(|slot| Span {
            start: FIRST + slot * MOST as u16,
            count: MOST as u16,
        });
        let is_free = |span: &Span| {
            let mut others = self.spans.iter().filter(|(other, _)| **other != key);
            !others.any(|(_, other)| span.overlaps(*other))
        };
        let own = self.spans.get(&key).map(|span| span.start);
        let mut free: Vec<_> = slots.filter(is_free).collect();
        free.sort_by_key(|span| Some(span.start) != own);
        free.first().copied().ok_or(Error::NoRoom)
    }

    /// Wybiera miejsce dla każdego zmienionego makra, zanim cokolwiek wyślemy.
    pub fn plan(
        &mut self,
        keys: impl IntoIterator<Item = u8>,
        changed: &[Setting],
        after: &Settings,
    ) -> Result<Vec<Plan>, Error> {
        let mut plans = Vec::new();
        for key in keys {
            let events = script(key).wanted(changed, after, self.events(key).unwrap_or_default());
            if events.is_empty() {
                return Err(Error::UnexpectedReply);
            }
            let mut span = self.room(key)?;
            span.count = events.len() as u16;
            self.spans.insert(key, span);
            plans.push(Plan { key, span, events });
        }
        Ok(plans)
    }
}

/// Gotowe makro razem z adresem.
pub struct Plan {
    key: u8,
    span: Span,
    events: Vec<Event>,
}

impl Plan {
    pub fn write(&self, port: &mut dyn Port) -> Result<(), Error> {
        for (part, start) in self
            .events
            .chunks(PART)
            .zip((self.span.start..).step_by(PART))
        {
            let mut data = [0; SIZE];
            let [low, high] = start.to_le_bytes();
            data[..PREFIX].copy_from_slice(&[WRITE, low, high, part.len() as u8]);
            let steps = part.iter().map(encode);
            let steps = steps.chain(std::iter::repeat(EMPTY));
            for (place, step) in data[PREFIX..].as_chunks_mut().0.iter_mut().zip(steps) {
                *place = step;
            }
            send(port, COMMAND, SIZE, &data, DELAY)?;
        }
        let entry = |attribute, value: u16| {
            let [low, high] = value.to_le_bytes();
            [self.key, attribute, low, high]
        };
        let entries = [
            entry(attribute::MODE, functions::MACRO),
            entry(attribute::MACRO_START, self.span.start),
            entry(attribute::MACRO_COUNT, self.span.count),
        ];
        write_table(port, PARAMETERS, 0, &entries)
    }
}

fn read_part(port: &mut dyn Port, start: u16, count: usize) -> Result<Vec<[u8; 4]>, Error> {
    let [low, high] = start.to_le_bytes();
    let mut request = [0; SIZE];
    request[1..PREFIX].copy_from_slice(&[low, high, count as u8]);
    let data = ask(port, COMMAND, SIZE, &request, |data| {
        data[1..PREFIX] == request[1..PREFIX]
    })?;
    Ok(data[PREFIX..].as_chunks().0[..count].to_vec())
}

fn read_events(port: &mut dyn Port, start: u16, count: usize) -> Result<Option<Vec<Event>>, Error> {
    let mut events = Vec::with_capacity(count);
    for first in (0..count).step_by(PART) {
        let steps = read_part(port, start + first as u16, PART.min(count - first))?;
        events.extend(steps.into_iter().map(decode));
    }
    Ok(events.into_iter().collect())
}

pub fn describe(settings: Settings, key: u8, events: &[Event]) -> Settings {
    script(key).describe(settings, events)
}

/// Klawisz z makrem musi coś robić, więc puste zastępuje zwykłe naciśnięcie.
pub fn reshape(key: u8, changed: u8, draft: Settings) -> Settings {
    script(key).reshape(changed, draft, press(key))
}
