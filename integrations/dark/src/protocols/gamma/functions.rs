//! Dodatkowe działanie klawisza: DKS, Mod-Tap, Toggle i END. Rodzaj siedzi
//! w dolnych bitach trybu, a dane w osobnych wpisach klawisza. Każdy rodzaj ma
//! własne polecenie zapisu, a czyta się je tą samą tabelą co resztę.
//!
//! MPT zostaje bez zmian, bo klawiatura nie podaje jego głębokości.

use ngine_core::device::{Error, Setting, Settings};
pub use ngine_core::protocols::onboard::functions::{
    DKS, END, Extra, Functions, MACRO, MOD_TAP, NONE, TOGGLE,
};

use super::{KEYS, WRITE, WRITE_DELAY, attribute, mode, read_numbers, send};
use crate::protocols::{onboard::functions::STROKES, port::Port};

const WRITE_MOD_TAP: u8 = 0x24;
const WRITE_TOGGLE: u8 = 0x25;
const WRITE_DKS: u8 = 0x26;
const WRITE_END: u8 = 0x28;
/// Konfigurator zawsze kończy zapis DKS tymi bajtami. Czytane razem dają 1400,
/// czyli zapewne 1,4 mm, ale nie ma ich jak odczytać z klawiatury.
const DKS_TAIL: [u8; 2] = [0x78, 0x05];

/// Strona funkcji. Makro da się wybrać dopiero, gdy klawiatura je oddaje.
pub fn page(has_macros: bool) -> Functions {
    Functions {
        kinds: match has_macros {
            true => &[DKS, MOD_TAP, TOGGLE, END, MACRO],
            false => &[DKS, MOD_TAP, TOGGLE, END],
        },
        keys: &KEYS,
        time: 20,
        has_toggle_delay: true,
        points: None,
        hides_travel: true,
    }
}

/// Czy panel umie zmieniać tę funkcję. Pozostałe tylko nazywa.
pub fn is_known(function: u16) -> bool {
    matches!(function, DKS | MOD_TAP | TOGGLE | END)
}

/// Dane funkcji w kolejności `KEYS`. Pyta tylko o wpisy, których ktoś używa.
pub fn read(port: &mut dyn Port, modes: &[u16]) -> Result<Vec<Extra>, Error> {
    let has = |wanted: &[u16]| {
        let mut used = modes.iter().map(|mode| mode & mode::FUNCTION);
        used.any(|function| wanted.contains(&function))
    };
    let mut extras = vec![Extra::default(); modes.len()];
    let mut fill = |attribute, put: fn(&mut Extra, usize, u8), place| -> Result<(), Error> {
        let numbers = read_numbers(port, attribute)?;
        for ((extra, number), mode) in extras.iter_mut().zip(numbers).zip(modes) {
            if is_known(mode & mode::FUNCTION) {
                put(extra, place, number as u8);
            }
        }
        Ok(())
    };
    for place in 0..STROKES as u8 {
        let is_used = match place {
            0 => has(&[DKS, MOD_TAP, TOGGLE, END]),
            1 => has(&[DKS, MOD_TAP]),
            _ => has(&[DKS]),
        };
        if is_used {
            let put = |extra: &mut Extra, place: usize, code| extra.outputs[place] = code;
            fill(attribute::OUTPUTS + place, put, place.into())?;
        }
        if has(&[DKS]) {
            let put = |extra: &mut Extra, place: usize, moment| extra.moments[place] = moment;
            fill(attribute::MOMENTS + place, put, place.into())?;
        }
    }
    if has(&[MOD_TAP, TOGGLE]) {
        fill(attribute::TIME, |extra, _, time| extra.time = time, 0)?;
    }
    Ok(extras)
}

/// Zapisuje funkcję w całości, jednym poleceniem dla jednego klawisza.
pub fn write(
    port: &mut dyn Port,
    key: u8,
    function: u16,
    stored: Option<&Extra>,
    changed: &[Setting],
    after: &Settings,
) -> Result<(), Error> {
    let mut extra = page(false).fresh(key, function);
    match stored {
        Some(stored) => {
            extra = *stored;
            extra.take(key, after, |setting| changed.contains(&setting));
        }
        None => extra.take(key, after, |_| true),
    }
    let mut data = vec![WRITE, key];
    let command = match function {
        DKS => {
            data.extend(extra.outputs);
            data.extend(extra.moments);
            data.extend(DKS_TAIL);
            WRITE_DKS
        }
        MOD_TAP => {
            data.extend([extra.outputs[0], extra.outputs[1], extra.time]);
            WRITE_MOD_TAP
        }
        TOGGLE => {
            data.extend([extra.outputs[0], extra.time]);
            WRITE_TOGGLE
        }
        END => {
            data.push(extra.outputs[0]);
            WRITE_END
        }
        _ => return Err(Error::UnexpectedReply),
    };
    send(port, command, data.len(), &data, WRITE_DELAY)
}
