//! Próba filtra Logitech, który ukrywa przyciski przed grami.

use anyhow::{Result, ensure};
use lifengine_core::report::BUTTONS;
use lifengine_device::filter::Filter;
use lifengine_device::wheel::Wheel;

/// Przycisk do próby zapisu: PS, którego gry na PC nie używają.
const TESTED: u8 = 24;

pub fn show(write: bool) -> Result<()> {
    let filter = Filter::open()?;
    for (n, name) in BUTTONS.iter().enumerate() {
        if filter.is_hidden(n as u8)? {
            println!("Ukryty: {name}");
        }
    }
    println!("Filtr odpowiada.");
    if write {
        filter.hide(TESTED, true)?;
        let hidden = filter.is_hidden(TESTED);
        filter.hide(TESTED, false)?;
        ensure!(hidden?, "Przycisk nie został oznaczony jako ukryty");
        ensure!(
            !filter.is_hidden(TESTED)?,
            "Przycisk został ukryty na stałe"
        );
        println!("Ukrywanie i przywracanie działa.");
    }
    println!("Położenie teraz: {:?}", Wheel::open()?.ask()?);
    Ok(())
}
