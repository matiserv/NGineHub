//! Lista działających programów. Tylko odczyt, bez otwierania procesów.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// Numer procesu i nazwa pliku.
pub fn list() -> io::Result<Vec<(u32, String)>> {
    // SAFETY: migawka należy do OwnedHandle, a struktura ma ustawiony rozmiar.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let owner = OwnedHandle::from_raw_handle(snapshot.0);
        let snapshot = HANDLE(owner.as_raw_handle());
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Vec::new();
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let name = entry.szExeFile.split(|&unit| unit == 0).next();
            let name = String::from_utf16_lossy(name.unwrap_or_default());
            found.push((entry.th32ProcessID, name));
            next = Process32NextW(snapshot, &mut entry);
        }
        Ok(found)
    }
}
