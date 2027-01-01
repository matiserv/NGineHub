//! Wspólne modele i obliczenia bez uruchamiania interfejsu graficznego.
extern crate self as ngine_core;

pub use ngine_i18n::t;
pub mod adapters;
pub mod alerts;
pub mod analog;
pub mod api;
pub mod asleep;
pub mod atomic_file;
pub mod audio;
pub mod audio_tools;
pub mod badge;
pub mod bindings;
pub mod chatmix;
pub mod config;
pub mod desk;
pub mod device;
#[cfg(windows)]
pub mod dpapi;
pub mod dpi_shift;
pub mod driving;
pub mod effects;
pub mod equalizer;
#[cfg(windows)]
pub mod extensions;
#[cfg(any(windows, target_os = "linux"))]
pub mod fans;
pub mod game;
pub mod gamepad;
#[cfg(any(windows, target_os = "linux"))]
pub mod hid;
pub mod i18n;
pub mod ico;
#[cfg(windows)]
pub mod install_file;
pub mod ipc;
pub mod keys;
pub mod layout;
pub mod lights;
pub mod lit;
pub mod live;
pub mod mailbox;
#[cfg(windows)]
pub mod mobile;
pub mod moment;
#[cfg(windows)]
pub mod moments;
pub mod noise;
pub mod oled;
pub mod oled_sdk;
pub mod openrgb;
#[cfg(windows)]
pub mod osd;
pub mod osd_metrics;
#[cfg(windows)]
pub mod osd_sources;
#[cfg(windows)]
pub mod osd_usage;
pub mod pacing;
pub mod pairs;
#[cfg(windows)]
pub mod presentmon;
pub mod privacy;
#[cfg(windows)]
pub mod process;
#[cfg(any(windows, target_os = "linux"))]
pub mod protocols;
pub mod scenes;
pub mod screen;
#[cfg(windows)]
mod sdk_pipe;
pub mod spectrum;
#[cfg(any(windows, target_os = "linux"))]
pub mod startup;
pub mod telemetry;
pub mod tempo;
pub mod trace;
#[cfg(any(windows, target_os = "linux"))]
pub mod usb_capture;
#[cfg(any(windows, target_os = "linux"))]
pub mod usb_record;
