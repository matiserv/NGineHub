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

pub fn is_running() -> bool {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match *last {
        Some((at, running)) if at.elapsed() < FRESH => running,
        _ => {
            let running = scan();
            if running != last.is_some_and(|(_, before)| before) {
                let state = if running {
                    "running, devices are left to it"
                } else {
                    "closed"
                };
                ngine_core::trace::note("corsair", format_args!("iCUE is {state}"));
            }
            *last = Some((Instant::now(), running));
            running
        }
    }
}

/// Usługi do czujników i aktualizacji nie rozmawiają z peryferiami.
fn talks_to_devices(program: &str) -> bool {
    ["iCUE.exe", "Corsair.Service.exe"]
        .iter()
        .any(|name| name.eq_ignore_ascii_case(program))
}

/// Tylko odczyt listy systemowej. Gdy się nie uda, nie blokujemy urządzeń.
fn scan() -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    // SAFETY: migawka należy do OwnedHandle, a struktura ma ustawiony rozmiar.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let owner = OwnedHandle::from_raw_handle(snapshot.0);
        let snapshot = HANDLE(owner.as_raw_handle());
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let name = entry.szExeFile.split(|&unit| unit == 0).next();
            if talks_to_devices(&String::from_utf16_lossy(name.unwrap_or_default())) {
                return true;
            }
            next = Process32NextW(snapshot, &mut entry);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_that_drive_peripherals_count() {
        assert!(talks_to_devices("icue.exe"));
        assert!(talks_to_devices("Corsair.Service.exe"));
        for other in [
            "iCUEUpdateService.exe",
            "CorsairCpuIdService.exe",
            "corsair.exe",
            "corsngine.exe",
        ] {
            assert!(!talks_to_devices(other), "{other}");
        }
    }
}
