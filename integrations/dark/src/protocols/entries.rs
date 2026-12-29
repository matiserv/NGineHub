//! Tabele, w których każdy klawisz zajmuje cztery bajty: działanie albo
//! {numer, R, G, B}. Nieznane działanie wraca do klawiatury bez zmian.

use std::sync::Arc;

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Setting, Settings, key_name},
    protocols::onboard,
};

const ENTRY: usize = 4;

pub use onboard::FN;

pub type Action = [u8; ENTRY];

fn place(slot: usize) -> std::ops::Range<usize> {
    slot * ENTRY..(slot + 1) * ENTRY
}

pub fn action(table: &[u8], slot: usize) -> u32 {
    u32::from_be_bytes(table[place(slot)].try_into().unwrap())
}

pub fn set_action(table: &mut [u8], slot: usize, action: Action) {
    table[place(slot)].copy_from_slice(&action);
}

pub fn choices(special: &[(Action, &'static str)], key: fn(u8) -> Action) -> Arc<[Choice]> {
    let keys = onboard::keys()
        .iter()
        .map(|&code| (key(code), key_name(code)));
    special
        .iter()
        .copied()
        .chain(keys)
        .map(|(action, label)| Choice {
            value: u32::from_be_bytes(action),
            label,
        })
        .collect()
}

/// Przenosi wybrane działanie do tabeli odczytanej przed chwilą. Klawisz mógł
/// w tym czasie zmienić program producenta.
pub fn assign(
    table: &mut [u8],
    slot: usize,
    setting: Setting,
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    if before.number(setting) != Some(action(table, slot)) {
        return Err(Error::ChangedMeanwhile);
    }
    let wanted = after.number(setting).ok_or(Error::UnexpectedReply)?;
    set_action(table, slot, wanted.to_be_bytes());
    Ok(())
}

/// Puste miejsce ma same zera, a zajęte zaczyna się od własnego numeru.
pub fn has_valid_colours(table: &[u8], mut slots: impl Iterator<Item = usize>) -> bool {
    slots.all(|slot| {
        table
            .get(place(slot))
            .is_some_and(|entry| entry == [0; ENTRY] || usize::from(entry[0]) == slot)
    })
}

pub fn colour(table: &[u8], slot: usize) -> Input {
    let entry = &table[place(slot)];
    Input::Colour(Rgb(entry[1], entry[2], entry[3]))
}

pub fn set_colour(table: &mut [u8], slot: usize, Rgb(red, green, blue): Rgb) {
    table[place(slot)].copy_from_slice(&[slot as u8, red, green, blue]);
}

/// Kolory klawiszy zmienione na stronie.
pub fn changed_colours(changed: &[Setting], after: &Settings) -> Vec<(u8, Rgb)> {
    changed
        .iter()
        .filter_map(|&setting| match setting {
            Setting::KeyColour(code) => Some((code, after.colour(setting)?)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_action_is_named_once_and_fn_is_never_offered() {
        let list = choices(&[([5, 3, 0, 0], "off")], |code| [2, 0, code, 0]);
        let values: HashSet<_> = list.iter().map(|choice| choice.value).collect();
        assert_eq!(values.len(), list.len());
        assert!(list.iter().all(|choice| choice.label != "?"));
        assert!(!values.contains(&u32::from_be_bytes([2, 0, FN, 0])));
    }

    #[test]
    fn a_table_of_another_layout_is_not_taken_for_colours() {
        let mut table = [0; 16];
        set_colour(&mut table, 2, Rgb(1, 2, 3));
        assert!(has_valid_colours(&table, 0..4));
        assert!(!has_valid_colours(&table, 0..5));
        table[4] = 9;
        assert!(!has_valid_colours(&table, 0..4));
    }
}
