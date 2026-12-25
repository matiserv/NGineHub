//! Pomiar siły: przy jakiej mocy kierownica rusza z miejsca.

use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result};
use lifengine_core::{ForceTest, command};
use lifengine_device::force::{Force, MAX_FORCE};
use lifengine_device::system;
use lifengine_device::wheel::Wheel;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows_core::{BOOL, HSTRING};

/// Obrót, po którym uznajemy, że siła ruszyła kierownicę.
const MOVED: f32 = 6.0;
/// Ile razy mierzymy każdą stronę. Tarcie zależy od miejsca, w którym stoi.
const REPEATS: usize = 3;

pub fn test() -> Result<()> {
    let wheel = Wheel::open()?;
    let library = system::force_library().context("Brakuje biblioteki siły Logitecha")?;
    println!(
        "G HUB: {}",
        if system::hub_running() {
            "działa"
        } else {
            "nie działa"
        }
    );
    println!("Puść kierownicę i trzymaj ręce z dala. Ctrl+C zatrzymuje siły.");
    sleep(Duration::from_secs(3));

    unsafe { SetConsoleCtrlHandler(Some(interrupted), true)? };
    // Kąty liczymy przy znanym zakresie.
    wheel.send(command::range(command::MAX_RANGE))?;

    let force = Force::open()?;
    match loaded(&library) {
        Some(path) => println!("Wczytana biblioteka: {path}"),
        None => println!("Uwaga: DirectInput nie wczytał biblioteki z rejestru."),
    }
    let result = run(&force, &wheel);
    drop(force);
    wheel.send(command::STOP_FORCES)?;
    result
}

fn run(force: &Force, wheel: &Wheel) -> Result<()> {
    for (name, sign) in [("w lewo", 1), ("w prawo", -1)].repeat(REPEATS) {
        match push(force, wheel, sign)? {
            Some((percent, moved)) => {
                println!("Siła stała {name}: ruszyła przy {percent}%, obrót {moved:+.1}°.");
            }
            None => println!("Siła stała {name}: brak ruchu do {MAX_FORCE}%."),
        }
        sleep(Duration::from_millis(700));
    }
    let go_on = || true;
    println!("Sprężyna przez 4 s. Spróbuj lekko skręcić, powinna wracać na środek.");
    force.play(ForceTest::Spring, 30, &go_on)?;
    println!("Tłumienie przez 4 s. Kierownica powinna stawiać opór przy szybkim ruchu.");
    force.play(ForceTest::Damper, 30, &go_on)?;
    println!("Wibracja przez 2 s.");
    force.play(ForceTest::Vibration, 20, &go_on)
}

/// Zwiększa siłę, aż kierownica się ruszy. Zwraca siłę i obrót.
fn push(force: &Force, wheel: &Wheel, sign: i32) -> Result<Option<(i32, f32)>> {
    let start = wheel.ask()?.angle(command::MAX_RANGE);
    let constant = force.constant()?;
    for percent in 1..=MAX_FORCE {
        constant.set(sign * percent)?;
        sleep(Duration::from_millis(60));
        let moved = wheel.ask()?.angle(command::MAX_RANGE) - start;
        if moved.abs() > MOVED {
            return Ok(Some((percent, moved)));
        }
    }
    Ok(None)
}

/// Przerwany program nie może zostawić kierownicy z włączoną siłą.
unsafe extern "system" fn interrupted(_: u32) -> BOOL {
    if let Ok(wheel) = Wheel::open() {
        let _ = wheel.send(command::STOP_FORCES);
    }
    std::process::exit(1);
}

/// Ścieżka biblioteki siły, jeśli jest już w naszym procesie.
fn loaded(library: &std::path::Path) -> Option<String> {
    let name = HSTRING::from(library.file_name()?);
    let mut path = [0u16; 512];
    let length = unsafe { GetModuleFileNameW(Some(GetModuleHandleW(&name).ok()?), &mut path) };
    Some(String::from_utf16_lossy(&path[..length as usize]))
}
