use std::thread;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

pub fn start_engine() {
    ngine_ui::link::start_engine_with("steelngine-engine.exe", &["--panel"]);
}

pub fn start_audio() {
    ngine_ui::link::start_engine("audiongine-engine.exe");
}

/// Uruchamia silnik z prawami administratora na jedną czynność.
pub fn as_administrator(arguments: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let engine = exe.with_file_name("audiongine-engine.exe");
        launch(w!("runas"), engine.as_path().into(), arguments, SW_HIDE);
    }
}

pub fn open_page(address: &str) {
    launch(w!("open"), address.into(), "", SW_SHOWNORMAL);
}

/// O zgodę pyta Windows. Dzieje się to w osobnym wątku, bo w trakcie pytania
/// Windows wysyła oknu wiadomości, a okno w obsłudze kliknięcia nie może ich
/// przyjąć.
fn launch(verb: PCWSTR, file: HSTRING, arguments: &str, show: SHOW_WINDOW_CMD) {
    let arguments = HSTRING::from(arguments);
    // Stały napis, więc żyje dłużej niż wątek.
    let verb = unsafe { verb.to_hstring() };
    thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, &verb, &file, &arguments, None, show);
    });
}
