//! Wspólna obsługa autostartu w hubie i samodzielnym silniku.
use anyhow::Result;
use steelngine_core::STARTUP as STEEL;

pub fn is_on() -> bool {
    STEEL.enabled()
}

pub fn set(on: bool) -> Result<()> {
    Ok(STEEL.set(on)?)
}
