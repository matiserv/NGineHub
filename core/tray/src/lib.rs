//! Native tray shared by the GUI host and independent background processes.
//! The worker API does not link GPUI or start its event loop.
#![cfg(windows)]

mod actions;
pub mod engine;
mod surface;

pub use actions::{Action, Listener, listen};
pub use surface::{Icon, Menu, Microphone, Tray};
