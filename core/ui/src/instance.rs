//! Jeden proces na program i sesję użytkownika. Nie odpytujemy systemu
//! w pętli: uśpiony wątek budzi sygnał drugiego uruchomienia lub instalatora.
use crate::Navigation;
use std::{thread, time::Duration};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForMultipleObjects,
};
use windows::core::HSTRING;

fn signal(id: &str, action: &str) -> HSTRING {
    HSTRING::from(format!("Local\\NGineHub.{id}.{action}"))
}

pub fn claim(id: &'static str, nav: Navigation) -> windows::core::Result<bool> {
    register(id, nav, true)
}

/// Synchronizacja w tle nie otwiera okna działającej aplikacji samodzielnej.
pub fn claim_background(id: &'static str, nav: Navigation) -> windows::core::Result<bool> {
    register(id, nav, false)
}

fn register(id: &'static str, nav: Navigation, activate: bool) -> windows::core::Result<bool> {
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
                    nav.show(id);
                } else {
                    if which.0 == WAIT_OBJECT_0.0 + 1 {
                        nav.quit()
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
