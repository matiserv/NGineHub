//! Dlaczego lampa nie świeci. Łączy się z nią wątek w tle, a powód pokazuje
//! strona.

use std::{collections::BTreeMap, io, sync::Mutex};

use ngine_core::{device::Error, t};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Silent,
    /// Klucz przestał działać, np. po aktualizacji mostka.
    Pair,
    /// Strefę usunięto w aplikacji Hue.
    Gone,
    /// Światłami steruje inny program.
    Busy,
}

impl Trouble {
    pub fn of_bridge(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::Pair,
            io::ErrorKind::NotFound => Self::Gone,
            io::ErrorKind::ResourceBusy => Self::Busy,
            _ => Self::Silent,
        }
    }

    pub fn of_lamp(error: Error) -> Self {
        match error {
            Error::NotPaired => Self::Pair,
            _ => Self::Silent,
        }
    }

    /// Do opisu pod nazwą lampy.
    pub fn short(self) -> &'static str {
        match self {
            Self::Silent => t!("network.trouble.silent"),
            Self::Pair => t!("network.trouble.pair"),
            Self::Gone => t!("network.trouble.gone"),
            Self::Busy => t!("network.trouble.busy"),
        }
    }

    /// Co zrobić.
    pub fn advice(self) -> &'static str {
        match self {
            Self::Silent => t!("network.trouble.silent_advice"),
            Self::Pair => t!("network.trouble.pair_advice"),
            Self::Gone => t!("network.trouble.gone_advice"),
            Self::Busy => t!("network.trouble.busy_advice"),
        }
    }
}

pub type Troubles = BTreeMap<String, Trouble>;

static ALL: Mutex<Troubles> = Mutex::new(Troubles::new());

/// Wynik ostatniej próby. `None` oznacza udaną.
pub fn set(id: &str, trouble: Option<Trouble>) {
    let mut all = ALL.lock().unwrap();
    match trouble {
        Some(trouble) => all.insert(id.to_owned(), trouble),
        None => all.remove(id),
    };
}

pub fn get(id: &str) -> Option<Trouble> {
    ALL.lock().unwrap().get(id).copied()
}

pub fn all() -> Troubles {
    ALL.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_from_the_bridge_has_its_own_name() {
        let of = |kind: io::ErrorKind| Trouble::of_bridge(&kind.into());
        assert_eq!(of(io::ErrorKind::PermissionDenied), Trouble::Pair);
        assert_eq!(of(io::ErrorKind::NotFound), Trouble::Gone);
        assert_eq!(of(io::ErrorKind::ResourceBusy), Trouble::Busy);
        assert_eq!(of(io::ErrorKind::TimedOut), Trouble::Silent);
    }

    #[test]
    fn a_successful_connection_clears_the_reason() {
        set("test:a", Some(Trouble::Busy));
        assert_eq!(get("test:a"), Some(Trouble::Busy));
        set("test:a", None);
        assert_eq!(get("test:a"), None);
    }
}
