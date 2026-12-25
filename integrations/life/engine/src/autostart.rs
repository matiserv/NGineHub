//! Wspólna obsługa autostartu w hubie i samodzielnym silniku.
use anyhow::Result;
use lifengine_core::STARTUP as LIFE;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_BINARY, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

pub fn is_on() -> bool {
    LIFE.enabled()
}

pub fn set(on: bool) -> Result<()> {
    Ok(LIFE.set(on)?)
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
