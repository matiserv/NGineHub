//! Uruchamianie razem z Windows.

use anyhow::Result;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("SteelNgine");

fn command() -> Option<HSTRING> {
    let exe = std::env::current_exe().ok()?;
    Some(HSTRING::from(format!("\"{}\"", exe.display())))
}

/// Wpis z inną ścieżką też nie jest nasz: program mógł zmienić miejsce.
pub fn is_on() -> bool {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let end = (size as usize / 2).saturating_sub(1).min(buffer.len());
    result.is_ok()
        && command().is_some_and(|c| c.to_string() == String::from_utf16_lossy(&buffer[..end]))
}

pub fn set(on: bool) -> Result<()> {
    unsafe {
        if on {
            let command = command().unwrap_or_default();
            let bytes = (command.len() + 1) * 2;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                bytes as u32,
            )
            .ok()?;
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME).ok()?;
        }
    }
    Ok(())
}
