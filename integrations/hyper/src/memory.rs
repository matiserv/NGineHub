//! Pamięć urządzeń. Każdy moduł opisuje jeden udokumentowany sposób zapisu.
//!
//! Zapis do pamięci flash idzie wyłącznie stąd, po kliknięciu w panelu.
//! Podgląd na żywo nigdy tu nie trafia.

mod alloy_fps;
mod control_box;
mod dock;
mod equaliser;
mod levels;
mod light;
mod microphone;
mod mkw100;
mod origins;
mod radio;
mod universal;

use std::collections::BTreeMap;
use std::fmt::Debug;

use ngine_core::config::Rgb;
use ngine_core::device::{Error, Setting, Settings, Value};

use crate::wire::{Port, Wire};

pub use alloy_fps::ALLOY_FPS;
pub use control_box::CLOUD_ALPHA_S;
pub use dock::CLOUD_ALPHA_2;
pub use equaliser::CLOUD_III_S;
pub use microphone::{DUOCAST, QUADCAST_2_S, QUADCAST_S};
pub use mkw100::MKW100;
pub use origins::ALLOY_ORIGINS;
pub use radio::{DART, HASTE_WIRELESS};
pub use universal::{HASTE_2_WIRELESS, SAGA_PRO};

pub trait Memory: Sync + Debug {
    fn port(&self) -> Port {
        Port::Control
    }

    /// Fałsz, gdy źródło nie potwierdza, że zapis przetrwa odłączenie.
    fn survives_unplugging(&self) -> bool {
        true
    }

    /// Dokłada do `shown` to, co przechowuje urządzenie.
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error>;

    /// Zapisuje zmiany i czeka na potwierdzenia, jeśli protokół je zna.
    /// Zwraca wartości, których urządzenie później nie poda.
    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error>;

    /// Przełącza profil w urządzeniu, liczony od 1.
    fn select_profile(&self, _wire: &mut dyn Wire, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// Ostatnio zapisane wartości, których urządzenie nie podaje.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes(BTreeMap<String, u32>);

impl Notes {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn keep(&mut self, setting: Setting, value: Value) {
        let number = match value {
            Value::Number(number) => number,
            Value::Toggle(on) => on.into(),
            Value::Colour(Rgb(r, g, b)) => u32::from_be_bytes([0, r, g, b]),
        };
        self.0.insert(name(setting), number);
    }

    pub fn number(&self, setting: Setting) -> Option<u32> {
        self.0.get(&name(setting)).copied()
    }

    pub fn colour(&self, setting: Setting) -> Option<Rgb> {
        let [_, r, g, b] = self.number(setting)?.to_be_bytes();
        Some(Rgb(r, g, b))
    }

    /// Wartości należące do jednego z profili w urządzeniu.
    pub fn of_profile(&self, number: u8) -> Self {
        let prefix = profile_prefix(number);
        let own = self.0.iter().filter_map(|(name, value)| {
            let name = name.strip_prefix(&prefix)?;
            Some((name.to_owned(), *value))
        });
        Self(own.collect())
    }

    pub fn into_profile(self, number: u8) -> Self {
        let prefix = profile_prefix(number);
        let moved = self.0.into_iter();
        Self(
            moved
                .map(|(name, value)| (format!("{prefix}{name}"), value))
                .collect(),
        )
    }

    pub fn merge(&mut self, newer: Self) {
        self.0.extend(newer.0);
    }

    /// Wpisy pliku INI, bez założeń o znaczeniu nazw.
    pub fn entries(&self) -> impl Iterator<Item = (&str, u32)> {
        self.0.iter().map(|(name, value)| (name.as_str(), *value))
    }

    pub fn load(&mut self, name: &str, value: u32) {
        self.0.insert(name.to_owned(), value);
    }
}

fn profile_prefix(number: u8) -> String {
    format!("profile{number}.")
}

/// Nazwa w pliku pochodzi ze wspólnego modelu, na przykład `Colour(1)`.
fn name(setting: Setting) -> String {
    format!("{setting:?}")
}
