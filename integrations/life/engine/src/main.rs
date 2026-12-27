//! LogiNGine: silnik. Działa w tle, bez okna: ustawia kierownicę, wykonuje
//! przypisania przycisków, pilnuje profili gier i zapala diody.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
#[path = "../../../../core/runtime/test_support/memory.rs"]
mod memory;

mod app;
mod autostart;
mod copies;
mod gadgets;
mod input;
mod lighting;
mod telemetry;
mod trucks;
mod watch;
mod wheel;

use std::sync::mpsc::channel;
use std::thread;

use anyhow::Result;
use lifengine_core::config::Config;
use lifengine_core::ipc::{self, Server};
use ngine_tray::engine as tray;

/// Nazwa, pod którą hub szuka dziennika i opisu awarii.
const PROGRAM: &str = "logingine";

fn has_gear(usb: &[(u16, u16)]) -> bool {
    usb.iter().any(|&(vid, pid)| {
        vid == lifengine_core::VENDOR
            && (lifengine_core::Model::of(pid).is_some()
                || lifengine_core::catalog::Product::find(pid).is_some()
                || lifengine_device::hidpp::is_receiver(pid))
    })
}

#[test]
fn login_accepts_wheels_mice_and_receivers_but_not_unrelated_hardware() {
    assert!(!has_gear(&[]));
    assert!(!has_gear(&[(0x046d, 0xffff), (0x1038, 0xc08b)]));
    for pid in [0xc08b, 0xc539, 0xc260, 0xc24f] {
        assert!(has_gear(&[(0x046d, pid)]));
    }
}

fn main() -> Result<()> {
    ngine_core::trace::log_panics(PROGRAM);
    let rgb_only = match std::env::args().nth(1).as_deref() {
        Some("--zakoncz" | "--quit") => return quit(),
        Some("--odinstaluj") => return uninstall(),
        Some("--rgb-only") => true,
        None if !ipc::is_apart() && !has_gear(&ngine_core::adapters::present_usb_devices()) => {
            return Ok(());
        }
        _ => false,
    };
    // Drugi silnik walczyłby z pierwszym o kierownicę.
    let Ok(server) = Server::bind() else {
        if !rgb_only {
            // Silnik świateł mógł wygrać wyścig ze startem z autostartu.
            let _ = ipc::connect_full();
        }
        return Ok(());
    };
    // Silnik z testu nie może odpowiadać hubowi zamiast prawdziwego.
    if !ipc::is_apart() {
        ngine_core::trace::serve(PROGRAM);
    }
    let (events, inbox) = channel();
    app::accept(server, events.clone());
    let waiting = if rgb_only {
        let Some(clients) = lighting::run(&inbox, events.clone()) else {
            return Ok(());
        };
        clients
    } else {
        Vec::new()
    };
    let (tray, statuses) = tray::prepare();
    let (done, finished) = channel();
    let app = {
        let (events, tray) = (events.clone(), tray.clone());
        thread::spawn(move || {
            // Pętla Windows musi dostać sygnał końca również po panice silnika.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                app::run(waiting, inbox, events, tray.clone());
            }));
            let _ = done.send(());
            tray.close();
            if let Err(panic) = result {
                std::panic::resume_unwind(panic);
            }
        })
    };
    let panel = tray::Engine {
        name: "LogiNGine",
        window_class: "LogiNGineSilnik",
        panel: "logingine.exe",
        badge: ngine_core::badge::Badge::Life,
        continue_without_icon: false,
    };
    let result = tray::run(
        panel,
        statuses,
        finished,
        events.clone(),
        || app::Event::Quit,
        None,
    );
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

/// Cofa to, co LogiNGine zmienił poza swoim folderem.
fn uninstall() -> Result<()> {
    quit()?;
    if Config::load(&Config::path()).hub_disabled {
        autostart::set_hub(true)?;
    }
    trucks::set(false)
}
