//! Czy działa Wootility. Oba programy czytałyby cudze odpowiedzi, dlatego przy
//! włączonym Wootility niczego nie wysyłamy. Samego Wootility nie zamykamy.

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
                ngine_core::trace::note("wooting", format_args!("Wootility is {state}"));
            }
            *last = Some((Instant::now(), running));
            running
        }
    }
}

/// Wydania próbne mają w nazwie dopisek, na przykład wootility-lekker.
fn is_wootility(program: &str) -> bool {
    let name = program.to_ascii_lowercase();
    name.starts_with("wootility") && name.ends_with(".exe")
}

/// Tylko odczyt listy systemowej. Gdy się nie uda, nie blokujemy klawiatury.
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
            if is_wootility(&String::from_utf16_lossy(name.unwrap_or_default())) {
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
    fn every_edition_of_wootility_counts() {
        for name in ["Wootility.exe", "wootility-lekker.exe"] {
            assert!(is_wootility(name));
        }
        for name in ["wooting-analog-sdk.exe", "wootility.txt", "explorer.exe"] {
            assert!(!is_wootility(name));
        }
    }
}
