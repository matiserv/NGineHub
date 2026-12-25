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

pub struct Server(ipc::Server);

impl Server {
    pub fn bind() -> io::Result<Self> {
        ipc::Server::bind_to(&name()).map(Self)
    }

    pub fn accept(&self) -> io::Result<(Sender, Receiver)> {
        self.0.accept()
    }
}
