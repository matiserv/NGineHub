//! Próba kierownicy G29 w konsoli, przed budową właściwego programu.

mod axes;
mod features;
mod filter;
mod force;

use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use lifengine_core::command;
use lifengine_core::report::{DIRECTIONS, Report};
use lifengine_device::wheel::{self, Wheel};
use lifengine_device::{ps4, system};

const HELP: &str = "\
Użycie: logingine-probe <polecenie>

  stan               co widać w systemie; niczego nie zmienia
  podglad [sekundy]  osie i przyciski na żywo (domyślnie 20 s)
  zakres <40-900>    pełny obrót w stopniach
  diody              przejście po wszystkich diodach
  sprezyna <0-100>   sprężyna centrująca, 0 wyłącza
  sila               siła przez DirectInput, tak jak w grze; kierownica się rusza
  natywny            przełączenie z trybu PS4
  filtr [sprawdz]    ukrywanie przycisków przed grami; bez „sprawdz” tylko odczyt
  osie [sprawdz]     krzywe osi; bez „sprawdz” tylko odczyt
  urzadzenia         myszy, klawiatury i słuchawki Logitech; tylko odczyt
  stop               zatrzymuje wszystkie siły";

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let number = |default: Option<u16>| -> Result<u16> {
        match (arguments.get(1), default) {
            (Some(text), _) => text
                .parse()
                .with_context(|| format!("„{text}” to nie liczba")),
            (None, Some(default)) => Ok(default),
            (None, None) => bail!("Brakuje liczby.\n\n{HELP}"),
        }
    };
    match arguments.first().map(String::as_str) {
        Some("stan") => status(),
        Some("podglad") => watch(Duration::from_secs(number(Some(20))?.into())),
        Some("zakres") => {
            let degrees = number(None)?;
            ensure!(
                (command::MIN_RANGE..=command::MAX_RANGE).contains(&degrees),
                "Zakres musi mieścić się między {} a {} stopni.",
                command::MIN_RANGE,
                command::MAX_RANGE
            );
            Wheel::open()?.send(command::range(degrees))?;
            println!("Wysłano zakres {degrees}°.");
            Ok(())
        }
        Some("diody") => leds(),
        Some("sprezyna") => {
            let percent = number(None)?;
            ensure!(percent <= 100, "Siła sprężyny to 0-100.");
            let wheel = Wheel::open()?;
            for step in command::spring(f32::from(percent) / 100.0) {
                wheel.send(step)?;
            }
            println!("Wysłano sprężynę {percent}%.");
            Ok(())
        }
        Some("sila") => force::test(),
        Some("natywny") => to_native(),
        Some("filtr") => filter::show(arguments.get(1).is_some_and(|a| a == "sprawdz")),
        Some("osie") => axes::show(arguments.get(1).is_some_and(|a| a == "sprawdz")),
        Some("urzadzenia") => features::show(),
        Some("stop") => {
            let wheel = Wheel::open()?;
            wheel.send(command::STOP_FORCES)?;
            wheel.send(command::SPRING_OFF)?;
            println!("Siły zatrzymane.");
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn status() -> Result<()> {
    if ps4::find().is_some() {
        println!("Kierownica: tryb PS4, bez siły zwrotnej. Przełącza ją polecenie „natywny”.");
    } else if let Some((_, model)) = wheel::find() {
        println!("Kierownica: {}, tryb natywny", model.name);
    } else {
        println!("Kierownica: nie widać kierownicy na USB.");
    }
    match system::force_library() {
        Some(path) if path.exists() => println!("Biblioteka siły: {}", path.display()),
        Some(path) => println!(
            "Biblioteka siły: zapisana w rejestrze, ale brakuje pliku {}",
            path.display()
        ),
        None => println!("Biblioteka siły: nie zarejestrowana"),
    }
    println!(
        "G HUB: {}",
        if system::hub_running() {
            "działa"
        } else {
            "nie działa"
        }
    );
    Ok(())
}

fn watch(time: Duration) -> Result<()> {
    let wheel = Wheel::open()?;
    let start = Instant::now();
    let mut shown: Option<Report> = None;
    println!("Teraz: {:?}", wheel.ask()?);
    let mut reports = 0u32;
    println!("Pokręć kierownicą, wciśnij pedały i przyciski.");
    while start.elapsed() < time {
        let Some(report) = wheel.read(Duration::from_millis(100))? else {
            continue;
        };
        reports += 1;
        // Drobne drgania osi zalałyby konsolę.
        let same = shown.is_some_and(|old| {
            old.buttons == report.buttons
                && old.direction == report.direction
                && old.wheel.abs_diff(report.wheel) < 400
                && old.gas.abs_diff(report.gas) < 12
                && old.brake.abs_diff(report.brake) < 12
                && old.clutch.abs_diff(report.clutch) < 12
        });
        if same {
            continue;
        }
        shown = Some(report);
        let mut pressed: Vec<&str> = report.pressed().collect();
        if let Some(direction) = report.direction {
            pressed.push(DIRECTIONS[usize::from(direction)]);
        }
        println!(
            "{:6.2} s  kierownica {:+7.1}° (przy 900°)  gaz {:3}  hamulec {:3}  sprzęgło {:3}  {}",
            start.elapsed().as_secs_f32(),
            report.angle(command::MAX_RANGE),
            report.gas,
            report.brake,
            report.clutch,
            pressed.join(", "),
        );
    }
    println!(
        "Odebrano {reports} raportów, średnio {:.0} na sekundę.",
        f64::from(reports) / start.elapsed().as_secs_f64()
    );
    Ok(())
}

fn leds() -> Result<()> {
    let wheel = Wheel::open()?;
    println!("Diody zapalają się po kolei od zewnątrz, potem mrugną razem i zgasną.");
    let steps = [0x01, 0x03, 0x07, 0x0f, 0x1f, 0, 0x1f, 0, 0x1f, 0];
    for mask in steps {
        wheel.send(command::leds(mask))?;
        sleep(Duration::from_millis(400));
    }
    Ok(())
}

fn to_native() -> Result<()> {
    if wheel::find().is_some() {
        println!("Kierownica już jest w trybie natywnym.");
        return Ok(());
    }
    ps4::switch(&ps4::find().context("Nie widać G29 na USB")?)?;
    println!("Komenda wysłana, czekam na ponowne zgłoszenie się kierownicy.");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        sleep(Duration::from_millis(100));
        if wheel::find().is_some() {
            println!("Udało się po {:.1} s.", start.elapsed().as_secs_f32());
            return Ok(());
        }
    }
    bail!("Kierownica została w trybie PS4. Ustaw przełącznik na kierownicy w pozycji PS3.")
}
