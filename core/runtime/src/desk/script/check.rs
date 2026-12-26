//! `nginehub.exe --check-effect plik.txt`: sprawdzenie skryptu bez okna,
//! urządzeń i zapisywania czegokolwiek na dysku.
use super::{HEIGHT, Program, WIDTH, center, read};
use crate::config::Rgb;
use crate::desk::{Impulse, SyncFrame, SyncMode, SyncProfile};
use crate::layout::Layout;
use crate::t;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleMode,
};

pub fn check(path: &Path) -> ExitCode {
    let terminal = terminal();
    let mut out = io::stdout().lock();
    let program = read(path)
        .map_err(|error| format!("{}: {error}", path.display()))
        .and_then(|source| Program::parse(&source).map_err(|error| error.to_string()));
    // Zamknięta konsola nie zmienia wyniku sprawdzenia.
    match program {
        Ok(program) => {
            let _ = report(&mut out, &program, terminal);
            ExitCode::SUCCESS
        }
        Err(message) => {
            let _ = writeln!(out, "{message}");
            ExitCode::FAILURE
        }
    }
}

/// Program okienkowy nie ma własnej konsoli, korzysta z okna, w którym go
/// wywołano. Przekierowane wyjście pozostaje bez zmian. Zwraca `true`, gdy
/// można rysować kolorami.
#[cfg(windows)]
fn terminal() -> bool {
    unsafe {
        let valid = |handle: &windows::Win32::Foundation::HANDLE| !handle.is_invalid();
        if GetStdHandle(STD_OUTPUT_HANDLE).ok().filter(valid).is_none() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        let Some(handle) = GetStdHandle(STD_OUTPUT_HANDLE).ok().filter(valid) else {
            return false;
        };
        let mut mode = CONSOLE_MODE::default();
        GetConsoleMode(handle, &mut mode).is_ok()
            && SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING).is_ok()
    }
}

#[cfg(not(windows))]
fn terminal() -> bool {
    use std::io::IsTerminal;
    io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn report(out: &mut impl Write, program: &Program, terminal: bool) -> io::Result<()> {
    let frames = 60_u64;
    let mut busy = Duration::ZERO;
    let mut middle = None;
    let mut brightest = 0;
    for n in 0..frames {
        let start = Instant::now();
        let frame = sample(program, n * 50);
        busy += start.elapsed();
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let Rgb(r, g, b) = frame.at(center(x, y));
                brightest = brightest.max(r.max(g).max(b));
            }
        }
        if n == frames / 2 {
            middle = Some(frame);
        }
    }
    let millis = busy.as_secs_f32() * 1000. / frames as f32;
    writeln!(
        out,
        "{}",
        t!("scripts.check.ok", program.name().unwrap_or("–"))
    )?;
    for knob in program.knobs() {
        writeln!(out, "  {}", knob.label())?;
    }
    let load = crate::i18n::decimal(program.load() * 100., 0);
    let time = crate::i18n::decimal(millis, 2);
    writeln!(out, "{}", t!("scripts.check.cost", load, time))?;
    if brightest < 8 {
        writeln!(out, "{}", t!("scripts.check.dark"))?;
    }
    if let Some(frame) = middle.filter(|_| terminal) {
        picture(out, &frame)?;
    }
    out.flush()
}

fn sample(program: &Program, millis: u64) -> SyncFrame {
    let profile = SyncProfile {
        mode: SyncMode::Script(program.script()),
        knobs: program.defaults(),
        brightness: 1.,
        ..Default::default()
    };
    // Dwa naciśnięcia, żeby było widać także efekty reagujące na klawisze.
    let presses = [(16, 12, 0.), (44, 24, 600.)]
        .map(|(x, y, delay)| Impulse {
            origin: center(x, y),
            age: (millis as f32 - delay) * 0.001,
        })
        .into();
    SyncFrame::from_impulses(profile, Layout::default(), presses, millis).with_script(Some(program))
}

/// Górna połowa znaku to jeden wiersz mapy, dolna następny.
fn picture(out: &mut impl Write, frame: &SyncFrame) -> io::Result<()> {
    for y in (0..HEIGHT).step_by(2) {
        for x in 0..WIDTH {
            let Rgb(r, g, b) = frame.at(center(x, y));
            let Rgb(r2, g2, b2) = frame.at(center(x, y + 1));
            write!(out, "\x1b[38;2;{r};{g};{b}m\x1b[48;2;{r2};{g2};{b2}m▀")?;
        }
        writeln!(out, "\x1b[0m")?;
    }
    Ok(())
}
