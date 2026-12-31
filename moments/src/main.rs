#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod timeline;
#[cfg(windows)]
mod video;

#[cfg(windows)]
fn main() {
    use ngine_core::moments::{
        Failure, data_root,
        protocol::{self, Command, Reply, VERSION},
    };
    use std::{fs, io, sync::mpsc, time::Duration};

    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
    {
        Some("--export") => return video::export::serve(),
        Some("--record") => {}
        _ => return,
    }
    let mut out = io::stdout().lock();
    if protocol::send(&mut out, &Reply::Hello(VERSION)).is_err() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        let mut pipe = io::stdin().lock();
        while let Ok(Some(message)) = protocol::read::<Command>(&mut pipe) {
            if tx.send(message).is_err() {
                break;
            }
        }
    });
    let Ok(Command::StartSession {
        version,
        session,
        hwnd,
        pid,
        started,
        mic_muted,
    }) = rx.recv_timeout(Duration::from_secs(8))
    else {
        return;
    };
    let run = || {
        if version != VERSION || session == 0 {
            return Err(Failure::Version);
        }
        let root = data_root().map_err(|_| Failure::Storage)?;
        fs::create_dir_all(&root).map_err(|_| Failure::Storage)?;
        let guard = fs::File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(root.join("recorder.lock"))
            .map_err(|_| Failure::Storage)?;
        guard.try_lock().map_err(|_| Failure::Busy)?;
        let target = session::Target {
            session,
            hwnd,
            pid,
            started,
            mic_muted,
        };
        session::run(&root, target, rx, |r| {
            protocol::send(&mut out, &r).map_err(|_| Failure::Process)
        })
    };
    if let Err(error) = run() {
        let _ = protocol::send(&mut out, &Reply::Failed { session, error });
    }
    let _ = protocol::send(&mut out, &Reply::Ended { session });
}

#[cfg(not(windows))]
fn main() {}
