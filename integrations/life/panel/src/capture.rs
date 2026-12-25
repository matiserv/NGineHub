//! Odczyt klawiszy podczas nagrywania makra albo wybierania klawisza.
//! Działa tylko od kliknięcia „nagraj” do jego końca.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use lifengine_core::config::Step;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    /// Cała sekwencja makra o tym numerze.
    Steps(u32),
    /// Klawisz albo kombinacja dla przycisku kierownicy, w pierwszej albo
    /// drugiej warstwie.
    Button(u8, bool),
    /// To samo dla przycisku innego urządzenia: jego numer, zestaw M, przycisk
    /// i druga warstwa.
    Key(String, u8, u8, bool),
    /// Klawisz dla przycisku w edytowanym profilu z pamięci myszy.
    Press(u8, bool),
}

pub struct Key {
    pub vk: u16,
    pub down: bool,
    pub at: Instant,
}

pub struct Capture {
    pub goal: Goal,
    pub steps: Vec<Step>,
    last: Option<Instant>,
    stop: Arc<AtomicBool>,
}

impl Capture {
    pub fn start(goal: Goal) -> (Self, async_channel::Receiver<Key>) {
        let (keys, inbox) = async_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        thread::spawn(move || {
            let mut held = [false; 256];
            // Klawisze wciśnięte już przed startem nie należą do nagrania.
            for vk in watched() {
                held[vk as usize] = is_down(vk);
            }
            while !stopping.load(Relaxed) {
                for vk in watched() {
                    let down = is_down(vk);
                    if std::mem::replace(&mut held[vk as usize], down) != down {
                        let at = Instant::now();
                        if keys.send_blocking(Key { vk, down, at }).is_err() {
                            return;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(2));
            }
        });
        let capture = Self {
            goal,
            steps: Vec::new(),
            last: None,
            stop,
        };
        (capture, inbox)
    }

    /// Dopisuje klawisz razem z przerwą, jaka go poprzedziła.
    pub fn note(&mut self, key: &Key) {
        let released = !key.down && !self.is_held(key.vk);
        if released {
            return;
        }
        if let Some(last) = self.last {
            let pause = (key.at - last).as_millis() as u32;
            if pause > 0 {
                self.steps.push(Step::WaitMs(pause));
            }
        }
        self.last = Some(key.at);
        self.steps.push(if key.down {
            Step::Down(key.vk)
        } else {
            Step::Up(key.vk)
        });
    }

    fn is_held(&self, vk: u16) -> bool {
        let last = self.steps.iter().rev().find_map(|step| match step {
            Step::Down(k) if *k == vk => Some(true),
            Step::Up(k) if *k == vk => Some(false),
            _ => None,
        });
        last == Some(true)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// Ctrl, Alt i Shift wciśnięte w tej chwili.
pub fn modifiers() -> [bool; 3] {
    [0x11, 0x12, 0x10].map(is_down)
}

fn is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

/// Klawiatura bez ogólnych Shift, Ctrl i Alt, które Windows zgłasza obok
/// lewego i prawego.
fn watched() -> impl Iterator<Item = u16> {
    (0x08..=0xfe).filter(|vk| !(0x10..=0x12).contains(vk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_keeps_pauses_and_drops_stray_releases() {
        let (mut capture, _keys) = Capture::start(Goal::Steps(0));
        let start = Instant::now();
        let key = |vk, down, ms| Key {
            vk,
            down,
            at: start + Duration::from_millis(ms),
        };
        for key in [key(13, false, 0), key(65, true, 100), key(65, false, 140)] {
            capture.note(&key);
        }
        assert_eq!(
            capture.steps,
            [Step::Down(65), Step::WaitMs(40), Step::Up(65)]
        );
    }
}
