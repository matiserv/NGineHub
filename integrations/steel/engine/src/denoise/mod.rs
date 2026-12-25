//! Czyszczenie głosu na żywo, w ramkach po 10 ms.

mod deep_filter;
mod nvidia;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use anyhow::Result;
use steelngine_core::config::Denoiser;

pub const HOP: usize = 480;

pub trait Engine: Send {
    /// Czyści ramkę w miejscu. Kanały są osobnymi tablicami.
    fn process(&mut self, planes: &mut [[f32; HOP]]) -> Result<()>;
    /// 0.0–1.0: ile szumu wolno usunąć.
    fn set_strength(&mut self, strength: f32);
}

pub fn load(
    kind: Denoiser,
    channels: usize,
    nvidia_path: Option<PathBuf>,
) -> Result<Option<Box<dyn Engine>>> {
    Ok(match kind {
        Denoiser::Off => None,
        Denoiser::DeepFilter => Some(Box::new(deep_filter::DeepFilter::new(channels)?)),
        Denoiser::Nvidia => Some(Box::new(nvidia::Nvidia::new(channels, nvidia_path)?)),
    })
}

/// Wczytywanie modelu trwa setki milisekund, więc dzieje się poza wątkiem
/// dźwięku. Do tego czasu pracuje poprzedni silnik.
pub fn load_in_background(
    kind: Denoiser,
    channels: usize,
    nvidia_path: Option<PathBuf>,
) -> Receiver<Result<Option<Box<dyn Engine>>>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _ = tx.send(load(kind, channels, nvidia_path));
    });
    rx
}

pub fn name(kind: Denoiser) -> &'static str {
    match kind {
        Denoiser::Off => "wyłączone",
        Denoiser::DeepFilter => "DeepFilterNet3",
        Denoiser::Nvidia => "NVIDIA",
    }
}
