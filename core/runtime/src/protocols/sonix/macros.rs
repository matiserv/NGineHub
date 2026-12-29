//! Makra w pamięci klawiatury. Na początku stoi sto adresów, a za nimi treść:
//! nagłówek {podwojona liczba kroków, 0, 0} i kroki {pauza, klawisz, kierunek}.
//! Sposób powtarzania trzyma nie makro, tylko klawisz, który je uruchamia.

use super::keymap::Action;
use super::link::{Keyboard, Port};
use crate::device::Error;
use crate::protocols::onboard::{
    is_key,
    macros::{Bank, Event, Repeat},
};

/// Adresy stu makr, każdy w czterech bajtach. Zero oznacza puste miejsce.
const TABLE: usize = 400;
/// Tyle treści wszystkich makr dopuszcza konfigurator.
const ROOM: usize = 512;
#[cfg(test)]
pub const SIZE: usize = TABLE + ROOM;
const HEADER: usize = 4;
const PRESS: u8 = 0xb0;
const RELEASE: u8 = 0x30;

/// Sto miejsc to za dużo na jedną listę, a treści i tak starcza na kilka makr.
/// Konfigurator nie zapisuje pauz krótszych niż 5 ms.
pub const BANK: Bank = Bank {
    count: 10,
    most: 64,
    times: 1..=255,
    shortest: 10,
    has_toggle: true,
    has_hold: false,
};

mod mode {
    pub const ONCE: u8 = 0;
    pub const TIMES: u8 = 1;
    pub const TOGGLE: u8 = 2;
}

/// Zajęte miejsca: numer od 0 i bajty razem z nagłówkiem. Makra, których nie
/// rozumiemy, wracają do klawiatury bez zmian.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Macros(Vec<(u8, Vec<u8>)>);

impl Macros {
    pub fn read<P: Port>(keyboard: &mut Keyboard<P>) -> Result<Self, Error> {
        let table = keyboard.read_macros(0, TABLE)?;
        let mut macros = Self::default();
        for (number, address) in (0..).zip(table.as_chunks().0) {
            let start = match u32::from_le_bytes(*address) {
                0 | u32::MAX => continue,
                start => start as usize,
            };
            if !(TABLE..=TABLE + ROOM - HEADER).contains(&start) {
                return Err(Error::UnexpectedReply);
            }
            let mut body = keyboard.read_macros(start, HEADER)?;
            let steps = usize::from(u16::from_le_bytes([body[0], body[1]])) * 2;
            if start + HEADER + steps > TABLE + ROOM {
                return Err(Error::UnexpectedReply);
            }
            if steps > 0 {
                body.extend(keyboard.read_macros(start + HEADER, steps)?);
            }
            macros.0.push((number, body));
        }
        match macros.size() <= ROOM {
            true => Ok(macros),
            false => Err(Error::UnexpectedReply),
        }
    }

    fn size(&self) -> usize {
        self.0.iter().map(|(_, body)| body.len()).sum()
    }

    /// Adresy i treść idą jako jedna całość, więc koniec oznacza dopiero
    /// ostatni pakiet treści.
    pub fn write<P: Port>(&self, keyboard: &mut Keyboard<P>) -> Result<(), Error> {
        let mut table = vec![0; TABLE];
        let mut bodies = Vec::new();
        for (number, body) in &self.0 {
            let start = (TABLE + bodies.len()) as u32;
            let at = usize::from(*number) * 4;
            table[at..at + 4].copy_from_slice(&start.to_le_bytes());
            bodies.extend(body);
        }
        keyboard.write_macros(0, &table, bodies.is_empty())?;
        if bodies.is_empty() {
            return Ok(());
        }
        keyboard.write_macros(TABLE, &bodies, true)
    }

    /// Kroki makra liczonego od 1. `None`, gdy ma kroki, których nie znamy, np.
    /// przyciski myszy.
    pub fn events(&self, number: u8) -> Option<Vec<Event>> {
        let Some((_, body)) = self.0.iter().find(|(own, _)| own + 1 == number) else {
            return Some(Vec::new());
        };
        let steps = body[HEADER..].as_chunks::<4>().0;
        let events = steps.iter().map(|&[low, high, code, direction]| {
            let known = is_key(code) && matches!(direction, PRESS | RELEASE);
            known.then_some(Event {
                code,
                is_press: direction == PRESS,
                pause: u16::from_le_bytes([low, high]),
            })
        });
        let events: Vec<_> = events.collect::<Option<_>>()?;
        (events.len() <= BANK.most).then_some(events)
    }

    pub fn set(&mut self, number: u8, events: &[Event]) -> Result<(), Error> {
        self.0.retain(|(own, _)| own + 1 != number);
        if events.is_empty() {
            return Ok(());
        }
        let mut body = vec![0; HEADER];
        body[..2].copy_from_slice(&(events.len() as u16 * 2).to_le_bytes());
        for event in events {
            let direction = if event.is_press { PRESS } else { RELEASE };
            body.extend(event.pause.to_le_bytes());
            body.extend([event.code, direction]);
        }
        self.0.push((number - 1, body));
        self.0.sort_by_key(|(number, _)| *number);
        match self.size() <= ROOM {
            true => Ok(()),
            false => Err(Error::NoRoom),
        }
    }
}

/// Numer makra, które uruchamia klawisz, liczony od 1.
pub fn number(action: Action) -> Option<u8> {
    match action.bytes() {
        [Action::MACRO, number, ..] if number < BANK.count => Some(number + 1),
        _ => None,
    }
}

/// Na liście działań makro jest jedno, bez względu na sposób grania.
pub fn plain(action: Action) -> Action {
    match (number(action), repeat(action)) {
        (Some(number), Some(_)) => self::action(number, Repeat::Once),
        _ => action,
    }
}

fn repeat(action: Action) -> Option<Repeat> {
    match action.bytes() {
        [_, _, mode::ONCE, _] | [_, _, mode::TIMES, 0 | 1] => Some(Repeat::Once),
        [_, _, mode::TIMES, times] => Some(Repeat::Times(times.into())),
        [_, _, mode::TOGGLE, _] => Some(Repeat::Toggle),
        _ => None,
    }
}

/// Działanie klawisza, który gra makro w podany sposób.
pub fn action(number: u8, repeat: Repeat) -> Action {
    let (mode, times) = match repeat {
        Repeat::Times(times) => (mode::TIMES, times as u8),
        Repeat::Toggle => (mode::TOGGLE, 0),
        Repeat::Once | Repeat::Held => (mode::ONCE, 0),
    };
    Action::from_bytes([Action::MACRO, number - 1, mode, times])
}

/// Wspólny sposób grania wszystkich klawiszy tego makra. `None`, gdy nikt go
/// nie ma albo klawisze różnią się między sobą.
pub fn shared_repeat(actions: impl Iterator<Item = Action>, wanted: u8) -> Option<Repeat> {
    let mut repeats = actions
        .filter(|own| number(*own) == Some(wanted))
        .map(repeat);
    let first = repeats.next()??;
    repeats.all(|other| other == Some(first)).then_some(first)
}
