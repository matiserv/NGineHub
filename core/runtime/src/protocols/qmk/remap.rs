//! Zmiana klawiszy o znanym miejscu w matrycy: warstwa podstawowa i ta, którą
//! włącza Fn. Klawisz zapisuje się pojedynczo i od razu na stałe.

use crate::device::{Error, Input, Setting, Settings};

use super::{Port, actions::Codes, keymap};

const BASE_LAYER: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub row: u8,
    pub column: u8,
    /// Kod HID, którym klawisz nazywa się w panelu.
    pub name: u8,
}

#[derive(Clone, Debug)]
pub struct Remap {
    pub matrix: (u8, u8),
    pub layers: u8,
    pub codes: Codes,
    pub places: Vec<Place>,
    /// Miejsce klawisza Fn, którego nie ma wśród `places`. Bez niego warstwę
    /// wskazuje pierwszy klawisz, który do jakiejś prowadzi.
    pub fn_key: Option<(u8, u8)>,
}

impl Remap {
    /// Miejsce klawisza na liście kodów warstwy.
    pub fn index((_, columns): (u8, u8), row: u8, column: u8) -> usize {
        usize::from(row) * usize::from(columns) + usize::from(column)
    }

    fn fn_layer(&self, base: &[u16]) -> Option<u8> {
        let leads_to = |row, column| {
            let layer = self
                .codes
                .target(base[Self::index(self.matrix, row, column)])?;
            (1..self.layers).contains(&layer).then_some(layer)
        };
        match self.fn_key {
            Some((row, column)) => leads_to(row, column),
            None => self
                .places
                .iter()
                .find_map(|place| leads_to(place.row, place.column)),
        }
    }

    pub fn read(&self, port: &mut dyn Port, settings: Settings) -> Result<Settings, Error> {
        let options = self.codes.choices(self.layers);
        let with_layer = |settings, codes: &[u16], setting: fn(u8) -> Setting| {
            self.places
                .iter()
                .fold(settings, |settings: Settings, place| {
                    let code = codes[Self::index(self.matrix, place.row, place.column)];
                    settings.with(setting(place.name), Input::choice(code.into(), &options))
                })
        };
        let base = keymap::read_layer(port, self.matrix, BASE_LAYER)?;
        let settings = with_layer(settings, &base, Setting::Key);
        let Some(layer) = self.fn_layer(&base) else {
            return Ok(settings);
        };
        let codes = keymap::read_layer(port, self.matrix, layer)?;
        Ok(with_layer(settings, &codes, Setting::FnKey))
    }

    pub fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let base = keymap::read_layer(port, self.matrix, BASE_LAYER)?;
        let fn_layer = self.fn_layer(&base);
        let mut changes = Vec::new();
        for setting in after.changed_from(before) {
            let (name, layer) = match setting {
                Setting::Key(name) => (name, BASE_LAYER),
                Setting::FnKey(name) => (name, fn_layer.ok_or(Error::ChangedMeanwhile)?),
                _ => continue,
            };
            let place = self.places.iter().find(|place| place.name == name);
            let &Place { row, column, .. } = place.ok_or(Error::ChangedMeanwhile)?;
            let code = after.number(setting).and_then(|n| u16::try_from(n).ok());
            let current = keymap::read_key(port, layer, row, column)?;
            // Klawisz mógł w tym czasie zmienić Vial albo VIA.
            if before.number(setting) != Some(current.into()) {
                return Err(Error::ChangedMeanwhile);
            }
            changes.push(((layer, row, column), code.ok_or(Error::Unavailable)?));
        }
        for (place, code) in changes {
            keymap::write_key(port, place, code)?;
        }
        Ok(())
    }
}
