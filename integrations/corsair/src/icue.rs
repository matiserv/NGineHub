//! Czy działa iCUE. Oba programy przełączałyby te same urządzenia i czytały
//! cudze odpowiedzi, dlatego przy włączonym iCUE niczego nie wysyłamy.
//! Samego iCUE nigdy nie zamykamy.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::HANDLE,
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
};

/// Animacja pyta przed każdą klatką, a lista procesów jest kosztowna.
const FRESH: Duration = Duration::from_secs(2);
const ICUE: &str = "iCUE";
const SERVICE: &str = "Corsair Service";

pub fn is_running() -> bool {
    running().is_some()
}

/// Nazwa dla użytkownika. Usługa zostaje także po zamknięciu okna iCUE, więc
/// mówimy, co dokładnie trzeba zatrzymać.
pub fn running() -> Option<&'static str> {
    static LAST: Mutex<Option<(Instant, Option<&'static str>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match *last {
        Some((at, running)) if at.elapsed() < FRESH => running,
        _ => {
            let running = scan();
            if running != last.and_then(|(_, before)| before) {
                match running {
                    Some(name) => ngine_core::trace::note(
                        "corsair",
                        format_args!("{name} is running, devices are left to it"),
                    ),
                    None => ngine_core::trace::note("corsair", "iCUE is closed"),
                }
            }
            *last = Some((Instant::now(), running));
            running
        }
    }
}

/// Usługi do czujników i aktualizacji nie rozmawiają z peryferiami.
fn talks_to_devices(program: &str) -> Option<&'static str> {
    [("iCUE.exe", ICUE), ("Corsair.Service.exe", SERVICE)]
        .into_iter()
        .find_map(|(file, name)| file.eq_ignore_ascii_case(program).then_some(name))
}

/// Tylko odczyt listy systemowej. Gdy się nie uda, nie blokujemy urządzeń.
fn scan() -> Option<&'static str> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    // SAFETY: migawka należy do OwnedHandle, a struktura ma ustawiony rozmiar.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return None;
        };
        let owner = OwnedHandle::from_raw_handle(snapshot.0);
        let snapshot = HANDLE(owner.as_raw_handle());
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        let mut found = None;
        while next.is_ok() {
            let name = entry.szExeFile.split(|&unit| unit == 0).next();
            match talks_to_devices(&String::from_utf16_lossy(name.unwrap_or_default())) {
                // Program jest ważniejszy, bo to on trzyma usługę przy pracy.
                Some(ICUE) => return Some(ICUE),
                Some(other) => found = Some(other),
                None => {}
            }
            next = Process32NextW(snapshot, &mut entry);
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_that_drive_peripherals_count() {
        assert_eq!(talks_to_devices("icue.exe"), Some(ICUE));
        assert_eq!(talks_to_devices("Corsair.Service.exe"), Some(SERVICE));
        for other in [
            "iCUEUpdateService.exe",
            "CorsairCpuIdService.exe",
            "corsair.exe",
            "corsngine.exe",
        ] {
            assert_eq!(talks_to_devices(other), None, "{other}");
        }
    }
}
