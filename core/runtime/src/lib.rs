//! Wspólne modele i obliczenia bez uruchamiania interfejsu graficznego.
extern crate self as ngine_core;

pub use ngine_i18n::t;
pub mod adapters;
pub mod alerts;
pub mod api;
pub mod audio;
pub mod badge;
pub mod bindings;
pub mod chatmix;
pub mod config;
pub mod desk;
pub mod device;
pub mod effects;
#[cfg(windows)]
pub mod extensions;
#[cfg(any(windows, target_os = "linux"))]
pub mod fans;
pub mod game;
#[cfg(any(windows, target_os = "linux"))]
pub mod hid;
pub mod i18n;
pub mod ico;
pub mod ipc;
pub mod keys;
pub mod layout;
pub mod lights;
pub mod live;
pub mod moment;
pub mod noise;
pub mod oled;
pub mod oled_sdk;
pub mod openrgb;
#[cfg(windows)]
mod process;
#[cfg(any(windows, target_os = "linux"))]
pub mod protocols;
pub mod scenes;
#[cfg(windows)]
mod sdk_pipe;
pub mod spectrum;
#[cfg(any(windows, target_os = "linux"))]
pub mod startup;
