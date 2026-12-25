//! Dwa efekty wewnątrz silnika dźwięku Windows: korektor Gry i Czatu oraz
//! czysty głos w mikrofonie.
//!
//! Korektor: Windows tworzy osobny egzemplarz efektu dla każdego strumienia, zanim je
//! zmiesza, i woła go w tym samym cyklu. Dźwięk nie przechodzi więc przez
//! żaden dodatkowy bufor. Który strumień jest czyj, podpowiada silnik.

mod access;
pub mod apo;
mod chain;
pub mod share;
pub mod voice;

pub use apo::Role;
pub use share::{Route, Shape, Share};
