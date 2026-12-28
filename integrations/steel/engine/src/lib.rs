//! Separate Windows processes for SteelSeries hardware and AudioNGine.

#[cfg(test)]
#[path = "../../../../core/runtime/test_support/memory.rs"]
mod memory;

mod app;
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
mod recovery;
mod sessions;
mod sonar;
mod streams;
mod system;
mod wasapi;
mod watch;

use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use ngine_tray::engine as tray;
use steelngine_core::ipc::{self, Server};

static AUDIO: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
fn audio() -> bool {
    AUDIO.get().copied().unwrap_or(false)
}

/// Nazwa, pod którą hub szuka dziennika i opisu awarii.
fn program() -> &'static str {
    if audio() { "audiongine" } else { "steelngine" }
}

fn has_gear(usb: &[(u16, u16)]) -> bool {
    usb.iter()
        .any(|&(vid, pid)| vid == 0x1038 && steelngine_core::catalog::name(pid).is_some())
}

#[test]
fn automatic_start_needs_recognised_hardware() {
    assert!(!has_gear(&[]));
    assert!(!has_gear(&[(0x046d, 0xc08b), (0x1038, 0xffff)]));
    assert!(has_gear(&[(0x1038, steelngine_core::mice::RIVAL_5)]));
}

pub fn run(audio: bool) -> Result<()> {
    AUDIO.set(audio).expect("one engine per process");
    ngine_core::trace::log_panics(program());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        // Old and current Windows startup entries pass no arguments.
        [] if !audio
            && !ipc::is_apart()
            && !has_gear(&ngine_core::adapters::present_usb_devices()) =>
        {
            Ok(())
        }
        ["--panel"] if !audio => start(),
        [] => start(),
        ["--startup"] if audio => {
            if steelngine_core::config::Config::audio_requested() {
                start()
            } else {
                recovery::recover_if_idle();
                Ok(())
            }
        }
        ["--audio-recovery-pipe"] if audio && !ipc::is_apart() => {
            recovery::watch();
            Ok(())
        }
        // The hub runs this after the engine it watched disappeared.
        ["--audio-recover"] if audio && !ipc::is_apart() => {
            recovery::recover_soon();
            Ok(())
        }
        // The uninstaller runs this separate check after normal shutdown.
        // Updates and ordinary --quit retain their previous exit semantics.
        ["--audio-restore-before-uninstall"] if audio => {
            anyhow::ensure!(recovery::before_removal(), "audio recovery pending");
            Ok(())
        }
        ["--quit" | "--zakoncz"] => {
            quit()?;
            if audio {
                recovery::recover_if_idle();
            }
            Ok(())
        }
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
    let (mut tx, mut rx) = match if audio() {
        ipc::connect_audio()
    } else {
        ipc::connect()
    } {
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
    let Ok(server) = (if audio() {
        Server::bind_audio()
    } else {
        Server::bind()
    }) else {
        return Ok(());
    };
    // Silnik z testu nie może odpowiadać hubowi zamiast prawdziwego.
    if !ipc::is_apart() {
        ngine_core::trace::serve(program());
    }
    let guard = (audio() && !ipc::is_apart())
        .then(recovery::Guard::begin)
        .transpose()?;
    // Rozruch zajmuje więcej pamięci niż praca. Silnik Audio jej nie oddaje,
    // bo powrót stron z dysku mógłby przerwać dźwięk.
    #[cfg(windows)]
    if !audio() {
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(20));
            ngine_platform::release_memory();
        });
    }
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
    let panel = tray::Engine {
        name: if audio() { "Audio" } else { "SteelNGine" },
        window_class: "SteelNGineSilnik",
        panel: if audio() {
            "audiongine.exe"
        } else {
            "steelngine.exe"
        },
        badge: if audio() {
            ngine_core::badge::Badge::Microphone
        } else {
            ngine_core::badge::Badge::Steel
        },
        continue_without_icon: true,
    };
    let toggle = audio().then_some((|| app::Event::ToggleMic) as fn() -> app::Event);
    let result = tray::run(
        panel,
        statuses,
        finished,
        events.clone(),
        || app::Event::Quit,
        toggle,
    );
    // Również przy błędzie tworzenia okna lub zatrzymaniu kolejki Windows.
    let _ = events.send(app::Event::Quit);
    app.join()
        .map_err(|_| anyhow::anyhow!("awaria wątku silnika"))?;
    if let Some(guard) = guard {
        guard.finish();
    }
    result
}
