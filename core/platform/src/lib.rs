//! Usługi zależne od systemu, wspólne dla paneli i silników.
use std::path::PathBuf;

pub mod moments;
pub mod startup;
#[cfg(windows)]
pub mod xbox;

#[cfg(windows)]
pub mod lightsync;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Show,
    Quit,
}

#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    pub tray: bool,
    pub bundled_openrgb: bool,
    pub key_events: bool,
    pub game_events: bool,
    pub sound_capture: bool,
    pub screen_capture: bool,
}

fn absolute(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}
