//! Jedna najnowsza klatka dla każdego wyjścia. Polecenia panelu zachowują
//! kolejność i nie czekają, aż wolny sterownik odtworzy zaległą animację.

use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub trait Command {
    /// Nowy obraz zastępuje tylko obraz dla tego samego wyjścia.
    fn supersedes(&self, old: &Self) -> bool;
}

type Pending<T> = Arc<Mutex<VecDeque<T>>>;

pub struct Sender<T> {
    pending: Pending<T>,
    wake: mpsc::SyncSender<()>,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            pending: self.pending.clone(),
            wake: self.wake.clone(),
        }
    }
}

pub struct Receiver<T> {
    pending: Pending<T>,
    wake: mpsc::Receiver<()>,
}

#[derive(Debug)]
pub struct Closed;

pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
    let (wake, rx) = mpsc::sync_channel(1);
    let pending = Arc::new(Mutex::new(VecDeque::new()));
    (
        Sender {
            pending: pending.clone(),
            wake,
        },
        Receiver { pending, wake: rx },
    )
}

impl<T: Command> Sender<T> {
    /// true oznacza pominięcie nieodebranej klatki.
    pub fn send(&self, command: T) -> Result<bool, Closed> {
        let mut pending = self.pending.lock().unwrap();
        if let Err(TrySendError::Disconnected(_)) = self.wake.try_send(()) {
            return Err(Closed);
        }
        let before = pending.len();
        pending.retain(|old| !command.supersedes(old));
        let replaced = pending.len() < before;
        pending.push_back(command);
        Ok(replaced)
    }
}

impl<T> Receiver<T> {
    pub fn recv_timeout(&self, timeout: Duration) -> Result<T, RecvTimeoutError> {
        let start = Instant::now();
        loop {
            if let Some(command) = self.pending.lock().unwrap().pop_front() {
                return Ok(command);
            }
            // Jeden sygnał może dotyczyć kilku poleceń, także już odebranych.
            self.wake
                .recv_timeout(timeout.saturating_sub(start.elapsed()))?;
        }
    }

    #[cfg(test)]
    pub fn try_iter(&self) -> impl Iterator<Item = T> + '_ {
        std::iter::from_fn(|| self.pending.lock().unwrap().pop_front())
    }
}
