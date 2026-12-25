//! Połączenie z silnikiem. Jeśli nie działa, panel go uruchamia.

use std::process::Command as Process;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ngine_core::ipc;
use serde::{Serialize, de::DeserializeOwned};

pub enum Message<U> {
    Online,
    Offline,
    Update(U),
}

pub struct Link<C> {
    reader: std::thread::JoinHandle<()>,
    queue: Arc<Mutex<Option<mpsc::Sender<C>>>>,
}

impl<C> Drop for Link<C> {
    fn drop(&mut self) {
        self.queue.lock().unwrap().take();
        self.reader.thread().unpark();
    }
}

impl<C: Serialize + Send + 'static> Link<C> {
    pub fn start<U: DeserializeOwned + Send + 'static>(
        connect: fn() -> std::io::Result<(ipc::Sender, ipc::Receiver)>,
        start_engine: fn(),
    ) -> (Self, async_channel::Receiver<Message<U>>) {
        let (messages, inbox) = async_channel::bounded(32);
        let queue = Arc::new(Mutex::new(None));
        let shared = Arc::downgrade(&queue);
        let reader = thread::spawn(move || {
            let mut started = false;
            while shared.strong_count() > 0 {
                match connect() {
                    Ok((mut tx, mut rx)) => {
                        started = true;
                        let (commands, outgoing) = mpsc::channel::<C>();
                        let Some(queue) = shared.upgrade() else {
                            return;
                        };
                        *queue.lock().unwrap() = Some(commands);
                        drop(queue);
                        thread::spawn(move || {
                            while let Ok(command) = outgoing.recv() {
                                if tx.send(&command).is_err() {
                                    return;
                                }
                            }
                            // Prośba o koniec rozmowy budzi też zablokowany odczyt.
                            let _ = tx.finish();
                        });
                        if messages.send_blocking(Message::Online).is_err() {
                            return;
                        }
                        while let Ok(Some(update)) = rx.recv() {
                            if messages.send_blocking(Message::Update(update)).is_err() {
                                return;
                            }
                        }
                        let Some(queue) = shared.upgrade() else {
                            return;
                        };
                        *queue.lock().unwrap() = None;
                        let _ = messages.send_blocking(Message::Offline);
                    }
                    // Zakończonego przez użytkownika silnika nie wskrzeszamy.
                    Err(_) if !started => {
                        started = true;
                        start_engine();
                    }
                    Err(_) => {}
                }
                thread::park_timeout(Duration::from_millis(500));
            }
        });
        (Self { queue, reader }, inbox)
    }

    pub fn send(&self, command: C) {
        if let Some(queue) = &*self.queue.lock().unwrap() {
            let _ = queue.send(command);
        }
    }
}

pub fn start_engine(file: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Process::new(exe.with_file_name(file)).spawn();
    }
}
