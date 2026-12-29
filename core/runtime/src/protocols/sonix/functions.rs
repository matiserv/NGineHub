//! DKS, Mod-Tap i Toggle. Rodzaj i dane siedzą w działaniu klawisza, a DKS
//! odsyła jeszcze do wspólnej tabeli z 64 wpisami po 16 bajtów: cztery
//! głębokości, cztery klawisze i to, w której chwili każdy z nich działa.

use super::Model;
use super::keymap::Action;
use crate::device::Error;
use crate::protocols::onboard::{
    functions::{DKS, Extra, Functions, MOD_TAP, NONE, STROKES, TOGGLE, moment},
    keys,
};

const RECORD: usize = 16;
/// Klawisze DKS stoją co drugi bajt.
const OUTPUTS: usize = 5;
/// Po jednym bajcie na chwilę: krótkie naciśnięcia w dolnych czterech bitach,
/// a trzymanie w górnych. Bit wskazuje klawisz.
const MOMENTS: usize = 12;
/// Tyle klawiszy z dodatkową funkcją dopuszcza konfigurator. Para to jedna.
const MOST: usize = 40;

/// Z tymi głębokościami konfigurator zaczyna nowy DKS: 1,6 i 3 mm.
const POINTS: [u8; STROKES] = [16, 30, 30, 16];

/// `None`, gdy model nie ma żadnej z tych funkcji.
pub fn page(model: &Model) -> Option<Functions> {
    model.key_functions.then(|| Functions {
        kinds: match model.magnetic {
            Some(_) => &[DKS, MOD_TAP, TOGGLE],
            None => &[MOD_TAP, TOGGLE],
        },
        keys: keys(),
        time: 40,
        has_toggle_delay: false,
        points: model.magnetic.map(|deepest| (POINTS, deepest)),
        hides_travel: false,
    })
}

/// Funkcja klawisza. `None` oznacza taką, której nie umiemy zmienić, na przykład
/// parę Snap Tap.
pub fn read(action: Action, table: Option<&[u8]>) -> Option<(u16, Extra)> {
    let mut extra = Extra::default();
    let function = match action.bytes() {
        [Action::DKS, index, ..] => {
            let record = table?.as_chunks::<RECORD>().0.get(usize::from(index))?;
            return Some((DKS, decode(record)?));
        }
        [Action::MOD_TAP, hold, tap, time] => {
            extra.outputs = [hold, tap, 0, 0];
            extra.time = time;
            MOD_TAP
        }
        [Action::TOGGLE, key, ..] => {
            extra.outputs[0] = key;
            TOGGLE
        }
        _ if action.is_function() => return None,
        _ => NONE,
    };
    Some((function, extra))
}

fn decode(record: &[u8; RECORD]) -> Option<Extra> {
    let mut extra = Extra::default();
    extra.points.copy_from_slice(&record[..STROKES]);
    for place in 0..STROKES {
        extra.outputs[place] = record[OUTPUTS + 2 * place];
        for (at, tap) in moment::TAPS.into_iter().enumerate() {
            let own = record[MOMENTS + at] >> place & 0x11;
            extra.moments[place] |= match (own, moment::HOLDS.get(at)) {
                (0, _) => 0,
                (0x01, _) => tap,
                (0x10, Some(hold)) => *hold,
                // Trzymanie po ostatniej chwili albo oba naraz.
                _ => return None,
            };
        }
    }
    Some(extra)
}

/// Nieznane bajty wpisu zostają takie, jakie były.
fn encode(extra: &Extra, record: &mut [u8; RECORD]) {
    record[..STROKES].copy_from_slice(&extra.points);
    record[MOMENTS..].fill(0);
    for place in 0..STROKES {
        record[OUTPUTS + 2 * place] = extra.outputs[place];
        for (at, tap) in moment::TAPS.into_iter().enumerate() {
            let own = extra.moments[place];
            let hold = moment::HOLDS.get(at);
            // Trzymanie zaczyna się od tego samego bitu co naciśnięcie.
            record[MOMENTS + at] |= if hold.is_some_and(|hold| own & hold == *hold) {
                0x10 << place
            } else if own & tap != 0 {
                1 << place
            } else {
                0
            };
        }
    }
}

/// Numer wpisu DKS, na który wskazuje działanie.
fn index(action: Action) -> Option<u8> {
    match action.bytes() {
        [Action::DKS, index, ..] => Some(index),
        _ => None,
    }
}

/// Działania klawisza z nową funkcją. Dla DKS wypełnia też wpis w tabeli.
/// `others` to działania wszystkich pozostałych klawiszy w obu warstwach.
pub fn write(
    old: Action,
    function: u16,
    extra: &Extra,
    others: &[Action],
    table: Option<&mut Vec<u8>>,
) -> Result<Action, Error> {
    let [first, second, ..] = extra.outputs;
    let is_taken = |wanted: u8| others.iter().any(|own| index(*own) == Some(wanted));
    let own = index(old).filter(|own| !is_taken(*own));
    let action = match function {
        MOD_TAP => [Action::MOD_TAP, first, second, extra.time],
        TOGGLE => [Action::TOGGLE, first, 0, 0],
        DKS => {
            let table = table.ok_or(Error::ChangedMeanwhile)?;
            let records = table.as_chunks_mut::<RECORD>().0;
            // Program producenta uważa wpis bez głębokości za wolny.
            let is_empty = |record: &[u8; RECORD]| record[..STROKES] == [0; STROKES];
            let mut free = (0..).zip(records.iter());
            let free = free.find(|(index, record)| is_empty(record) && !is_taken(*index));
            let place = own.or(free.map(|(index, _)| index)).ok_or(Error::NoRoom)?;
            let record = records
                .get_mut(usize::from(place))
                .ok_or(Error::ChangedMeanwhile)?;
            encode(extra, record);
            return Ok(Action::from_bytes([Action::DKS, place, 0, 0]));
        }
        NONE => Action::FACTORY.bytes(),
        _ => return Err(Error::ChangedMeanwhile),
    };
    // Wpis, z którego nikt już nie korzysta, zwalniamy tak jak konfigurator.
    if let (Some(place), Some(table)) = (own, table)
        && let Some(record) = table
            .as_chunks_mut::<RECORD>()
            .0
            .get_mut(usize::from(place))
    {
        record.fill(0);
    }
    Ok(Action::from_bytes(action))
}

/// Czy klawiszy z dodatkową funkcją przybyło ponad to, co dopuszcza konfigurator.
pub fn are_too_many(old: &[Action], new: &[Action]) -> bool {
    let halves = |all: &[Action]| -> usize {
        let used = all.iter().filter(|action| action.is_function());
        used.map(|action| if action.is_pair() { 1 } else { 2 })
            .sum()
    };
    halves(new) > MOST * 2 && halves(new) > halves(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_moment_survives_the_trip_through_the_table() {
        // Wszystkie układy z listy na stronie i przykład z konfiguratora:
        // klawisz trzymany przez cały ruch.
        for moments in [
            [0x7f, 0, 0, 0],
            [0x01, 0x04, 0x20, 0x80],
            [0x03, 0x1f, 0x1c, 0x7c],
            [0x60, 0x05, 0x81, 0x7f],
        ] {
            let extra = Extra {
                outputs: [4, 5, 6, 7],
                moments,
                points: POINTS,
                time: 0,
            };
            let mut record = [0; RECORD];
            encode(&extra, &mut record);
            assert_eq!(decode(&record), Some(extra));
        }
        let whole = Extra {
            outputs: [4, 0, 0, 0],
            moments: [0x7f, 0, 0, 0],
            points: POINTS,
            time: 0,
        };
        let mut record = [0; RECORD];
        encode(&whole, &mut record);
        let expected = [16, 30, 30, 16, 0, 4, 0, 0, 0, 0, 0, 0, 0x10, 0x10, 0x10, 0];
        assert_eq!(record, expected);
        record[15] = 0x10;
        assert_eq!(decode(&record), None);
    }
}
