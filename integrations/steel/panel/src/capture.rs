//! Choose one shortcut. The focused shared editor records macro steps.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread;
use std::time::Duration;

use steelngine_core::config::Action;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// Klawisz albo kombinacja dla skrótu.
    Shortcut(Action),
}

pub struct Key {
    pub vk: u16,
    pub down: bool,
}

pub struct Capture {
    pub goal: Goal,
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
                        if keys.send_blocking(Key { vk, down }).is_err() {
                            return;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(2));
            }
        });
        let capture = Self { goal, stop };
        (capture, inbox)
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

/// Boczne przyciski myszy, klawiatura, ale bez ogólnych Shift/Ctrl/Alt, które Windows zgłasza
/// obok lewego i prawego.
fn watched() -> impl Iterator<Item = u16> {
    [0x05, 0x06]
        .into_iter()
        .chain((0x08..=0xfe).filter(|vk| !(0x10..=0x12).contains(vk)))
}
