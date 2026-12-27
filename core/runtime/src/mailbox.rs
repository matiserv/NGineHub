//! Skrzynka między wątkiem, który liczy obraz, a wątkiem, który go wysyła.
//! Czeka w niej najwyżej jedna klatka, więc wolny odbiorca nie zbiera
//! zaległości. Polecenia nie giną i zachowują kolejność.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

struct State<F, C> {
    frame: Option<F>,
    /// Polecenia sprzed czekającej klatki i te, które po niej nastąpiły.
    before: VecDeque<C>,
    after: VecDeque<C>,
    dropped: u64,
    closed: bool,
}

impl<F, C> State<F, C> {
    /// Zdejmuje klatkę. Polecenia, które po niej stały, zostają w kolejce.
    fn lift(&mut self) -> Option<F> {
        let frame = self.frame.take()?;
        self.before.append(&mut self.after);
        Some(frame)
    }

    fn drop_frame(&mut self) {
        self.dropped += u64::from(self.lift().is_some());
    }
}

struct Shared<F, C> {
    state: Mutex<State<F, C>>,
    changed: Condvar,
}

impl<F, C> Shared<F, C> {
    fn lock(&self) -> MutexGuard<'_, State<F, C>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, change: impl FnOnce(&mut State<F, C>)) -> Result<(), Closed> {
        let mut state = self.lock();
        if state.closed {
            return Err(Closed);
        }
        change(&mut state);
        drop(state);
        self.changed.notify_one();
        Ok(())
    }
}

/// Druga strona już nie istnieje.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed;

pub struct Sender<F, C>(Arc<Shared<F, C>>);
pub struct Receiver<F, C>(Arc<Shared<F, C>>);

#[derive(Debug, PartialEq, Eq)]
pub enum Mail<F, C> {
    Frame(F),
    Command(C),
    /// Minął czas i nic nie przyszło.
    Nothing,
    /// Nadawca zniknął, a wszystkie polecenia są już odebrane.
    Closed,
}

pub fn open<F, C>() -> (Sender<F, C>, Receiver<F, C>) {
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            frame: None,
            before: VecDeque::new(),
            after: VecDeque::new(),
            dropped: 0,
            closed: false,
        }),
        changed: Condvar::new(),
    });
    (Sender(shared.clone()), Receiver(shared))
}

impl<F, C> Sender<F, C> {
    /// Nowa klatka zastępuje tę, która jeszcze czeka.
    pub fn post(&self, frame: F) -> Result<(), Closed> {
        self.0.put(|state| {
            state.drop_frame();
            state.frame = Some(frame);
        })
    }

    /// Polecenie, które odbiorca dostanie po czekającej klatce.
    pub fn tell(&self, command: C) -> Result<(), Closed> {
        self.0.put(|state| match state.frame {
            Some(_) => state.after.push_back(command),
            None => state.before.push_back(command),
        })
    }

    /// Polecenie, po którym starsza klatka nie ma już znaczenia, np. oddanie
    /// świateł.
    pub fn overrule(&self, command: C) -> Result<(), Closed> {
        self.0.put(|state| {
            state.drop_frame();
            state.before.push_back(command);
        })
    }

    /// Klatki, które zastąpiła nowsza, zanim ktoś je odebrał.
    pub fn dropped(&self) -> u64 {
        self.0.lock().dropped
    }
}

impl<F, C> Receiver<F, C> {
    /// Odrzuca obraz sprzed utraty kontroli, zachowując polecenia.
    pub fn discard_frame(&self) {
        self.0.lock().drop_frame();
    }

    /// Czeka najwyżej `patience`, a bez niej do skutku.
    pub fn take(&self, patience: Option<Duration>) -> Mail<F, C> {
        self.take_after(patience, None)
    }

    /// Do terminu sprzętu nowsze klatki nadal zastępują oczekującą.
    /// Polecenia z pierwszeństwem oraz zamknięcie nie czekają na termin.
    pub fn take_after(&self, patience: Option<Duration>, earliest: Option<Instant>) -> Mail<F, C> {
        let until = patience
            .map(|patience| (Instant::now() + patience).max(earliest.unwrap_or_else(Instant::now)));
        let mut state = self.0.lock();
        loop {
            if let Some(command) = state.before.pop_front() {
                return Mail::Command(command);
            }
            let waiting = earliest.filter(|at| *at > Instant::now());
            if waiting.is_none()
                && let Some(frame) = state.lift()
            {
                return Mail::Frame(frame);
            }
            if state.closed {
                return Mail::Closed;
            }
            let changed = &self.0.changed;
            let deadline = if state.frame.is_some() {
                waiting
            } else {
                until
            };
            state = match deadline {
                None => changed.wait(state).unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        if state.frame.is_some() {
                            continue;
                        }
                        return Mail::Nothing;
                    }
                    let waited = changed.wait_timeout(state, left);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }
}

impl<F, C> Drop for Sender<F, C> {
    /// Klatka porzuconego nadawcy mogłaby zasłonić obraz jego następcy.
    /// Polecenia trzeba wykonać mimo wszystko.
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.closed = true;
        state.drop_frame();
        drop(state);
        self.0.changed.notify_one();
    }
}

impl<F, C> Drop for Receiver<F, C> {
    /// Kto czeka na odpowiedź na polecenie, dowie się od razu, że jej nie będzie.
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.closed = true;
        state.drop_frame();
        let abandoned = std::mem::take(&mut state.before);
        drop(state);
        drop(abandoned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread};

    const SOON: Option<Duration> = Some(Duration::from_millis(10));

    #[test]
    fn a_blocked_receiver_finds_only_the_newest_frame() {
        let (sender, receiver) = open::<u32, ()>();
        let (started, busy) = mpsc::channel();
        let (finish, blocked) = mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            let first = receiver.take(None);
            started.send(()).unwrap();
            // Urządzenie właśnie nie odpowiada.
            blocked.recv().unwrap();
            [first, receiver.take(None), receiver.take(SOON)]
        });
        sender.post(1).unwrap();
        busy.recv().unwrap();
        for frame in 2..=1000 {
            sender.post(frame).unwrap();
        }
        assert_eq!(sender.dropped(), 998);
        finish.send(()).unwrap();
        let seen = worker.join().unwrap();
        assert_eq!(seen, [Mail::Frame(1), Mail::Frame(1000), Mail::Nothing]);
    }

    #[test]
    fn a_release_wins_over_older_frames_but_not_over_newer_ones() {
        let (sender, receiver) = open();
        sender.post(1).unwrap();
        sender.overrule("release").unwrap();
        assert_eq!(receiver.take(SOON), Mail::Command("release"));
        assert_eq!(receiver.take(SOON), Mail::Nothing);
        sender.overrule("release").unwrap();
        sender.post(2).unwrap();
        assert_eq!(receiver.take(SOON), Mail::Command("release"));
        assert_eq!(receiver.take(SOON), Mail::Frame(2));
        assert_eq!(sender.dropped(), 1);
    }

    #[test]
    fn commands_are_never_lost_and_keep_their_place_after_the_frame() {
        let (sender, receiver) = open();
        sender.tell("a").unwrap();
        sender.post(1).unwrap();
        sender.tell("b").unwrap();
        sender.tell("c").unwrap();
        assert_eq!(receiver.take(SOON), Mail::Command("a"));
        assert_eq!(receiver.take(SOON), Mail::Frame(1));
        // Nowsza klatka staje za poleceniami, które poszły przed nią.
        sender.post(2).unwrap();
        sender.tell("d").unwrap();
        sender.post(3).unwrap();
        for command in ["b", "c", "d"] {
            assert_eq!(receiver.take(SOON), Mail::Command(command));
        }
        assert_eq!(receiver.take(SOON), Mail::Frame(3));
        assert_eq!(sender.dropped(), 1);
    }

    #[test]
    fn both_sides_learn_that_the_other_is_gone() {
        let (sender, receiver) = open();
        sender.tell("last").unwrap();
        sender.post(1).unwrap();
        drop(sender);
        assert_eq!(receiver.take(None), Mail::Command("last"));
        assert_eq!(receiver.take(None), Mail::Closed);

        let (sender, receiver) = open::<u8, mpsc::Sender<()>>();
        let (reply, answer) = mpsc::channel();
        sender.tell(reply).unwrap();
        drop(receiver);
        assert!(answer.recv().is_err());
        assert_eq!(sender.post(1), Err(Closed));
    }
}
