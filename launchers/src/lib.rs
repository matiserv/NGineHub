//! Każda marka ma swój program, ale silnik okien jest jeden, w `nginehub.exe`.
//! Osobna kopia w każdym programie zajmowała ponad 20 MB.

use std::process::{Command, ExitCode};

use windows::{
    Win32::{
        Globalization::GetUserDefaultUILanguage,
        UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
    },
    core::HSTRING,
};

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
                explain();
            }
            ExitCode::FAILURE
        }
    }
}

fn explain() {
    // Młodsze 10 bitów to sam język, bez odmiany.
    // SAFETY: funkcje nie przyjmują wskaźników spoza tego bloku.
    let text = match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x15 => "Obok tego pliku nie ma działającego nginehub.exe. Zainstaluj NGineHub ponownie.",
        0x07 => "Neben dieser Datei fehlt nginehub.exe. Installiere NGineHub erneut.",
        0x0c => "nginehub.exe est introuvable à côté de ce fichier. Réinstallez NGineHub.",
        _ => "There is no working nginehub.exe next to this file. Install NGineHub again.",
    };
    let (text, title) = (HSTRING::from(text), HSTRING::from("NGineHub"));
    unsafe {
        MessageBoxW(None, &text, &title, MB_ICONERROR);
    }
}
