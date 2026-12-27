//! Rejestr i procesy.

use std::path::PathBuf;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows_core::{HSTRING, PWSTR};

const OEM: &str = r"SYSTEM\CurrentControlSet\Control\MediaProperties\PrivateProperties\Joystick\OEM\VID_046D&PID_C24F\OEMForceFeedback";

/// Napis z rejestru komputera. Pusta nazwa to wartość domyślna.
fn text(key: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    result.ok().ok()?;
    let length = buffer.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// Biblioteka, którą DirectInput wczytuje do gry, żeby sterować siłą.
pub fn force_library() -> Option<PathBuf> {
    let class = text(OEM, "CLSID")?;
    text(
        &format!(r"SOFTWARE\Classes\CLSID\{class}\InProcServer32"),
        "",
    )
    .map(PathBuf::from)
}

/// G HUB and legacy LGS services both drive HID++ and headset reports.
pub fn hub_running() -> bool {
    processes().iter().any(|name| controls_devices(name))
}
pub(super) fn controls_devices(name: &str) -> bool {
    matches!(
        name,
        "lghub_agent.exe" | "lcore.exe" | "lcdmon.exe" | "lgdcore.exe"
    )
}

/// Nazwy plików działających programów, małymi literami.
pub fn processes() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            names.push(String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase());
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

/// Nazwa pliku programu, którego okno jest na wierzchu, małymi literami.
pub fn foreground() -> Option<String> {
    let mut id = 0;
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    path.rsplit('\\').next().map(str::to_lowercase)
}
