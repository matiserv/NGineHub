//! Uruchamianie razem z Windows.

use anyhow::Result;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_BINARY, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
    RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("LifeNgine");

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
    result.is_ok() && command().is_some_and(|c| *c == buffer[..end])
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

/// Tu Windows zapisuje wpisy autostartu wyłączone w Menedżerze zadań.
const APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const HUB: PCWSTR = w!("LGHUB");
/// Zapis ma 12 bajtów. Nieparzysty pierwszy bajt oznacza wyłączony wpis.
const ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const DISABLED: [u8; 12] = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Czy G HUB startuje razem z Windows. `None`, gdy nie ma go w autostarcie.
pub fn hub() -> Option<bool> {
    let mut approved = [0u8; 12];
    let mut size = approved.len() as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN, HUB, RRF_RT_REG_SZ, None, None, None)
            .ok()
            .ok()?;
        let result = RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            HUB,
            RRF_RT_REG_BINARY,
            None,
            Some(approved.as_mut_ptr().cast()),
            Some(&mut size),
        );
        Some(result.is_err() || approved[0] & 1 == 0)
    }
}

/// Robi to samo, co przełącznik w Menedżerze zadań. Wpis G HUB zostaje.
pub fn set_hub(on: bool) -> Result<()> {
    let value = if on { ENABLED } else { DISABLED };
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            HUB,
            REG_BINARY.0,
            Some(value.as_ptr().cast()),
            value.len() as u32,
        )
        .ok()?;
    }
    Ok(())
}
