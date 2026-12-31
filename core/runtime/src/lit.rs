//! Urządzenia, które po rozmowie okazały się mieć diody. Skan rozmów nie
//! prowadzi, więc bez tej pamięci klawiatura znikałaby ze wspólnego RGB po
//! każdym uruchomieniu programu i po przejściu z kabla na odbiornik.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{pairs, trace};

/// Najdawniej poznane wypadają z pamięci.
const MOST: usize = 64;

/// Urządzenie ze skanu.
#[derive(Clone, Copy, Debug)]
pub struct Unit<'a> {
    pub id: &'a str,
    /// Nazwa wspólna dla kabla i odbiornika. `None`, gdy nie wskazuje modelu.
    pub model: Option<&'a str>,
    /// `None` do pierwszej rozmowy.
    pub has_lights: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    id: String,
    model: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Lit {
    devices: Vec<Entry>,
}

impl Entry {
    fn fits(&self, unit: &Unit) -> bool {
        self.id == unit.id || (unit.model.is_some() && self.model.as_deref() == unit.model)
    }
}

impl Lit {
    fn settle(&mut self, units: &[Unit]) -> Vec<bool> {
        for unit in units {
            match unit.has_lights {
                Some(true) => {
                    let entry = Entry {
                        id: unit.id.to_owned(),
                        model: unit.model.map(str::to_owned),
                    };
                    if !self.devices.contains(&entry) {
                        self.devices.retain(|other| other.id != entry.id);
                        self.devices.push(entry);
                    }
                }
                Some(false) => self.devices.retain(|entry| !entry.fits(unit)),
                None => {}
            }
        }
        let extra = self.devices.len().saturating_sub(MOST);
        self.devices.drain(..extra);
        let is_lit = |unit: &Unit| {
            let is_known = || self.devices.iter().any(|entry| entry.fits(unit));
            unit.has_lights.unwrap_or_else(is_known)
        };
        units.iter().map(is_lit).collect()
    }
}

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("lit.json"))
}

/// Które urządzenia mają diody, w kolejności podania. Zapamiętuje te, z którymi
/// ktoś już rozmawiał. Sam z urządzeniami nie rozmawia.
pub fn settle(units: &[Unit]) -> Vec<bool> {
    if units.is_empty() {
        return Vec::new();
    }
    let settled = file().and_then(|path| pairs::update(&path, |lit: &mut Lit| lit.settle(units)));
    settled.unwrap_or_else(|error| {
        trace::error("lit", format_args!("not saved: {error}"));
        let known = units.iter().map(|unit| unit.has_lights == Some(true));
        known.collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit<'a>(id: &'a str, model: &'a str, has_lights: Option<bool>) -> Unit<'a> {
        Unit {
            id,
            model: Some(model),
            has_lights,
        }
    }

    #[test]
    fn lights_seen_once_are_remembered_for_the_cable_and_the_receiver() {
        let mut lit = Lit::default();
        assert_eq!(lit.settle(&[unit("cable", "Q6", None)]), [false]);
        assert_eq!(lit.settle(&[unit("cable", "Q6", Some(true))]), [true]);
        let after_restart = [
            unit("cable", "Q6", None),
            unit("radio", "Q6", None),
            unit("other", "Q1", None),
        ];
        assert_eq!(lit.settle(&after_restart), [true, true, false]);
        // Odbiornik bez zapamiętanej pary przedstawia się własną nazwą.
        assert_eq!(lit.settle(&[unit("radio", "Q6", Some(true))]), [true]);
        assert_eq!(lit.settle(&[unit("radio", "Ultra-Link", None)]), [true]);
    }

    #[test]
    fn a_name_without_a_model_does_not_vouch_for_other_devices() {
        let nameless = |id, has_lights| Unit {
            id,
            model: None,
            has_lights,
        };
        let mut lit = Lit::default();
        lit.settle(&[nameless("a", Some(true))]);
        assert_eq!(
            lit.settle(&[nameless("a", None), nameless("b", None)]),
            [true, false]
        );
    }

    #[test]
    fn a_later_talk_can_take_the_lights_back() {
        let mut lit = Lit::default();
        lit.settle(&[unit("cable", "Q6", Some(true))]);
        assert_eq!(lit.settle(&[unit("radio", "Q6", Some(false))]), [false]);
        assert_eq!(lit.settle(&[unit("cable", "Q6", None)]), [false]);
    }

    #[test]
    fn only_the_latest_devices_are_kept() {
        let mut lit = Lit::default();
        let ids: Vec<_> = (0..=MOST).map(|n| n.to_string()).collect();
        for id in &ids {
            lit.settle(&[unit(id, id, Some(true))]);
        }
        assert_eq!(lit.devices.len(), MOST);
        assert_eq!(lit.settle(&[unit("0", "0", None)]), [false]);
    }

    #[test]
    fn the_memory_survives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lit.json");
        let ask = |has_lights| {
            let units = [unit("cable", "Q6", has_lights)];
            pairs::update(&path, |lit: &mut Lit| lit.settle(&units)).unwrap()
        };
        assert_eq!(ask(Some(true)), [true]);
        assert_eq!(ask(None), [true]);
    }
}
