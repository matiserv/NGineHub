//! Kolejka między wątkiem nagrywania a parserem. Nagrywanie nigdy na nią nie
//! czeka: gdy parser nie nadąża, cały pakiet przepada i zostaje policzony.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

#[derive(Default)]
struct State {
    data: VecDeque<u8>,
    closed: bool,
    /// Nikt już nie czyta, więc nie ma po co nagrywać dalej.
    abandoned: bool,
}

pub(super) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
    limit: usize,
}

/// Dostęp na czas jednej porcji danych. Czytelnik budzi się raz na porcję.
pub(super) struct Gate<'a> {
    state: MutexGuard<'a, State>,
    queue: &'a Queue,
}

impl Queue {
    pub fn new(limit: usize) -> Self {
        Self {
            state: Mutex::default(),
            ready: Condvar::new(),
            limit,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn open(&self) -> Gate<'_> {
        Gate {
            state: self.state(),
            queue: self,
        }
    }

    pub fn abandoned(&self) -> bool {
        self.state().abandoned
    }

    /// Czytelnik dostanie jeszcze to, co zostało, chyba że nagranie odrzucono.
    pub fn close(&self, discard: bool) {
        let mut state = self.state();
        state.closed = true;
        if discard {
            state.data = VecDeque::new();
        }
        self.ready.notify_all();
    }
}

impl Gate<'_> {
    /// `false`, gdy pakiet się nie zmieścił. Nigdy nie wchodzi jego część.
    pub fn push(&mut self, record: &[u8]) -> bool {
        let fits = record.len() <= self.queue.limit.saturating_sub(self.state.data.len());
        if fits {
            self.state.data.extend(record);
        }
        fits
    }
}

impl Drop for Gate<'_> {
    fn drop(&mut self) {
        self.queue.ready.notify_all();
    }
}

/// Nagranie w formacie pcap, bez znanej długości. Odczyt czeka na dane, więc
/// należy do wątku roboczego. Porzucenie strumienia kończy nagrywanie.
pub struct Stream(pub(super) Arc<super::Shared>);

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let queue = &self.0.queue;
        let mut state = queue.state();
        // Po anulowaniu nie oddajemy nawet tego, co już czeka.
        while !state.closed && (state.data.is_empty() || self.0.is_cancelled()) {
            state = queue
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
        if self.0.is_cancelled() {
            return Ok(0);
        }
        state.data.read(buffer)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut state = self.0.queue.state();
        state.abandoned = true;
        state.data = VecDeque::new();
    }
}
