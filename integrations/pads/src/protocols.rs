//! Protokoły kontrolerów. Opisy, źródła i licencje: docs/review-pads.md.

pub mod eight_bit_do;
mod flydigi;
mod game_sir;
mod memory;
pub mod nintendo;
mod nova;
pub mod radio;
pub mod sony;
pub mod steam;
pub mod xinput;

use ngine_core::gamepad::{Button, Buttons};

/// Krzyżak jako jedna liczba: zero to góra, dalej co 45 stopni w prawo.
pub fn hat(value: u8) -> Buttons {
    const ARMS: [(Button, [u8; 3]); 4] = [
        (Button::Up, [7, 0, 1]),
        (Button::Right, [1, 2, 3]),
        (Button::Down, [3, 4, 5]),
        (Button::Left, [5, 6, 7]),
    ];
    ARMS.into_iter()
        .filter(|(_, places)| places.contains(&value))
        .map(|(button, _)| button)
        .collect()
}
