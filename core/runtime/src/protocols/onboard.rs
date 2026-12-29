//! Funkcje, które klawiatura trzyma we własnej pamięci: makra, Snap Tap, DKS,
//! Mod-Tap i Toggle. Tutaj jest strona panelu, wspólna dla wszystkich rodzin,
//! a bajty zna dopiero protokół klawiatury.

pub mod functions;
pub mod macros;
pub mod pairs;

use std::sync::OnceLock;

use crate::keys::KEYS;

/// Fn, którego nie wolno zabrać.
pub const FN: u8 = 0xf0;

/// Klawisze, których nie ma na wspólnym rysunku.
const UNDRAWN: [u8; 6] = [0x32, 0x46, 0x47, 0x48, 0x64, 0x65];

/// Klawisze, które można komuś przypisać, w kolejności z rysunku.
pub fn keys() -> &'static [u8] {
    static CODES: OnceLock<Vec<u8>> = OnceLock::new();
    CODES.get_or_init(|| {
        let drawn = KEYS.iter().map(|key| key.hid).filter(|&code| code != FN);
        drawn.chain(UNDRAWN).collect()
    })
}

pub fn is_key(code: u8) -> bool {
    keys().contains(&code)
}
