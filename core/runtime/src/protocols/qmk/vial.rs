//! Klawisze klawiatury Vial. Miejsca bierzemy z opisu, który nosi ona w sobie.

use crate::device::{Error, Settings};

use super::{
    Port,
    actions::Codes,
    definition::{Definition, Place},
    keymap::{self, Vial},
    names,
    remap::{self, Remap},
};

const BASE_LAYER: u8 = 0;

/// Miejsca klawiszy i ich kody HID, stałe od pierwszego odczytu. Dzięki temu
/// klawisz nie zmienia nazwy razem z działaniem.
#[derive(Debug)]
pub struct Keys {
    remap: Remap,
    pub places: Vec<(Place, u8)>,
}

impl Keys {
    /// Uszkodzony opis odbiera tylko zmianę klawiszy, a nie całą klawiaturę.
    pub fn find(port: &mut dyn Port, vial: Vial, options: u32) -> Result<Option<Self>, Error> {
        let packed = match keymap::definition(port, vial) {
            Err(Error::UnexpectedReply) => return Ok(None),
            packed => packed?,
        };
        let Some(Definition { matrix, places }) = Definition::unpack(&packed, options) else {
            return Ok(None);
        };
        let layers = keymap::layer_count(port)?;
        let base = keymap::read_layer(port, matrix, BASE_LAYER)?;
        let codes: Vec<_> = places
            .iter()
            .map(|place| base[Remap::index(matrix, place.row, place.column)])
            .collect();
        let names = names::assign(&places, &codes);
        let places: Vec<_> = places
            .into_iter()
            .zip(names)
            .filter_map(|(place, name)| Some((place, name?)))
            .collect();
        Ok(Some(Self {
            remap: Remap {
                matrix,
                layers,
                codes: Codes::new(vial.protocol),
                places: places
                    .iter()
                    .map(|(place, name)| remap::Place {
                        row: place.row,
                        column: place.column,
                        name: *name,
                    })
                    .collect(),
                fn_key: None,
            },
            places,
        }))
    }

    pub fn read(&self, port: &mut dyn Port, settings: Settings) -> Result<Settings, Error> {
        self.remap.read(port, settings)
    }

    pub fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        self.remap.write(port, before, after)
    }
}
