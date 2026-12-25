//! LifeNgine: silnik. Działa w tle, bez okna: ustawia kierownicę, wykonuje
//! przypisania przycisków, pilnuje profili gier i zapala diody.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod copies;
mod gadgets;
mod input;
mod telemetry;
mod tray;
mod trucks;
mod watch;
mod wheel;

use std::sync::mpsc::channel;
use std::thread;

use anyhow::Result;
use lifengine_core::config::Config;
use lifengine_core::ipc::{self, Server};

fn main() -> Result<()> {
    lifengine_core::log_panics();
    match std::env::args().nth(1).as_deref() {
        Some("--zakoncz" | "--quit") => return quit(),
        Some("--odinstaluj") => return uninstall(),
        _ => {}
    }
    // Drugi silnik walczyłby z pierwszym o kierownicę.
    let Ok(server) = Server::bind() else {
        return Ok(());
    };
    let (events, inbox) = channel();
    let (tray, statuses) = tray::prepare();
    let (done, finished) = channel();
    let app = {
        let (events, tray) = (events.clone(), tray.clone());
        thread::spawn(move || {
            // Pętla Windows musi dostać sygnał końca również po panice silnika.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                app::run(server, inbox, events, tray.clone());
            }));
            let _ = done.send(());
            tray.close();
            if let Err(panic) = result {
                std::panic::resume_unwind(panic);
            }
        })
    };
    let result = tray::run(statuses, events.clone(), finished);
    // Awaria okna lub ikony nie może zostawić join() bez sygnału zakończenia.
    let _ = events.send(app::Event::Quit);
    app.join()
        .map_err(|_| anyhow::anyhow!(ngine_core::t!("life.error.crash")))?;
    result
}

/// Kończy działający silnik i czeka, aż po sobie posprząta.
fn quit() -> Result<()> {
    // Bez działającego silnika nie ma czego kończyć.
    if let Ok((mut tx, mut rx)) = ipc::connect() {
        tx.send(&lifengine_core::Command::Quit)?;
        while let Ok(Some(_)) = rx.recv::<lifengine_core::Update>() {}
    }
    Ok(())
}

/// Cofa to, co LifeNgine zmienił poza swoim folderem.
fn uninstall() -> Result<()> {
    quit()?;
    if Config::load(&Config::path()).hub_disabled {
        autostart::set_hub(true)?;
    }
    trucks::set(false)
}
