//! Każda marka ma swój program, ale silnik okien jest jeden, w `nginehub.exe`.
//! Osobna kopia w każdym programie zajmowała ponad 20 MB.

use std::process::{Command, ExitCode};

const HUB: &str = "nginehub.exe";

/// Otwiera samą markę `id`. Argumenty, np. `--tray` i `--quit`, idą dalej.
pub fn open(id: &str) -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    // Instalator czeka, aż program naprawdę się zamknie.
    let waits = arguments
        .first()
        .is_some_and(|first| first == "--quit" || first == "--zakoncz");
    let child = std::env::current_exe().and_then(|exe| {
        Command::new(exe.with_file_name(HUB))
            .args(["--only", id])
            .args(arguments)
            .spawn()
    });
    match child {
        Ok(mut child) if waits => match child.wait() {
            Ok(status) if status.success() => ExitCode::SUCCESS,
            _ => ExitCode::FAILURE,
        },
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{HUB}: {error}");
            if !waits {
                ngine_platform::show_missing_host();
            }
            ExitCode::FAILURE
        }
    }
}
