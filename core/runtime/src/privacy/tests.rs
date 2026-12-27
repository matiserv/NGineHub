//! Zasady tabeli, bufor zgody i podłożone dane prywatne w imporcie nagrań.
//! Dziennik i plik awarii mają te same rozmowy w `trace/tests/leaks.rs`,
//! przechwytywanie na żywo w `usb_capture/tests.rs`, a gotowy raport w `ngine-ui`.

use super::*;

pub(crate) mod corpus;
mod crafted;
mod gate;
pub(crate) mod import;
mod rules;
mod table;
mod typing;
