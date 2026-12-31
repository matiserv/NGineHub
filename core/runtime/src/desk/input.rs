//! Jeden odbiornik w procesie, niezależnie od liczby aktywnych integracji.
//! Do plików trafiają tylko znaczniki czasu ręcznych testów z panelu RGB.
use super::sync::{path, replace, unix_millis, uptime};
use super::{Impulse, Point, RIPPLE_LIFETIME, speed_factor};
#[cfg(windows)]
use crate::keys::KEYS;
use crate::layout::{Element, Layout, Slot};
use std::io;
use std::sync::{Arc, Mutex, Weak};

pub(super) fn test(file: &str) -> io::Result<()> {
    replace(&path(file)?, &(unix_millis() + 300).to_le_bytes())
}

pub fn test_mouse() -> io::Result<()> {
    test("desk-preview-mouse")
}

enum Source {
    Key(f32, f32),
    #[cfg(any(windows, test))]
    Mouse {
        device: Option<String>,
        button: u8,
    },
}

struct Press {
    millis: u64,
    source: Source,
}

impl Source {
    fn origin(&self, layout: &Layout) -> Option<Point> {
        match self {
            Self::Key(x, y) => DeskInput::first_key(layout, *x, *y),
            #[cfg(any(windows, test))]
            Self::Mouse { device, button } => {
                let slot = layout.mouse_slot(device.as_deref())?;
                Some(button_point(layout, slot, *button))
            }
        }
    }
}

fn button_point(layout: &Layout, slot: Slot, button: u8) -> Point {
    // Lewy, prawy, rolka i dwa przyciski boczne. Przód myszy jest u góry.
    let (u, v) = match button {
        0 => (0.25, 0.22),
        1 => (0.75, 0.22),
        3 => (0.08, 0.57),
        4 => (0.08, 0.40),
        _ => (0.5, 0.25),
    };
    layout.point(slot, u, v)
}

/// Ostatni klient zwalnia rejestrację Raw Input i historię impulsów.
pub struct DeskInput(Arc<Mutex<Presses>>);

impl Default for DeskInput {
    fn default() -> Self {
        static INPUT: Mutex<Weak<Mutex<Presses>>> = Mutex::new(Weak::new());
        let mut current = INPUT.lock().unwrap();
        if let Some(input) = current.upgrade() {
            return Self(input);
        }
        let input = Arc::new(Mutex::new(Presses::new()));
        *current = Arc::downgrade(&input);
        Self(input)
    }
}

impl DeskInput {
    /// Odczyt stanu klawisza nie podaje urządzenia. Dla impulsu na mapie
    /// używamy pierwszej widocznej klawiatury, jak w podglądzie Studio.
    pub fn first_key(layout: &Layout, x: f32, y: f32) -> Option<Point> {
        layout
            .slots(Element::Keyboard)
            .find(|&slot| layout.get(slot).visible)
            .map(|slot| layout.get(slot).keyboard(x, y))
    }

    pub fn first_mouse(layout: &Layout) -> Option<Point> {
        layout
            .slots(Element::Mouse)
            .find(|&slot| layout.get(slot).visible)
            .map(|slot| button_point(layout, slot, 0))
    }

    pub fn available(layout: &Layout) -> bool {
        Self::first_key(layout, 3., 2.).is_some() || Self::first_mouse(layout).is_some()
    }

    pub fn sample(&self, layout: &Layout) -> Vec<Impulse> {
        let mut events = Vec::new();
        self.sample_into(layout, &mut events);
        events
    }

    /// Zastępuje zawartość bufora, więc kolejne klatki nie przydzielają pamięci.
    pub fn sample_into(&self, layout: &Layout, events: &mut Vec<Impulse>) {
        self.collect(layout, uptime(), events);
    }

    pub(super) fn collect(&self, layout: &Layout, now: u64, events: &mut Vec<Impulse>) {
        events.clear();
        self.0.lock().unwrap().events(layout, now, events);
    }
}

struct Presses {
    #[cfg(windows)]
    down: [bool; KEYS.len()],
    #[cfg(any(windows, test))]
    buttons: [bool; 5],
    recent: Vec<Press>,
    last_scan: Option<u64>,
    #[cfg(windows)]
    activity: Option<u32>,
    preview_check: Option<u64>,
    tests: [Option<u64>; 2],
    #[cfg(windows)]
    mouse: Option<super::mouse::Listener>,
    #[cfg(windows)]
    fallback: bool,
}

impl Presses {
    fn new() -> Self {
        Self {
            #[cfg(windows)]
            down: [false; KEYS.len()],
            #[cfg(any(windows, test))]
            buttons: [false; 5],
            recent: Vec::new(),
            last_scan: None,
            #[cfg(windows)]
            activity: None,
            preview_check: None,
            tests: [None; 2],
            #[cfg(windows)]
            mouse: None,
            #[cfg(windows)]
            fallback: false,
        }
    }

    fn events(&mut self, layout: &Layout, now: u64, events: &mut Vec<Impulse>) {
        if self
            .last_scan
            .is_none_or(|last| now.saturating_sub(last) >= 12)
        {
            self.last_scan = Some(now);
            self.scan(layout, now);
            self.recent.drain(..self.recent.len().saturating_sub(48));
        }
        if self
            .preview_check
            .is_none_or(|last| now.saturating_sub(last) >= 150)
        {
            self.preview_check = Some(now);
            self.tests = ["desk-preview", "desk-preview-mouse"].map(|file| preview(file, now));
        }
        self.project(layout, now, events);
    }

    fn project(&mut self, layout: &Layout, now: u64, events: &mut Vec<Impulse>) {
        let lifetime = (RIPPLE_LIFETIME / speed_factor(0.) * 1000.) as u64;
        self.recent.retain(|press| {
            let age = now.saturating_sub(press.millis);
            if age >= lifetime {
                return false;
            }
            if let Some(origin) = press.source.origin(layout) {
                events.push(Impulse {
                    origin,
                    age: age as f32 * 0.001,
                });
            }
            true
        });
        for (i, start) in self.tests.iter().enumerate() {
            let Some(age) = start
                .and_then(|ms| now.checked_sub(ms))
                .filter(|ms| *ms < lifetime)
            else {
                continue;
            };
            let origin = if i == 0 {
                Source::Key(3., 2.).origin(layout)
            } else {
                DeskInput::first_mouse(layout)
            };
            if let Some(origin) = origin {
                events.push(Impulse {
                    origin,
                    age: age as f32 * 0.001,
                });
            }
        }
    }

    // Gdy inna część programu już obsługuje Raw Input, pozostawiamy jej
    // rejestrację. GetAsyncKeyState działa tylko dla wspólnej pozycji myszy.
    #[cfg(any(windows, test))]
    fn poll_buttons(&mut self, millis: u64, down: impl Fn(i32) -> bool) {
        for (i, vk) in [1, 2, 4, 5, 6].into_iter().enumerate() {
            let held = down(vk);
            if held && !self.buttons[i] {
                self.recent.push(Press {
                    millis,
                    source: Source::Mouse {
                        device: None,
                        button: i as u8,
                    },
                });
            }
            self.buttons[i] = held;
        }
    }

    #[cfg(windows)]
    fn scan(&mut self, layout: &Layout, now: u64) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO,
        };
        let keys = DeskInput::first_key(layout, 3., 2.).is_some();
        let mice = DeskInput::first_mouse(layout).is_some();
        if mice {
            if self.mouse.is_none() && !self.fallback {
                self.mouse = super::mouse::Listener::start();
                self.fallback = self.mouse.is_none();
            }
            if let Some(listener) = &mut self.mouse {
                for click in listener.drain() {
                    self.recent.push(Press {
                        millis: click.millis,
                        source: Source::Mouse {
                            device: click.device,
                            button: click.button,
                        },
                    });
                }
            }
        } else {
            self.mouse = None;
            self.fallback = false;
            self.buttons.fill(false);
        }
        if !keys {
            self.down.fill(false);
            if !self.fallback {
                return;
            }
        }
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let tick = unsafe { GetLastInputInfo(&mut info) }
            .as_bool()
            .then_some(info.dwTime);
        if tick.is_some() && self.activity == tick {
            return;
        }
        self.activity = tick;
        let delay = tick
            .map(|at| (now as u32).wrapping_sub(at))
            .filter(|n| *n <= 100)
            .unwrap_or(0);
        let millis = now.saturating_sub(delay as u64);
        let down = |vk: i32| unsafe { GetAsyncKeyState(vk) < 0 };
        if self.fallback {
            self.poll_buttons(millis, down);
        }
        if keys {
            for (key, held) in KEYS.iter().zip(&mut self.down) {
                let pressed = key.vk != 0 && down(key.vk as i32);
                if pressed && !*held {
                    self.recent.push(Press {
                        millis,
                        source: Source::Key(key.x, key.row as f32),
                    });
                }
                *held = pressed;
            }
        }
    }

    #[cfg(not(windows))]
    fn scan(&mut self, _: &Layout, _: u64) {}
}

fn preview(file: &str, now: u64) -> Option<u64> {
    use std::io::Read;
    let mut bytes = [0; 8];
    std::fs::File::open(path(file).ok()?)
        .ok()?
        .read_exact(&mut bytes)
        .ok()?;
    let delta = u64::from_le_bytes(bytes) as i128 - unix_millis() as i128;
    (-7000..=500)
        .contains(&delta)
        .then(|| now.saturating_add_signed(delta as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(input: &mut Presses, layout: &Layout, now: u64) -> Vec<Impulse> {
        let mut events = Vec::new();
        input.project(layout, now, &mut events);
        events
    }

    #[test]
    fn key_impulses_follow_the_visible_keyboard_after_slot_assignment() {
        let mut layout = Layout::default();
        layout.set_visible(Element::Mouse, false);
        layout.assign_exact(Element::Keyboard, "a", "First");
        layout.assign_exact(Element::Keyboard, "b", "Second");
        let slots: Vec<_> = layout.slots(Element::Keyboard).collect();
        let (a, b) = (slots[0], slots[1]);
        layout.set_visible(a, false);
        layout.move_to(b, 47., 6.);
        assert!(DeskInput::available(&layout));
        assert_eq!(
            Source::Key(3., 2.).origin(&layout),
            Some(layout.get(b).keyboard(3., 2.))
        );
        layout.set_visible(b, false);
        assert!(!DeskInput::available(&layout));
        assert!(Source::Key(3., 2.).origin(&layout).is_none());
    }

    #[test]
    fn only_the_clicked_mouse_originates_the_wave_without_a_keyboard() {
        let mut layout = Layout::default();
        layout.set_visible(Element::Keyboard, false);
        layout.assign(Element::Mouse, "one", "Rival 5");
        layout.assign(Element::Mouse, "two", "Rival 5");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.move_to(second, 57., 12.);
        let mut input = Presses::new();
        for device in [Some("two"), Some("other"), None] {
            input.recent.push(Press {
                millis: 20,
                source: Source::Mouse {
                    device: device.map(str::to_owned),
                    button: 1,
                },
            });
        }
        input.recent.push(Press {
            millis: 20,
            source: Source::Key(3., 2.),
        });
        assert!(DeskInput::available(&layout));
        let events = project(&mut input, &layout, 120);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].origin, layout.point(second, 0.75, 0.22));
        assert!((events[0].age - 0.1).abs() < 0.001);
        layout.set_visible(second, false);
        assert!(project(&mut input, &layout, 121).is_empty());
        assert!(project(&mut input, &layout, 15_000).is_empty());
        assert!(input.recent.is_empty());
    }

    #[test]
    fn receiver_slots_are_never_guessed() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "usb:1", "Logitech");
        assert!(layout.mouse_slot(Some("usb")).is_some());
        layout.assign(Element::Mouse, "usb:2", "Logitech");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.set_visible(second, false);
        assert!(layout.mouse_slot(Some("usb")).is_none());
    }

    #[test]
    fn one_scan_per_process_held_buttons_do_not_repeat_and_test_pulses_expire() {
        let a = DeskInput::default();
        let b = DeskInput::default();
        assert!(Arc::ptr_eq(&a.0, &b.0));
        let mut input = a.0.lock().unwrap();
        input.poll_buttons(1, |_| true);
        input.poll_buttons(2, |_| true);
        input.poll_buttons(3, |_| false);
        input.poll_buttons(4, |k| k == 1);
        assert_eq!(input.recent.len(), 6);
        input.tests = [Some(10), Some(20)];
        let layout = Layout::default();
        assert_eq!(project(&mut input, &layout, 15).len(), 7);
        assert_eq!(project(&mut input, &layout, 30).len(), 8);
        assert_eq!(project(&mut input, &layout, 15_000).len(), 0);
        drop(input);
        drop(a);
        assert_eq!(Arc::strong_count(&b.0), 1);
    }
}
