//! Kto przywraca dźwięk po awarii silnika Audio. Gdy działa hub, pilnuje go hub.
//! Bez huba silnik uruchamia do tego własny mały proces.
//!
//! Obie strony łączy potok. Jego nagłe zamknięcie mówi hubowi, że silnik padł,
//! a silnikowi, że zniknął hub.
use crate::ipc::{Receiver, Sender};
use ngine_core::ipc;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

const NAME: &str = "audiongine-straznik";

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Word {
    /// Folder silnika. Hub z innego folderu nie widzi jego zapisków.
    Guard(PathBuf),
    /// Hub pilnuje od tej chwili.
    Agreed,
    /// Silnik sam przywrócił dźwięk i zaraz się zamknie.
    Settled,
}

/// Połączenie silnika z hubem, który go pilnuje.
pub struct Watched {
    sender: Sender,
    receiver: Receiver,
}

/// Uchwyt, którym silnik zapowiada zwykłe zamknięcie.
pub struct Farewell(Sender);

impl Farewell {
    pub fn settle(&mut self) {
        let _ = self.0.send(&Word::Settled);
    }
}

fn folder() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    exe.parent().unwrap_or(Path::new("")).canonicalize()
}

/// Prosi hub o pilnowanie. Bez huba zwraca błąd.
pub fn ask() -> io::Result<Watched> {
    ask_at(NAME, folder()?)
}

/// To samo pod inną nazwą, dla testów silnika.
pub fn ask_at(name: &str, folder: PathBuf) -> io::Result<Watched> {
    let (mut sender, mut receiver) = ipc::connect_to(name)?;
    sender.send(&Word::Guard(folder))?;
    match receiver.recv()? {
        Some(Word::Agreed) => Ok(Watched { sender, receiver }),
        _ => Err(io::ErrorKind::ConnectionRefused.into()),
    }
}

impl Watched {
    pub fn split(self) -> (Farewell, Hub) {
        (Farewell(self.sender), Hub(self.receiver))
    }
}

pub struct Hub(Receiver);

impl Hub {
    /// Wraca, gdy hub zniknie.
    pub fn wait_until_gone(mut self) {
        while let Ok(Some(_)) = self.0.recv::<Word>() {}
    }
}

/// Pilnuje silnika, dopóki działa hub. `recover` przywraca dźwięk po awarii.
/// Drugi hub dostaje błąd, bo nazwa jest już zajęta.
pub fn serve(recover: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
    serve_at(NAME, folder()?, recover)
}

fn serve_at(
    name: &str,
    folder: PathBuf,
    recover: impl Fn() + Send + Sync + 'static,
) -> io::Result<()> {
    let server = ipc::Server::bind_to(name)?;
    let shared = Arc::new((folder, recover));
    std::thread::Builder::new()
        .name("audio-keeper".into())
        .spawn(move || {
            while let Ok((sender, receiver)) = server.accept() {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    if has_crashed(sender, receiver, &shared.0) {
                        (shared.1)();
                    }
                });
            }
        })?;
    Ok(())
}

/// Czeka na koniec silnika. Prawda oznacza koniec bez zapowiedzi.
fn has_crashed(mut sender: Sender, mut receiver: Receiver, folder: &Path) -> bool {
    match receiver.recv() {
        Ok(Some(Word::Guard(other))) if other == folder => {}
        _ => return false,
    }
    if sender.send(&Word::Agreed).is_err() {
        // Silnik mógł paść tuż po prośbie, a jego zapiski już są na dysku.
        return true;
    }
    !matches!(receiver.recv(), Ok(Some(Word::Settled)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    const SOON: Duration = Duration::from_secs(10);

    fn hub(name: &str) -> (String, mpsc::Receiver<()>) {
        let name = format!("ngine-test-keeper-{name}-{}", std::process::id());
        let (crashed, inbox) = mpsc::channel();
        serve_at(&name, "C:/ngine".into(), move || {
            let _ = crashed.send(());
        })
        .unwrap();
        (name, inbox)
    }

    #[test]
    fn hub_restores_sound_only_after_an_unannounced_end() {
        let (name, crashed) = hub("crash");
        let (mut farewell, wait) = ask_at(&name, "C:/ngine".into()).unwrap().split();
        farewell.settle();
        drop((farewell, wait));
        assert!(crashed.recv_timeout(Duration::from_millis(300)).is_err());
        // Pilnuje też następnego silnika, a ten znika bez słowa.
        drop(ask_at(&name, "C:/ngine".into()).unwrap());
        crashed.recv_timeout(SOON).unwrap();
        assert!(crashed.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn hub_from_another_folder_does_not_promise_anything() {
        let (name, crashed) = hub("folder");
        assert!(ask_at(&name, "D:/other".into()).is_err());
        assert!(crashed.recv_timeout(Duration::from_millis(300)).is_err());
        assert!(serve_at(&name, "C:/ngine".into(), || {}).is_err());
    }

    #[test]
    fn engine_notices_that_the_hub_is_gone() {
        let name = format!("ngine-test-keeper-gone-{}", std::process::id());
        let server = ipc::Server::bind_to(&name).unwrap();
        let hub = std::thread::spawn(move || {
            let (mut sender, mut receiver) = server.accept().unwrap();
            assert!(matches!(receiver.recv(), Ok(Some(Word::Guard(_)))));
            sender.send(&Word::Agreed).unwrap();
        });
        let (_farewell, wait) = ask_at(&name, "C:/ngine".into()).unwrap().split();
        let (gone, inbox) = mpsc::channel();
        std::thread::spawn(move || {
            wait.wait_until_gone();
            let _ = gone.send(());
        });
        hub.join().unwrap();
        inbox.recv_timeout(SOON).unwrap();
    }
}
