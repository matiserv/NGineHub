//! Sprawdza krzywe osi bez użycia siły. Zmiana zakresu przesuwa odczyt
//! nieruszanej kierownicy, więc przychodzi nowy raport.

use std::time::Duration;

use anyhow::{Context, Result};
use lifengine_core::command;
use lifengine_core::config::{Axis, LINEAR};
use lifengine_device::axes::Axes;
use lifengine_device::wheel::Wheel;

/// Zakres kierownicy w stopniach. Mały powiększa odczyt.
const RANGES: [u16; 6] = [40, 60, 100, 200, 400, 900];

pub fn show(check: bool) -> Result<()> {
    let wheel = Wheel::open()?;
    let axes = Axes::open(wheel.model.axes.context("Ten model nie ma krzywych")?)?;
    println!("Zakres w sterowniku: {}°", axes.range()?);
    println!("Połączone pedały: {}", axes.combined_pedals()?);
    if !check {
        return Ok(());
    }
    let result = [50, 100, 0]
        .into_iter()
        .try_for_each(|s| measure(&wheel, &axes, s));
    axes.set_curve(Axis::Wheel, LINEAR)?;
    wheel.send(command::range(900))?;
    println!("Przywrócono linię prostą i zakres 900°.");
    result
}

fn measure(wheel: &Wheel, axes: &Axes, sensitivity: u8) -> Result<()> {
    axes.set_curve(Axis::Wheel, sensitivity)?;
    print!("czułość {sensitivity}:");
    for range in RANGES {
        wheel.send(command::range(range))?;
        // Ostatni raport po zmianie to ten, który widzą gry.
        let mut game = None;
        while let Some(report) = wheel.read(Duration::from_millis(120))? {
            game = Some(report.wheel);
        }
        let raw = wheel.ask()?.wheel;
        let part = |value: u16| (f32::from(value) - 32768.0) / 327.68;
        match game {
            Some(game) => print!("  {:.1}→{:.1}%", part(raw), part(game)),
            None => print!("  {:.1}→brak", part(raw)),
        }
    }
    println!();
    Ok(())
}
