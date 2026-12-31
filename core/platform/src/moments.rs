//! OS-facing controls shared by the library, supervisor and recorder.
use std::path::PathBuf;

/// HWND and PID are ephemeral. Check the process creation time every time
/// a capture session starts. Titles are for the picker only, never identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
    pub started: u64,
    pub path: PathBuf,
    pub class: String,
    pub title: String,
}

#[cfg(windows)]
pub mod overlay;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

// Keep capture unavailable on platforms without a window-only backend.
#[cfg(not(windows))]
mod unavailable {
    use super::*;
    use std::path::Path;

    pub fn windows() -> Vec<Window> {
        Vec::new()
    }
    pub fn active() -> Option<Window> {
        None
    }
    pub fn still_active(_: &Window) -> bool {
        false
    }
    pub struct Hotkey;
    impl Hotkey {
        pub fn register(_: u8) -> Option<Self> {
            None
        }
        pub fn register_mic() -> Option<Self> {
            None
        }
        pub fn register_overlay(_: u8) -> Option<Self> {
            None
        }
        pub fn pressed(&self) -> bool {
            false
        }
    }
    pub fn videos() -> PathBuf {
        PathBuf::new()
    }
    pub fn play(_: &Path) -> bool {
        false
    }
    pub fn folder(_: &Path) -> bool {
        false
    }
    pub fn local_time(_: u64) -> Option<[u16; 5]> {
        None
    }
}
#[cfg(not(windows))]
pub use unavailable::*;
