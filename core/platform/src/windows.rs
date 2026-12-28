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

/// Native fallback for a launcher or a short-lived elevated helper when
/// there is no hub window in the process.
pub fn show_error(title: &str, message: &str) {
    use ::windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let (text, title) = (HSTRING::from(message), HSTRING::from(title));
    // Both strings outlive the synchronous system dialog.
    unsafe { MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR) };
}

pub fn show_missing_host() {
    use ::windows::Win32::Globalization::GetUserDefaultUILanguage;
    // Only the primary language is needed before the hub is available.
    let message = match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x15 => "Obok tego pliku nie ma działającego nginehub.exe. Zainstaluj NGineHub ponownie.",
        0x07 => "Neben dieser Datei fehlt nginehub.exe. Installiere NGineHub erneut.",
        0x0c => "nginehub.exe est introuvable à côté de ce fichier. Réinstallez NGineHub.",
        _ => "There is no working nginehub.exe next to this file. Install NGineHub again.",
    };
    show_error("NGineHub", message);
}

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

/// Oddaje systemowi pamięć, której program teraz nie używa. Potrzebne strony
/// wracają same, więc warto to robić tylko po zamknięciu okna.
pub fn release_memory() {
    use ::windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    use ::windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION: wersja 1, bez flag.
    let all_heaps: [u32; 2] = [1, 0];
    unsafe {
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some(all_heaps.as_ptr().cast()),
            size_of_val(&all_heaps),
        );
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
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

/// Keep the OS permission prompt off the UI thread. Only the installed
/// audio helper, next to the currently running host, accepts this operation.
pub fn run_audio_setup(
    arguments: &str,
    check: fn(&std::path::Path) -> std::io::Result<std::fs::File>,
) {
    if let Ok(exe) = std::env::current_exe() {
        let engine = exe.with_file_name("audiongine-engine.exe");
        if let Ok(held) = check(&engine) {
            shell_action(
                "runas",
                engine.as_path().into(),
                arguments,
                true,
                Some(held),
            );
        }
    }
}

pub fn open_https(address: &'static str) {
    if address.starts_with("https://") {
        shell_action("open", address.into(), "", false, None);
    }
}

fn shell_action(
    verb: &'static str,
    file: HSTRING,
    arguments: &str,
    hidden: bool,
    held: Option<std::fs::File>,
) {
    use ::windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use ::windows::Win32::UI::Shell::ShellExecuteW;
    use ::windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
    let verb = HSTRING::from(verb);
    let arguments = HSTRING::from(arguments);
    // SAFETY: all arguments belong to the thread until the call returns.
    thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            let _held = held;
            ShellExecuteW(
                None,
                &verb,
                &file,
                &arguments,
                None,
                if hidden { SW_HIDE } else { SW_SHOWNORMAL },
            );
            CoUninitialize();
        }
    });
}
