//! Zegar odtwarzania nie używa sleep w krokach makra. Puść przycisk,
//! zmień profil lub odłącz urządzenie także w środku długiej pauzy.
use super::{Action, Macro, Playback, Step};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Source {
    pub device: usize,
    pub key: u16,
}

struct Job {
    source: Source,
    sequence: Macro,
    due: u64,
    cursor: usize,
    rounds: u16,
    held: Vec<u16>,
}

#[derive(Default)]
pub(super) struct Player {
    shortcuts: Vec<(Source, Vec<u16>)>,
    jobs: Vec<Job>,
    output: Output,
}

#[derive(Default)]
struct Output {
    // Dwa jednoczesne skróty z Ctrl muszą zwolnić modyfikator tylko raz.
    counts: std::collections::BTreeMap<u16, u16>,
    events: Vec<(u16, bool)>,
}

impl Output {
    fn press(&mut self, key: u16) {
        let n = self.counts.entry(key).or_default();
        *n += 1;
        if *n == 1 {
            self.events.push((key, true));
        }
    }

    fn release(&mut self, key: u16) {
        if let Some(n) = self.counts.get_mut(&key) {
            *n -= 1;
            if *n == 0 {
                self.events.push((key, false));
                self.counts.remove(&key);
            }
        }
    }

    fn release_all(&mut self, keys: Vec<u16>) {
        for key in keys.into_iter().rev() {
            self.release(key);
        }
    }
}

impl Player {
    pub fn events(&mut self) -> impl Iterator<Item = (u16, bool)> + '_ {
        self.output.events.drain(..)
    }

    pub fn deadline(&self) -> Option<u64> {
        self.jobs.iter().map(|j| j.due).min()
    }

    pub fn key(&mut self, source: Source, action: Action, down: bool) {
        if down {
            if let Action::Key(chord) = action {
                let keys: Vec<_> = chord.keys().collect();
                for &k in &keys {
                    self.output.press(k);
                }
                self.shortcuts.push((source, keys));
            }
        } else {
            if let Some(i) = self.shortcuts.iter().position(|(s, _)| *s == source) {
                let (_, keys) = self.shortcuts.remove(i);
                self.output.release_all(keys);
            }
            self.cancel(|j| j.source == source && j.sequence.playback == Playback::WhileHeld);
        }
    }

    pub fn start(&mut self, source: Source, sequence: &Macro, now: u64) {
        let running = self
            .jobs
            .iter()
            .any(|j| j.source == source && j.sequence.id == sequence.id);
        self.cancel(|j| j.source == source);
        if running && sequence.playback == Playback::Toggle {
            return;
        }
        self.jobs.push(Job {
            source,
            sequence: sequence.clone(),
            due: now,
            cursor: 0,
            rounds: 0,
            held: Vec::new(),
        });
        self.advance(now);
    }

    fn cancel(&mut self, predicate: impl Fn(&Job) -> bool) {
        self.jobs.retain_mut(|j| {
            if predicate(j) {
                self.output.release_all(std::mem::take(&mut j.held));
                false
            } else {
                true
            }
        });
    }

    pub fn reset(&mut self, device: usize) {
        self.cancel(|j| j.source.device == device);
        self.shortcuts.retain_mut(|(s, keys)| {
            if s.device == device {
                self.output.release_all(std::mem::take(keys));
                false
            } else {
                true
            }
        });
    }

    #[cfg(windows)]
    pub fn stop_macros(&mut self) {
        self.cancel(|_| true);
    }

    pub fn advance(&mut self, now: u64) {
        self.jobs.retain_mut(|j| {
            if now < j.due {
                return true;
            }
            while let Some(&step) = j.sequence.steps.get(j.cursor) {
                j.cursor += 1;
                match step {
                    Step::Tap(k) => {
                        self.output.press(k);
                        self.output.release(k);
                    }
                    Step::Down(k) => {
                        self.output.press(k);
                        j.held.push(k);
                    }
                    Step::Up(k) => {
                        self.output.release(k);
                        j.held.retain(|&held| held != k);
                    }
                    Step::Delay(ms) => {
                        j.due = now + u64::from(ms);
                        return true;
                    }
                }
            }
            j.rounds = j.rounds.saturating_add(1);
            let repeat = match j.sequence.playback {
                Playback::Once => false,
                Playback::Repeat(n) => j.rounds < n,
                Playback::WhileHeld | Playback::Toggle => true,
            };
            // Także sekwencja bez opóźnień oddaje czas obsłudze Stop.
            j.due = now + 16;
            j.cursor = 0;
            repeat
        });
    }
}
