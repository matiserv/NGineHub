//! Adres silnika. Testowa instancja może używać innego potoku.
pub use ipc::{Receiver, Sender};
use ngine_core::ipc;
use std::io;

fn override_name() -> Option<String> {
    cfg!(debug_assertions)
        .then(|| std::env::var("STEELNGINE_POTOK").ok())
        .flatten()
}

pub fn is_apart() -> bool {
    override_name().is_some()
}

fn name() -> String {
    override_name().unwrap_or_else(|| "steelngine-silnik".into())
}

pub fn connect() -> io::Result<(Sender, Receiver)> {
    ipc::connect_to(&name())
}

fn audio_name() -> String {
    override_name()
        .map(|n| format!("{n}-audio"))
        .unwrap_or_else(|| "audiongine-silnik".to_owned())
}

pub fn connect_audio() -> io::Result<(Sender, Receiver)> {
    ipc::connect_to(&audio_name())
}

#[test]
fn audio_and_steel_use_separate_endpoints() {
    assert_ne!(name(), audio_name());
}

pub struct Server(ipc::Server);

impl Server {
    pub fn bind_audio() -> io::Result<Self> {
        ipc::Server::bind_to(&audio_name()).map(Self)
    }

    pub fn bind() -> io::Result<Self> {
        ipc::Server::bind_to(&name()).map(Self)
    }

    pub fn accept(&self) -> io::Result<(Sender, Receiver)> {
        self.0.accept()
    }
}
