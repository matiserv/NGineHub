//! SteelNgine: silnik dźwięku i urządzeń. Działa w tle, bez okna.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod bridge;
mod chatmix;
mod check;
mod denoise;
mod devices;
mod display;
mod dsp;
mod effect;
mod gamesense;
mod graph;
mod install;
mod lights;
mod macros;
mod media;
mod nap;
mod sessions;
mod sonar;
mod spectrum;
mod streams;
mod system;
mod tray;
mod wasapi;
mod watch;

use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use steelngine_core::ipc::{self, Server};

fn main() -> Result<()> {
    steelngine_core::log_panics();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        [] => start(),
        ["--quit" | "--zakoncz"] => quit(),
        [
            "--efekt-wlacz" | "--efekt-usun" | "--glos-wlacz" | "--glos-usun",
            ..,
        ] => install::run(&args),
        _ => check::run(&args),
    }
}

/// Instalator może podmienić pliki po zamknięciu potoku przez silnik.
/// Dajemy mu czas na zapis ustawień i przywrócenie urządzeń.
fn quit() -> Result<()> {
    let (done, finished) = channel();
    thread::spawn(move || {
        let _ = done.send(quit_and_wait());
    });
    finished
        .recv_timeout(Duration::from_secs(10))
        .context("silnik nie potwierdził zamknięcia")?
}

fn quit_and_wait() -> Result<()> {
    let (mut tx, mut rx) = match ipc::connect() {
        Ok(pipe) => pipe,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    tx.send(&steelngine_core::Command::Quit)?;
    loop {
        match rx.recv::<steelngine_core::Update>() {
            Ok(Some(_)) => continue,
            Ok(None) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    }
}

struct TrayGuard(tray::Handle);

impl Drop for TrayGuard {
    fn drop(&mut self) {
        // Pętla wiadomości musi się zakończyć także po panice w silniku.
        self.0.close();
    }
}

fn start() -> Result<()> {
    // Drugi silnik walczyłby z pierwszym o urządzenia.
    let Ok(server) = Server::bind() else {
        return Ok(());
    };
    let (events, inbox) = channel();
    let (tray, statuses) = tray::prepare();
    let (done, finished) = channel();
    let app = {
        let events = events.clone();
        thread::spawn(move || {
            let _guard = TrayGuard(tray.clone());
            app::run(server, inbox, events, tray);
            let _ = done.send(());
        })
    };
    let result = tray::run(statuses, events.clone(), finished);
    // Również przy błędzie tworzenia okna lub zatrzymaniu kolejki Windows.
    let _ = events.send(app::Event::Quit);
    app.join()
        .map_err(|_| anyhow::anyhow!("awaria wątku silnika"))?;
    result
}
