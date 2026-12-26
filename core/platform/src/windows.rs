//! Jeden proces na program i sesję użytkownika. Nie odpytujemy systemu
//! w pętli: uśpiony wątek budzi sygnał drugiego uruchomienia lub instalatora.
use super::{Action, Capabilities, absolute};
use ::windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use ::windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForMultipleObjects,
};
use ::windows::core::HSTRING;
use std::{io, path::PathBuf};
use std::{thread, time::Duration};

fn signal(id: &str, action: &str) -> HSTRING {
    HSTRING::from(format!("Local\\NGineHub.{id}.{action}"))
}

pub const CAPABILITIES: Capabilities = Capabilities {
    tray: true,
    bundled_openrgb: true,
    key_events: true,
    game_events: true,
    sound_capture: true,
    screen_capture: true,
};

pub fn uptime() -> u64 {
    unsafe { ::windows::Win32::System::SystemInformation::GetTickCount64() }
}

pub fn data_dir() -> io::Result<PathBuf> {
    Ok(absolute("LOCALAPPDATA")
        .ok_or(io::ErrorKind::NotFound)?
        .join("NGineHub"))
}

pub fn claim(
    id: &'static str,
    activate: bool,
    action: impl Fn(Action) + Send + 'static,
) -> io::Result<bool> {
    unsafe {
        let show = CreateEventW(None, false, false, &signal(id, "show"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let result = if activate { SetEvent(show) } else { Ok(()) };
            CloseHandle(show)?;
            result?;
            return Ok(false);
        }
        let quit = CreateEventW(None, false, false, &signal(id, "quit"))?;
        let raw = [show.0 as usize, quit.0 as usize];
        thread::spawn(move || {
            let handles = raw.map(|value| HANDLE(value as *mut _));
            loop {
                let which = WaitForMultipleObjects(&handles, false, INFINITE);
                if which == WAIT_OBJECT_0 {
                    action(Action::Show);
                } else {
                    if which.0 == WAIT_OBJECT_0.0 + 1 {
                        action(Action::Quit)
                    }
                    break;
                }
            }
            // Uchwyty istnieją do zakończenia procesu. Ich zniknięcie
            // sygnalizuje instalatorowi, że można podmienić pliki.
        });
        Ok(true)
    }
}

pub fn quit(id: &str) -> bool {
    unsafe {
        let open = |action| OpenEventW(EVENT_MODIFY_STATE, false, &signal(id, action));
        if let Ok(quit) = open("quit") {
            let _ = SetEvent(quit);
            let _ = CloseHandle(quit);
        }
        // Daj GPUI czas na zamknięcie okien także przy obciążonym systemie.
        for _ in 0..400 {
            let Ok(handle) = open("show") else {
                return true;
            };
            let _ = CloseHandle(handle);
            thread::sleep(Duration::from_millis(50));
        }
    }
    false
}
